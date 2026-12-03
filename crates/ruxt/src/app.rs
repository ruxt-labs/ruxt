use std::sync::LazyLock;

use aide::{
    axum::routing::ApiMethodRouter,
    openapi::{
        Info, OpenApi, Parameter, ParameterData, ParameterSchemaOrContent, ReferenceOr,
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
    let Some(paths) = document.paths.as_mut() else {
        return;
    };
    for (path, item) in &mut paths.paths {
        let Some(item) = item.as_item_mut() else {
            continue;
        };
        let names: Vec<_> = path
            .split('/')
            .filter_map(|segment| segment.strip_prefix('{')?.strip_suffix('}'))
            .collect();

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
            for (index, &name) in names.iter().enumerate() {
                // Axum strips the star from the capture name. OpenAPI uses the
                // template name verbatim, so keep the typed parameter and rename it.
                let capture = name.strip_prefix('*').unwrap_or(name);
                let existing =
                    operation
                        .parameters
                        .iter_mut()
                        .find_map(|parameter| match parameter {
                            ReferenceOr::Item(Parameter::Path { parameter_data, .. })
                                if parameter_data.name == name
                                    || parameter_data.name == capture =>
                            {
                                Some(parameter_data)
                            }
                            _ => None,
                        });
                if let Some(parameter) = existing {
                    if parameter.name != name {
                        parameter.name = name.into();
                    }
                    parameter.required = true;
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
