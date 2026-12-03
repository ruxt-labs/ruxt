use std::{
    any::TypeId,
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError},
};

use aide::{
    generate::GenContext,
    openapi::{Operation, Response as ApiResponse},
    operation::{OperationInput, OperationOutput},
};
use axum::{
    body::{Body, Bytes},
    extract::{FromRequest, FromRequestParts, Request},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header, request::Parts},
    response::{IntoResponse, Response},
};
use jsonschema::{ValidationError, Validator, error::ValidationErrorKind};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{ApiError, FieldIssue, InputLocation, error::problem_response, response_schema};

pub(crate) const POSITIONAL_PATH_SCHEMAS: &str = "x-ruxt-positional-path-schemas";
const MAX_FIELD_ISSUES: usize = 32;

struct CompiledValidator {
    schema: Validator,
    constrained_parameters: Vec<String>,
}

type ValidatorSlot = Arc<OnceLock<Result<CompiledValidator, String>>>;
type ValidatorCache = Mutex<HashMap<(TypeId, bool), ValidatorSlot>>;
static VALIDATORS: LazyLock<ValidatorCache> = LazyLock::new(Mutex::default);

/// Extracts validated JSON or returns a JSON response with status 200.
///
/// The request schema is generated from `T`. Place this extractor last in a handler.
#[derive(Clone, Debug)]
pub struct Json<T>(pub T);

/// Returns a JSON response with status 201.
#[derive(Clone, Debug)]
pub struct Created<T>(pub T);

/// Extracts path parameters and validates the resulting type.
///
/// Serialize named fields with request constraints under their incoming names
/// so the extractor can validate their values after parsing.
#[derive(Clone, Debug)]
pub struct Path<T>(pub T);

/// Extracts query parameters and validates the resulting type.
///
/// Serialize named fields with request constraints under their incoming names
/// so the extractor can validate their values after parsing.
#[derive(Clone, Debug)]
pub struct Query<T>(pub T);

impl<S, T> FromRequest<S> for Json<T>
where
    S: Send + Sync,
    T: DeserializeOwned + JsonSchema + 'static,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        if !has_json_content_type(request.headers()) {
            return Err(ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "Send the request body as application/json.",
            ));
        }

        let body = Bytes::from_request(request, state)
            .await
            .map_err(|error| body_read_error(error.status()))?;
        {
            let value: Value = serde_json::from_slice(&body).map_err(|_| invalid_json())?;
            validate::<T>(&value, InputLocation::Body)?;
        }

        // Deserialize from the original bytes so Serde can reject duplicate fields.
        let mut deserializer = serde_json::Deserializer::from_slice(&body);
        let input = serde_path_to_error::deserialize(&mut deserializer).map_err(|error| {
            ApiError::validation(vec![FieldIssue::new(
                InputLocation::Body,
                serde_pointer(error.path()),
                "invalid_value",
                "The value could not be decoded as the requested type.",
            )])
        })?;
        deserializer.end().map_err(|_| invalid_json())?;
        Ok(Self(input))
    }
}

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        json_response(StatusCode::OK, self.0)
    }
}

impl<T: Serialize> IntoResponse for Created<T> {
    fn into_response(self) -> Response {
        json_response(StatusCode::CREATED, self.0)
    }
}

impl<T: JsonSchema> OperationInput for Json<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        response_schema::scope_input(
            ctx,
            operation,
            InputLocation::Body,
            <axum::Json<T> as OperationInput>::operation_input,
        );
    }

    fn inferred_early_responses(
        ctx: &mut GenContext,
        _: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        [
            (400, "Malformed request"),
            (413, "The request body exceeds the allowed size"),
            (415, "Unsupported request content type"),
            (422, "The JSON content does not match the request schema"),
        ]
        .into_iter()
        .map(|(status, description)| (Some(status), problem_response(ctx, description)))
        .collect()
    }
}

impl<T: JsonSchema> OperationOutput for Json<T> {
    type Inner = T;

