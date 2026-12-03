use std::sync::LazyLock;

use aide::{
    axum::routing::ApiMethodRouter,
    openapi::{
        Components, Info, OpenApi, Parameter, ParameterData, ParameterSchemaOrContent, ReferenceOr,
        SchemaObject,
    },
    scalar::Scalar,
};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Request},
    http::{StatusCode, header},
    routing::get,
};
use schemars::json_schema;
use serde_json::Value;
use tower_http::trace::TraceLayer;

use crate::{ApiError, ApiRouter, extract::POSITIONAL_PATH_SCHEMAS};

const DEFAULT_BODY_LIMIT_BYTES: usize = 2 * 1024 * 1024;
const OPENAPI_PATH: &str = "/openapi.json";
static DOCS_HTML: LazyLock<Bytes> = LazyLock::new(|| {
    Scalar::new(OPENAPI_PATH)
        .with_title("API reference")
        .html()
        .into()
});

/// Builds an Axum router with shared problem responses, documentation, and liveness.
///
/// Provide state with `ApiRouter::with_state` before merging a module into the app.
#[must_use]
pub struct App {
    router: ApiRouter,
    info: Info,
    body_limit: usize,
    tracing: bool,
}

impl App {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            router: ApiRouter::new(),
            info: Info {
                title: name.into(),
                version: version.into(),
                ..Info::default()
            },
            body_limit: DEFAULT_BODY_LIMIT_BYTES,
            tracing: true,
        }
    }

    /// Registers a stateless handler and documents it together with its request/response types.
    pub fn api_route(mut self, path: &str, methods: ApiMethodRouter) -> Self {
        self.router = self.router.api_route(path, methods);
        self
    }

    pub fn merge(mut self, router: ApiRouter) -> Self {
        self.router = self.router.merge(router);
        self
    }

    /// Limits buffered request bodies, including bodies read by `ruxt::Json`.
    pub fn body_limit(mut self, bytes: usize) -> Self {
        self.body_limit = bytes;
        self
    }

    pub fn with_tracing(mut self, enabled: bool) -> Self {
        self.tracing = enabled;
        self
    }

    /// Finalizes the router, including `/docs`, `/openapi.json`, and `/healthz`.
    pub fn into_router(self) -> Router {
        self.into_parts().0
    }

    /// Finalizes the router and returns the same OpenAPI document it serves.
    pub fn into_parts(self) -> (Router, OpenApi) {
        let mut document = OpenApi {
            info: self.info,
            ..OpenApi::default()
        };
        let router = self.router.finish_api(&mut document);
        complete_path_parameters(&mut document);
        crate::response_schema::finalize(&mut document);
        let spec = Bytes::from(serde_json::to_vec(&document).expect("serialize OpenAPI document"));

        let router = router
            .route(
                OPENAPI_PATH,
                get(move || async move { ([(header::CONTENT_TYPE, "application/json")], spec) }),
            )
            .route(
                "/docs",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                        DOCS_HTML.clone(),
                    )
                }),
            )
            .route(
                "/healthz",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        Bytes::from_static(br#"{"status":"ok"}"#),
                    )
                }),
            )
            .fallback(|| async { ApiError::not_found("No route matches this request.") })
            .method_not_allowed_fallback(|| async {
                ApiError::new(
                    StatusCode::METHOD_NOT_ALLOWED,
                    "method_not_allowed",
                    "This route does not accept the requested HTTP method.",
                )
            })
            .layer(DefaultBodyLimit::max(self.body_limit));

        let router = if self.tracing {
            router.layer(TraceLayer::new_for_http().make_span_with(|request: &Request| {
                tracing::info_span!("http.request", method = %request.method(), path = request.uri().path())
            }))
        } else {
            router
        };
        (router, document)
    }
}

