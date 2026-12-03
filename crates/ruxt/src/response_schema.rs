use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    mem::{DropGuard, replace},
};

use aide::{
    generate::GenContext,
    openapi::{
        Callback, Components, MediaType, OpenApi, Operation, Parameter, ParameterSchemaOrContent,
        PathItem, ReferenceOr, Response, SchemaObject,
    },
};
use schemars::{
    JsonSchema, Schema,
    transform::{RecursiveTransform, Transform},
};
use serde_json::{Map, Value};

use crate::{InputLocation, extract::POSITIONAL_PATH_SCHEMAS};

const DEFINITIONS_PATH: &str = "#/$defs";
const INPUT_DEFINITIONS: &str = "x-ruxt-input-definitions";
const OUTPUT_DEFINITIONS: &str = "x-ruxt-output-definitions";
const COMPONENTS_PATH: &str = "#/components/schemas";
const VALIDATION_DEFINITIONS_PATH: &str = "#/definitions";

type ComponentNames = HashMap<String, String>;

pub(crate) fn scope_input(
    ctx: &mut GenContext,
    operation: &mut Operation,
    location: InputLocation,
    register: impl FnOnce(&mut GenContext, &mut Operation),
) {
    // Aide collects its schema definitions in a thread-local generator. Keep our
    // references with the operation so another App cannot drain their definitions.
    let local = ctx
        .schema
        .settings()
        .clone()
        .with(|settings| settings.definitions_path = COMPONENTS_PATH.into())
        .into_generator();
    let original = replace(&mut ctx.schema, local);
    let parameter_start = operation.parameters.len();
    let mut scoped = DropGuard::new(ctx, |ctx| ctx.schema = original);
    register(&mut scoped, operation);
    let definitions = scoped.schema.take_definitions(true);
    drop(scoped);
    if definitions.is_empty() {
        return;
    }

    let index = operation
        .extensions
        .get(INPUT_DEFINITIONS)
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let prefix = input_prefix(index);
    let mut tag = |schema: &mut Schema| {
        rewrite_references(schema, |reference| {
            reference_name(reference, COMPONENTS_PATH)
                .filter(|name| definitions.contains_key(*name))
                .map(|name| format!("{prefix}/{name}"))
        });
    };
    if location == InputLocation::Body {
        request_schemas(operation).for_each(&mut tag);
    } else {
        visit_parameter_schemas(&mut operation.parameters[parameter_start..], &mut tag);
        if location == InputLocation::Path
            && let Some(schemas) = operation.extensions.get_mut(POSITIONAL_PATH_SCHEMAS)
        {
            match schemas {
                Value::Array(schemas) => {
                    for schema in schemas {
                        if let Ok(schema) = schema.try_into() {
                            tag(schema);
                        }
                    }
                }
                schema => {
                    if let Ok(schema) = schema.try_into() {
                        tag(schema);
                    }
                }
            }
        }
    }

    let entries = operation
        .extensions
        .entry(INPUT_DEFINITIONS.into())
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(bundles) = entries.as_array_mut() {
        bundles.push(Value::Object(definitions));
    }
}

fn input_prefix(index: usize) -> String {
    format!("{DEFINITIONS_PATH}/ruxt-input/{index}")
}

fn request_schemas(operation: &mut Operation) -> impl Iterator<Item = &mut Schema> {
    operation
        .request_body
        .iter_mut()
        .filter_map(ReferenceOr::as_item_mut)
        .flat_map(|body| body.content.values_mut())
        .filter_map(|media| media.schema.as_mut())
        .map(|object| &mut object.json_schema)
}

fn visit_parameter_schemas(
    parameters: &mut [ReferenceOr<Parameter>],
    mut apply: impl FnMut(&mut Schema),
) {
    for parameter in parameters.iter_mut().filter_map(ReferenceOr::as_item_mut) {
        match &mut parameter.parameter_data_mut().format {
            ParameterSchemaOrContent::Schema(object) => apply(&mut object.json_schema),
            ParameterSchemaOrContent::Content(content) => {
                for object in content
                    .values_mut()
                    .filter_map(|media| media.schema.as_mut())
                {
                    apply(&mut object.json_schema);
                }
            }
        }
    }
}