    fn operation_response(ctx: &mut GenContext, _: &mut Operation) -> Option<ApiResponse> {
        Some(response_schema::response::<T>(
            ctx,
            "application/json",
            None,
        ))
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        Self::operation_response(ctx, operation)
            .map(|response| (Some(200), response))
            .into_iter()
            .collect()
    }
}

impl<T: JsonSchema> OperationOutput for Created<T> {
    type Inner = T;

    fn operation_response(ctx: &mut GenContext, _: &mut Operation) -> Option<ApiResponse> {
        Some(response_schema::response::<T>(
            ctx,
            "application/json",
            Some("Resource created"),
        ))
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        Self::operation_response(ctx, operation)
            .map(|response| (Some(201), response))
            .into_iter()
            .collect()
    }
}

impl<S, T> FromRequestParts<S> for Path<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Serialize + JsonSchema + Send + 'static,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let axum::extract::Path(input) = axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map_err(|error| {
                if error.status().is_server_error() {
                    ApiError::internal("path extractor misconfiguration")
                } else {
                    invalid_parameter(InputLocation::Path)
                }
            })?;
        let value = serde_json::to_value(&input).map_err(ApiError::internal)?;
        let unverified = validate::<T>(&value, InputLocation::Path)?;
        if !unverified.is_empty() {
            let raw = axum::extract::RawPathParams::from_request_parts(parts, state)
                .await
                .map_err(ApiError::internal)?;
            reject_unverified(
                &unverified,
                raw.iter().map(|(name, _)| name),
                InputLocation::Path,
            )?;
        }
        Ok(Self(input))
    }
}

impl<T: JsonSchema> OperationInput for Path<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        response_schema::scope_input(ctx, operation, InputLocation::Path, |ctx, operation| {
            <axum::extract::Path<T> as OperationInput>::operation_input(ctx, operation);
            let schema = ctx.schema.subschema_for::<T>();
            let resolved = ctx.resolve_schema(&schema);
            if resolved.get("properties").is_none() {
                // Aide only documents named parameters. The router associates these
                // schemas with route placeholders during finalization.
                let schemas = match resolved
                    .get("prefixItems")
                    .or_else(|| resolved.get("items"))
                {
                    Some(Value::Array(items)) => Value::Array(items.clone()),
                    Some(item) => {
                        // Axum deserializes a vector of pairs as capture names and values.
                        let resolved_item = <&schemars::Schema>::try_from(item)
                            .map(|schema| ctx.resolve_schema(schema).as_value())
                            .unwrap_or(item);
                        let pair = resolved_item
                            .get("prefixItems")
                            .or_else(|| resolved_item.get("items"))
                            .and_then(Value::as_array)
                            .map(Vec::as_slice);
                        match pair {
                            Some([_, value]) => value.clone(),
                            _ => item.clone(),
                        }
                    }
                    None => resolved
                        .get("additionalProperties")
                        .cloned()
                        .unwrap_or_else(|| Value::Array(vec![schema.as_value().clone()])),
                };
                operation
                    .extensions
                    .insert(POSITIONAL_PATH_SCHEMAS.into(), schemas);
            }
        });
    }

    fn inferred_early_responses(
        ctx: &mut GenContext,
        _: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        vec![(Some(400), problem_response(ctx, "Malformed request"))]
    }
}