fn complete_path_parameters(document: &mut OpenApi) {
    let components = document.components.as_ref();
    let Some(paths) = document.paths.as_mut() else {
        return;
    };
    for (path, item) in &mut paths.paths {
        let Some(item) = item.as_item_mut() else {
            continue;
        };
        let names: Vec<_> = path
            .split('/')
            .filter_map(path_capture_name)
            .map(|name| (name, name.strip_prefix('*').unwrap_or(name)))
            .collect();

        normalize_path_parameters(&mut item.parameters, &names);
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.options,
            &mut item.head,
            &mut item.patch,
            &mut item.trace,
        ];
        for operation in operations.into_iter().flatten() {
            let schemas = operation.extensions.shift_remove(POSITIONAL_PATH_SCHEMAS);
            normalize_path_parameters(&mut operation.parameters, &names);
            for (index, &(name, _)) in names.iter().enumerate() {
                // A generated operation parameter would override an inherited annotation.
                if operation
                    .parameters
                    .iter()
                    .chain(&item.parameters)
                    .any(|parameter| required_path_name(parameter, components) == Some(name))
                {
                    continue;
                }

                let schema = schemas
                    .as_ref()
                    .and_then(|schemas| match schemas {
                        Value::Array(schemas) => schemas.get(index),
                        schema => Some(schema),
                    })
                    .and_then(|schema| schemars::Schema::try_from(schema.clone()).ok())
                    .unwrap_or_else(|| json_schema!({ "type": "string" }));
                operation
                    .parameters
                    .push(ReferenceOr::Item(Parameter::Path {
                        parameter_data: ParameterData {
                            name: name.into(),
                            required: true,
                            format: ParameterSchemaOrContent::Schema(SchemaObject {
                                json_schema: schema,
                                example: None,
                                external_docs: None,
                            }),
                            description: None,
                            deprecated: None,
                            example: None,
                            examples: Default::default(),
                            explode: None,
                            extensions: Default::default(),
                        },
                        style: Default::default(),
                    }));
            }
        }
    }
}

fn normalize_path_parameters(parameters: &mut Vec<ReferenceOr<Parameter>>, names: &[(&str, &str)]) {
    parameters.retain_mut(|parameter| {
        let ReferenceOr::Item(Parameter::Path { parameter_data, .. }) = parameter else {
            return true;
        };
        // A Path DTO can include defaulted fields. Match only route captures.
        let Some(name) = names.iter().find_map(|&(name, capture)| {
            (parameter_data.name == name || parameter_data.name == capture).then_some(name)
        }) else {
            return false;
        };
        // Axum strips the star from catch-all capture names.
        if parameter_data.name != name {
            parameter_data.name = name.into();
        }
        parameter_data.required = true;
        true
    });
}

fn required_path_name<'a>(
    parameter: &'a ReferenceOr<Parameter>,
    components: Option<&'a Components>,
) -> Option<&'a str> {
    let parameter = match parameter {
        ReferenceOr::Item(parameter) => parameter,
        ReferenceOr::Reference { reference, .. } => {
            let key = reference.strip_prefix("#/components/parameters/")?;
            components?.parameters.get(key)?.as_item()?
        }
    };
    let Parameter::Path { parameter_data, .. } = parameter else {
        return None;
    };
    parameter_data
        .required
        .then_some(parameter_data.name.as_str())
}

fn path_capture_name(segment: &str) -> Option<&str> {
    let mut remaining = segment;
    loop {
        let (_, after_open) = remaining.split_once('{')?;
        // Matchit escapes a literal opening brace by doubling it.
        if let Some(after_literal) = after_open.strip_prefix('{') {
            remaining = after_literal;
        } else {
            return after_open.split_once('}').map(|(name, _)| name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn path_item_component_parameter_satisfies_capture() {
        let mut document = serde_json::from_str(
            r##"{
            "openapi": "3.1.0",
            "info": {"title": "Local parameter reference", "version": "0.1.1"},
            "paths": {"/items/{id}": {
                "parameters": [{"$ref": "#/components/parameters/ItemId"}],
                "get": {"responses": {"200": {"description": "OK"}}}
            }},
            "components": {"parameters": {"ItemId": {
                "in": "path", "name": "id", "required": true, "schema": {"type": "integer"}
            }}}
        }"##,
        )
        .unwrap();
        complete_path_parameters(&mut document);

        let document = serde_json::to_value(document).unwrap();
        let path = &document["paths"]["/items/{id}"];
        assert_eq!(
            path["parameters"],
            json!([{"$ref": "#/components/parameters/ItemId"}])
        );
        assert!(path["get"].get("parameters").is_none());
    }
}
