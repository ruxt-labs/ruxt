use std::fmt;

use aide::{
    generate::GenContext,
    openapi::{Operation, Response as ApiResponse},
    operation::OperationOutput,
};
use axum::{
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use schemars::JsonSchema;
use serde::Serialize;

pub(crate) const PROBLEM_JSON: &str = "application/problem+json";

/// A location where an incoming request value was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InputLocation {
    Body,
    Path,
    Query,
}

/// A validation failure at a JSON Pointer within the input named by `location`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FieldIssue {
    pub location: InputLocation,
    pub pointer: String,
    pub code: String,
    pub message: String,
}

impl FieldIssue {
    pub fn new(
        location: InputLocation,
        pointer: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            location,
            pointer: pointer.into(),
            code: code.into(),
            message: message.into(),
        }
    }
}

/// RFC 9457 problem details with a machine-readable code and optional field errors.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Problem {
    #[serde(rename = "type")]
    pub type_uri: String,
    pub title: String,
    pub status: u16,
    pub code: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<FieldIssue>,
}

/// Error response shared by handlers, request extractors, and app fallbacks.
#[derive(Clone, Debug)]
pub struct ApiError {
    status: StatusCode,
    problem: Box<Problem>,
}

impl ApiError {
    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", detail)
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", detail)
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", detail)
    }

    /// Validate additional application constraints after successful deserialization.
    pub fn validation(errors: Vec<FieldIssue>) -> Self {
        Self::invalid_input(StatusCode::UNPROCESSABLE_ENTITY, errors)
    }

    /// Records a server-side cause and returns a generic problem to the client.
    pub fn internal(cause: impl fmt::Display) -> Self {
        tracing::error!(%cause, "request failed");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "The server could not complete the request.",
        )
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn problem(&self) -> &Problem {
        &self.problem
    }

    pub(crate) fn new(status: StatusCode, code: &'static str, detail: impl Into<String>) -> Self {
        let title = status.canonical_reason().unwrap_or("Request failed");
        Self {
            status,
            problem: Box::new(Problem {
                type_uri: "about:blank".into(),
                title: title.into(),
                status: status.as_u16(),
                code: code.into(),
                detail: detail.into(),
                errors: Vec::new(),
            }),
        }
    }

    pub(crate) fn invalid_input(status: StatusCode, errors: Vec<FieldIssue>) -> Self {
        let mut error = Self::new(status, "validation_error", "The request input is invalid.");
        error.problem.errors = errors;
        error
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.problem.detail)
    }
}

impl std::error::Error for ApiError {}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            [(header::CONTENT_TYPE, PROBLEM_JSON)],
            axum::Json(self.problem),
        )
            .into_response()
    }
}

impl OperationOutput for ApiError {
    type Inner = Problem;

    fn operation_response(ctx: &mut GenContext, _: &mut Operation) -> Option<ApiResponse> {
        Some(problem_response(ctx, "Problem details"))
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        _: &mut Operation,
    ) -> Vec<(Option<u16>, ApiResponse)> {
        vec![(None, problem_response(ctx, "Problem details"))]
    }
}

pub(crate) fn problem_response(ctx: &mut GenContext, description: &str) -> ApiResponse {
    crate::response_schema::response::<Problem>(ctx, PROBLEM_JSON, Some(description))
}
