use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem::{DropGuard, replace},
};

use aide::{
    generate::GenContext,
    openapi::{
        Components, MediaType, OpenApi, Operation, Parameter, ParameterSchemaOrContent,
        ReferenceOr, Response, SchemaObject,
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

    let mut operations: Vec<_> = document
        .paths
        .iter_mut()
        .flat_map(|paths| paths.paths.values_mut())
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
        .collect();
    for operation in &mut operations {
        registry.finalize_input(operation);
    }
    for operation in operations {
        let Some(responses) = operation.responses.as_mut() else {
            continue;
        };
        for response in responses
            .default
            .iter_mut()
            .chain(responses.responses.values_mut())
        {
            if let Some(response) = response.as_item_mut() {
                registry.finalize_response(response);
            }
        }
    }

    let mut shared_responses = std::mem::take(&mut registry.components.responses);
    for response in shared_responses
        .values_mut()
        .filter_map(|response| response.as_item_mut())
    {
        registry.finalize_response(response);
    }
    registry.components.responses = shared_responses;

    // Schemars applies Aide's Draft 7 transforms to stored definitions. The
    // OpenAPI 3.1 document uses the 2020-12 spelling for tuple items.
    for schema in registry.components.schemas.values_mut() {
        RecursiveTransform(restore_tuple_keywords).transform(&mut schema.json_schema);
    }
}

struct SchemaRegistry<'a> {
    components: &'a mut Components,
    input_bundles: HashMap<String, ComponentNames>,
    input_components: HashMap<String, String>,
    bundles: HashMap<String, ComponentNames>,
}

impl SchemaRegistry<'_> {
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