impl<S, T> FromRequestParts<S> for Query<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Serialize + JsonSchema + Send + 'static,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // Use the existing decoder for scalar fields, maps, and raw pairs.
        let query = axum::extract::Query::<T>::from_request_parts(parts, state).await;
        let (input, form_fallback) = match query {
            Ok(axum::extract::Query(input)) => (input, false),
            Err(_) => {
                let query = parts.uri.query().unwrap_or_default();
                let input = serde_html_form::from_str(query)
                    .map_err(|_| invalid_parameter(InputLocation::Query))?;
                (input, true)
            }
        };
        let value = serde_json::to_value(&input).map_err(|error| {
            if form_fallback {
                invalid_parameter(InputLocation::Query)
            } else {
                ApiError::internal(error)
            }
        })?;
        let raw_parameters = if form_fallback {
            // Limit the fallback to supplied arrays and preserve scalar decoding errors.
            let raw = query_pairs(&parts.uri)?;
            let mut supplied_array = false;
            for (name, supplied) in &raw {
                match value.get(name) {
                    Some(Value::Array(_)) => supplied_array = true,
                    Some(Value::Null) if supplied.is_empty() => {
                        return Err(invalid_parameter(InputLocation::Query));
                    }
                    _ => {}
                }
            }
            if !supplied_array {
                return Err(invalid_parameter(InputLocation::Query));
            }
            Some(raw)
        } else {
            None
        };

        let unverified = validate::<T>(&value, InputLocation::Query)?;
        if !unverified.is_empty() {
            let raw = match raw_parameters {
                Some(raw) => raw,
                None => query_pairs(&parts.uri)?,
            };
            reject_unverified(
                &unverified,
                raw.iter().map(|(name, _)| name.as_str()),
                InputLocation::Query,
            )?;
        }
        Ok(Self(input))
    }
}

fn query_pairs(uri: &Uri) -> Result<Vec<(String, String)>, ApiError> {
    let axum::extract::Query(raw) =
        axum::extract::Query::try_from_uri(uri).map_err(ApiError::internal)?;
    Ok(raw)
}

impl<T: JsonSchema> OperationInput for Query<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        response_schema::scope_input(
            ctx,
            operation,
            InputLocation::Query,
            <axum::extract::Query<T> as OperationInput>::operation_input,
        );
    }

    fn inferred_early_responses(
        ctx: &mut GenContext,
        _: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        vec![(Some(400), problem_response(ctx, "Malformed request"))]
    }
}

fn validate<T: JsonSchema + 'static>(
    value: &Value,
    location: InputLocation,
) -> Result<Vec<String>, ApiError> {
    let is_body = location == InputLocation::Body;
    let validator_slot = {
        let mut cache = VALIDATORS.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(cache.entry((TypeId::of::<T>(), is_body)).or_default())
    };
    let validator = validator_slot
        .get_or_init(|| {
            let settings = SchemaSettings::draft07();
            let settings = if is_body {
                settings.for_deserialize()
            } else {
                settings.for_serialize()
            };
            let mut schema = settings.into_generator().into_root_schema_for::<T>();
            response_schema::escape_validation_references(&mut schema);
            let validator = jsonschema::options()
                .offline()
                .should_validate_formats(true)
                .build(schema.as_value())
                .map_err(|error| error.to_string())?;
            let constrained_parameters = if is_body {
                Vec::new()
            } else {
                constrained_parameters::<T>()
            };
            Ok(CompiledValidator {
                schema: validator,
                constrained_parameters,
            })
        })
        .as_ref()
        .map_err(ApiError::internal)?;
    if validator.schema.is_valid(value) {
        return Ok(validator
            .constrained_parameters
            .iter()
            .filter(|name| value.get(*name).is_none())
            .cloned()
            .collect());
    }
    let errors: Vec<_> = validator
        .schema
        .iter_errors(value)
        .take(MAX_FIELD_ISSUES)
        .map(|error| schema_issue(error, location))
        .collect();

    let status = if is_body {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::BAD_REQUEST
    };
    Err(ApiError::invalid_input(status, errors))
}

fn constrained_parameters<T: JsonSchema>() -> Vec<String> {
    let input = SchemaSettings::draft07()
        .for_deserialize()
        .into_generator()
        .into_root_schema_for::<T>();
    input
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, schema)| match schema {
            Value::Bool(false) => true,
            Value::Object(schema) => schema.keys().any(|keyword| {
                matches!(
                    keyword.as_str(),
                    "$ref"
                        | "const"
                        | "enum"
                        | "format"
                        | "pattern"
                        | "minLength"
                        | "maxLength"
                        | "minimum"
                        | "maximum"
                        | "exclusiveMinimum"
                        | "exclusiveMaximum"
                        | "multipleOf"
                        | "not"
                        | "allOf"
                        | "anyOf"
                        | "oneOf"
                        | "if"
                        | "minItems"
                        | "maxItems"
                        | "uniqueItems"
                        | "contains"
                        | "minProperties"
                        | "maxProperties"
                )
            }),
            _ => false,
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn reject_unverified<'a>(
    unverified: &[String],
    mut supplied: impl Iterator<Item = &'a str>,
    location: InputLocation,
) -> Result<(), ApiError> {
    if let Some(name) = supplied.find(|name| unverified.iter().any(|field| field == *name)) {
        let mut pointer = String::new();
        push_pointer_segment(&mut pointer, name);
        return Err(ApiError::invalid_input(
            StatusCode::BAD_REQUEST,
            vec![FieldIssue::new(
                location,
                pointer,
                "invalid_value",
                "The decoded parameter could not be validated.",
            )],
        ));
    }
    Ok(())
}