pub(crate) fn response<T: JsonSchema>(
    ctx: &GenContext,
    content_type: &str,
    description: Option<&str>,
) -> Response {
    // Aide uses one Deserialize generator for the entire document. Give the
    // response its own Serialize generator so it sees Serde's output field names.
    let settings = ctx
        .schema
        .settings()
        .clone()
        .for_serialize()
        .with(|settings| {
            settings.definitions_path = DEFINITIONS_PATH.into();
            settings.inline_subschemas = false;
        });
    let mut generator = settings.into_generator();
    let schema = generator.subschema_for::<T>();
    let definitions = generator.take_definitions(true);
    let resolved_schema = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference_name(reference, DEFINITIONS_PATH))
        .and_then(|name| definitions.get(name))
        .unwrap_or(schema.as_value());
    let description = description
        .or_else(|| resolved_schema.get("description").and_then(Value::as_str))
        .unwrap_or("Successful response");

    let mut response = Response {
        description: description.into(),
        ..Response::default()
    };
    response.content.insert(
        content_type.into(),
        MediaType {
            schema: Some(schema_object(schema)),
            ..MediaType::default()
        },
    );
    if !definitions.is_empty() {
        response
            .extensions
            .insert(OUTPUT_DEFINITIONS.into(), Value::Object(definitions));
    }
    response
}

pub(crate) fn finalize(document: &mut OpenApi) {
    let components = document.components.get_or_insert_with(Default::default);
    let mut registry = SchemaRegistry {
        components,
        input_bundles: HashMap::new(),
        input_components: HashMap::new(),
        bundles: HashMap::new(),
    };

    let mut operations: Vec<_> = path_operations(
        document
            .paths
            .iter_mut()
            .flat_map(|paths| paths.paths.values_mut()),
    )
    .collect();
    for operation in &mut operations {
        registry.finalize_input(operation);
    }
    for operation in &mut operations {
        registry.finalize_operation_responses(operation);
    }

    let mut shared_responses = std::mem::take(&mut registry.components.responses);
    for response in shared_responses
        .values_mut()
        .filter_map(ReferenceOr::as_item_mut)
    {
        registry.finalize_response(response);
    }
    registry.components.responses = shared_responses;

    // Keep component allocation for the original paths and shared responses
    // ahead of schemas that are only reachable through nested operations.
    for operation in operations {
        registry.finalize_callbacks(operation.callbacks.values_mut());
    }
    registry.finalize_path_items(document.webhooks.values_mut());

    let mut shared_paths = std::mem::take(&mut registry.components.path_items);
    registry.finalize_path_items(shared_paths.values_mut());
    registry.components.path_items = shared_paths;

    let mut shared_callbacks = std::mem::take(&mut registry.components.callbacks);
    registry.finalize_callbacks(shared_callbacks.values_mut());
    registry.components.callbacks = shared_callbacks;

    // Schemars applies Aide's Draft 7 transforms to stored definitions. The
    // OpenAPI 3.1 document uses the 2020-12 spelling for tuple items.
    for schema in registry.components.schemas.values_mut() {
        RecursiveTransform(restore_tuple_keywords).transform(&mut schema.json_schema);
    }
}

fn path_operations<'a>(
    paths: impl IntoIterator<Item = &'a mut ReferenceOr<PathItem>>,
) -> impl Iterator<Item = &'a mut Operation> {
    paths
        .into_iter()
        .filter_map(ReferenceOr::as_item_mut)
        .flat_map(|path| {
            [
                &mut path.get,
                &mut path.put,
                &mut path.post,
                &mut path.delete,
                &mut path.options,
                &mut path.head,
                &mut path.patch,
                &mut path.trace,
            ]
            .into_iter()
            .flatten()
        })
}