fn schema_issue(error: ValidationError<'_>, location: InputLocation) -> FieldIssue {
    let mut pointer = error.instance_path().to_string();
    let kind = error.kind();
    let message = match kind {
        ValidationErrorKind::Required { property } => {
            if let Some(name) = property.as_str() {
                push_pointer_segment(&mut pointer, name);
            }
            "This field is required.".into()
        }
        ValidationErrorKind::MinLength { limit } => format!("Use at least {limit} characters."),
        ValidationErrorKind::MaxLength { limit } => format!("Use at most {limit} characters."),
        ValidationErrorKind::Minimum { limit } => format!("Use a value of at least {limit}."),
        ValidationErrorKind::Maximum { limit } => format!("Use a value of at most {limit}."),
        ValidationErrorKind::Type { .. } => "The value has the wrong type.".into(),
        ValidationErrorKind::AdditionalProperties { .. } => {
            "Unexpected fields are not allowed.".into()
        }
        ValidationErrorKind::Format { format } => format!("Use the {format} format."),
        _ => "The value does not match the request schema.".into(),
    };
    FieldIssue::new(location, pointer, kind.keyword(), message)
}

fn serde_pointer(path: &serde_path_to_error::Path) -> String {
    use serde_path_to_error::Segment;

    let mut pointer = String::new();
    for segment in path {
        match segment {
            Segment::Seq { index } => push_pointer_segment(&mut pointer, &index.to_string()),
            Segment::Map { key } => push_pointer_segment(&mut pointer, key),
            Segment::Enum { variant } => push_pointer_segment(&mut pointer, variant),
            Segment::Unknown => break,
        }
    }
    pointer
}

fn push_pointer_segment(pointer: &mut String, segment: &str) {
    pointer.push('/');
    pointer.push_str(&segment.replace('~', "~0").replace('/', "~1"));
}

fn has_json_content_type(headers: &HeaderMap) -> bool {
    let Some(value) = headers.get(header::CONTENT_TYPE) else {
        return false;
    };
    if value == "application/json" {
        return true;
    }
    let media_type = value
        .to_str()
        .ok()
        .and_then(|value| value.parse::<mime::Mime>().ok());
    media_type.is_some_and(|media_type| {
        media_type.type_() == mime::APPLICATION
            && (media_type.subtype() == mime::JSON || media_type.suffix() == Some(mime::JSON))
    })
}

fn json_response(status: StatusCode, value: impl Serialize) -> Response {
    let bytes = match serde_json::to_vec(&value) {
        Ok(bytes) => bytes,
        Err(error) => return ApiError::internal(error).into_response(),
    };
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn invalid_json() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "invalid_json",
        "The request body is not valid JSON.",
    )
}

fn invalid_parameter(location: InputLocation) -> ApiError {
    ApiError::invalid_input(
        StatusCode::BAD_REQUEST,
        vec![FieldIssue::new(
            location,
            "",
            "invalid_value",
            "The parameter could not be decoded.",
        )],
    )
}

fn body_read_error(status: StatusCode) -> ApiError {
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::new(
            status,
            "payload_too_large",
            "The request body exceeds the allowed size.",
        )
    } else if status.is_server_error() {
        ApiError::internal("failed to buffer request body")
    } else {
        ApiError::bad_request("The request body could not be read.")
    }
}