struct SchemaRegistry<'a> {
    components: &'a mut Components,
    input_bundles: HashMap<String, ComponentNames>,
    input_components: HashMap<String, String>,
    bundles: HashMap<String, ComponentNames>,
}

impl SchemaRegistry<'_> {
    fn finalize_path_items<'a>(
        &mut self,
        paths: impl IntoIterator<Item = &'a mut ReferenceOr<PathItem>>,
    ) {
        for operation in path_operations(paths) {
            self.finalize_input(operation);
            self.finalize_operation_responses(operation);
            self.finalize_callbacks(operation.callbacks.values_mut());
        }
    }

    fn finalize_callbacks<'a>(
        &mut self,
        callbacks: impl IntoIterator<Item = &'a mut ReferenceOr<Callback>>,
    ) {
        for callback in callbacks.into_iter().filter_map(ReferenceOr::as_item_mut) {
            self.finalize_path_items(callback.values_mut());
        }
    }

    fn finalize_input(&mut self, operation: &mut Operation) {
        let Some(Value::Array(bundles)) = operation.extensions.shift_remove(INPUT_DEFINITIONS)
        else {
            return;
        };
        for (index, bundle) in bundles.into_iter().enumerate() {
            let Value::Object(definitions) = bundle else {
                continue;
            };
            let key = serde_json::to_string(&definitions).expect("serialize schema definitions");
            let names = self.input_bundles.entry(key).or_insert_with(|| {
                register_components(
                    self.components,
                    definitions,
                    COMPONENTS_PATH,
                    "",
                    Some(&mut self.input_components),
                )
            });
            let prefix = input_prefix(index);
            let mut rebase = |schema: &mut Schema| rebase_references(schema, &prefix, names);
            request_schemas(operation).for_each(&mut rebase);
            visit_parameter_schemas(&mut operation.parameters, rebase);
        }
    }

    fn finalize_operation_responses(&mut self, operation: &mut Operation) {
        let Some(responses) = operation.responses.as_mut() else {
            return;
        };
        for response in responses
            .default
            .iter_mut()
            .chain(responses.responses.values_mut())
            .filter_map(ReferenceOr::as_item_mut)
        {
            self.finalize_response(response);
        }
    }

    fn finalize_response(&mut self, response: &mut Response) {
        let Some(Value::Object(definitions)) = response.extensions.shift_remove(OUTPUT_DEFINITIONS)
        else {
            return;
        };
        let key = serde_json::to_string(&definitions).expect("serialize schema definitions");
        let names = self.bundles.entry(key).or_insert_with(|| {
            register_components(
                self.components,
                definitions,
                DEFINITIONS_PATH,
                "Response",
                None,
            )
        });

        for schema in response
            .content
            .values_mut()
            .filter_map(|media| media.schema.as_mut())
        {
            rebase_references(&mut schema.json_schema, DEFINITIONS_PATH, names);
        }
    }
}

fn register_components(
    components: &mut Components,
    definitions: Map<String, Value>,
    prefix: &str,
    collision_suffix: &str,
    mut reusable: Option<&mut HashMap<String, String>>,
) -> ComponentNames {
    // Reserve every name before rewriting references, including back-references
    // in recursive response types. Input and output never overwrite each other.
    let mut used: HashSet<_> = components.schemas.keys().cloned().collect();
    let names: ComponentNames = definitions
        .keys()
        .map(|name| {
            let key = reusable
                .as_ref()
                .map(|_| definition_key(name, &definitions));
            if let Some((cache, key)) = reusable.as_deref().zip(key.as_deref())
                && let Some(component) = cache.get(key)
            {
                return (name.clone(), component.clone());
            }
            let stem: String = name
                .chars()
                .map(|character| {
                    if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                        character
                    } else {
                        '_'
                    }
                })
                .collect();
            let base = if used.contains(&stem) {
                format!("{stem}{collision_suffix}")
            } else {
                stem
            };
            let mut component = base.clone();
            let mut suffix = 2;
            while !used.insert(component.clone()) {
                component = format!("{base}{suffix}");
                suffix += 1;
            }
            if let Some((cache, key)) = reusable.as_deref_mut().zip(key) {
                cache.insert(key, component.clone());
            }
            (name.clone(), component)
        })
        .collect();

    for (name, value) in definitions {
        let component = &names[&name];
        if components.schemas.contains_key(component) {
            continue;
        }
        let mut schema = Schema::try_from(value).expect("Schemars produced a valid schema");
        rebase_references(&mut schema, prefix, &names);
        components
            .schemas
            .insert(component.clone(), schema_object(schema));
    }

    names
}

fn definition_key(name: &str, definitions: &Map<String, Value>) -> String {
    fn collect<'a>(
        name: &'a str,
        definitions: &'a Map<String, Value>,
        graph: &mut BTreeMap<&'a str, &'a Value>,
    ) {
        if graph.contains_key(name) {
            return;
        }
        if let Some(definition) = definitions.get(name) {
            graph.insert(name, definition);
            visit_references(definition, &mut |reference| {
                if let Some(target) = reference_name(reference, COMPONENTS_PATH) {
                    collect(target, definitions, graph);
                }
            });
        }
    }

    // A type can occur in several input bundles. Include referenced definitions
    // so two types with the same name and different nested shapes stay distinct.
    let mut graph = BTreeMap::new();
    collect(name, definitions, &mut graph);
    serde_json::to_string(&(name, graph)).expect("serialize schema definitions")
}

fn visit_references<'a>(value: &'a Value, visit: &mut impl FnMut(&'a str)) {
    match value {
        Value::Object(object) => {
            if let Some(Value::String(reference)) = object.get("$ref") {
                visit(reference);
            }
            for value in object.values() {
                visit_references(value, visit);
            }
        }
        Value::Array(values) => {
            for value in values {
                visit_references(value, visit);
            }
        }
        _ => {}
    }
}

fn rebase_references(schema: &mut Schema, prefix: &str, names: &ComponentNames) {
    rewrite_references(schema, |reference| {
        reference_name(reference, prefix)
            .and_then(|name| names.get(name))
            .map(|component| format!("{COMPONENTS_PATH}/{component}"))
    });
}

pub(crate) fn escape_validation_references(schema: &mut Schema) {
    let Some(definitions) = schema.get("definitions").and_then(Value::as_object) else {
        return;
    };
    // Schemars 0.9 emits raw names in generated references. Escape each
    // definition name as a single JSON Pointer token in a URI fragment.
    let refs: HashMap<_, _> = definitions
        .keys()
        .filter(|name| !name.bytes().all(reference_byte_is_unreserved))
        .map(|name| (name.clone(), escaped_validation_reference(name)))
        .collect();
    if !refs.is_empty() {
        rewrite_references(schema, |reference| {
            reference_name(reference, VALIDATION_DEFINITIONS_PATH)
                .and_then(|name| refs.get(name))
                .cloned()
        });
    }
}

fn reference_byte_is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_')
}

fn escaped_validation_reference(name: &str) -> String {
    let mut reference = format!("{VALIDATION_DEFINITIONS_PATH}/");
    for byte in name.bytes() {
        match byte {
            b'~' => reference.push_str("~0"),
            b'/' => reference.push_str("~1"),
            byte if reference_byte_is_unreserved(byte) => reference.push(char::from(byte)),
            byte => write!(reference, "%{byte:02X}").expect("write to string"),
        }
    }
    reference
}

fn restore_tuple_keywords(schema: &mut Schema) {
    if schema.get("items").is_some_and(Value::is_array)
        && let Some(prefix_items) = schema.remove("items")
    {
        schema.insert("prefixItems".into(), prefix_items);
        if let Some(items) = schema.remove("additionalItems") {
            schema.insert("items".into(), items);
        }
    }
}

fn rewrite_references(schema: &mut Schema, mut replace: impl FnMut(&str) -> Option<String>) {
    RecursiveTransform(|schema: &mut Schema| {
        if let Some(Value::String(reference)) = schema
            .as_object_mut()
            .and_then(|object| object.get_mut("$ref"))
            && let Some(replacement) = replace(reference)
        {
            *reference = replacement;
        }
    })
    .transform(schema);
}

fn reference_name<'a>(reference: &'a str, prefix: &str) -> Option<&'a str> {
    reference.strip_prefix(prefix)?.strip_prefix('/')
}

fn schema_object(json_schema: Schema) -> SchemaObject {
    SchemaObject {
        json_schema,
        example: None,
        external_docs: None,
    }
}

#[cfg(test)]
mod tests {
    use aide::transform::TransformCallback;
    use schemars::json_schema;

    use super::*;
    use crate::{ApiError, Json, Problem};

    #[test]
    fn validation_reference_rewrite_targets_known_local_definition_names() {
        let mut schema = json_schema!({
            "definitions": {
                "note/item~version": {"type": "integer"},
                "local": {"properties": {"name": {"type": "string"}}}
            },
            "properties": {
                "generated": {"$ref": "#/definitions/note/item~version"},
                "escaped": {"$ref": "#/definitions/note~1item~0version"},
                "custom": {"$ref": "#/definitions/local/properties/name"},
                "external": {"$ref": "problem.json#/definitions/note/item~version"}
            }
        });
        escape_validation_references(&mut schema);
        let properties = &schema.as_value()["properties"];
        assert_eq!(
            properties["generated"]["$ref"],
            "#/definitions/note~1item~0version"
        );
        assert_eq!(
            properties["escaped"]["$ref"],
            properties["generated"]["$ref"]
        );
        assert_eq!(
            properties["custom"]["$ref"],
            "#/definitions/local/properties/name"
        );
        assert_eq!(
            properties["external"]["$ref"],
            "problem.json#/definitions/note/item~version"
        );
    }

    #[test]
    fn webhooks_and_reusable_operations_finalize_schemas_and_preserve_references() {
        let mut path = PathItem::default();
        let _ = TransformCallback::new(&mut path).post(|operation| {
            operation
                .input::<Json<Problem>>()
                .default_response::<ApiError>()
        });
        let path = ReferenceOr::Item(path);
        const EXTERNAL: &str = "events.json#/webhooks/event";
        let mut document = OpenApi {
            components: Some(Components::default()),
            ..OpenApi::default()
        };
        document.webhooks.insert("event".into(), path.clone());
        document
            .webhooks
            .insert("external".into(), ReferenceOr::ref_(EXTERNAL));
        let components = document.components.as_mut().unwrap();
        components.path_items.insert("event".into(), path.clone());
        components.callbacks.insert(
            "event".into(),
            ReferenceOr::Item(
                [("{$request.body#/url}".into(), path)]
                    .into_iter()
                    .collect(),
            ),
        );
        components
            .callbacks
            .insert("external".into(), ReferenceOr::ref_(EXTERNAL));

        finalize(&mut document);
        let document = serde_json::to_value(document).unwrap();
        for operation in [
            &document["webhooks"]["event"]["post"],
            &document["components"]["pathItems"]["event"]["post"],
            &document["components"]["callbacks"]["event"]["{$request.body#/url}"]["post"],
        ] {
            let input = &operation["requestBody"]["content"]["application/json"]["schema"];
            let output =
                &operation["responses"]["default"]["content"]["application/problem+json"]["schema"];
            for schema in [input, output] {
                let reference = schema["$ref"].as_str().unwrap();
                let resolved = document
                    .pointer(reference.strip_prefix('#').unwrap())
                    .unwrap();
                assert_eq!(resolved["properties"]["status"]["type"], "integer");
            }
        }
        assert_eq!(document["webhooks"]["external"]["$ref"], EXTERNAL);
        assert_eq!(
            document["components"]["callbacks"]["external"]["$ref"],
            EXTERNAL
        );
        let serialized = document.to_string();
        assert!(!serialized.contains(INPUT_DEFINITIONS));
        assert!(!serialized.contains(OUTPUT_DEFINITIONS));
    }
}
