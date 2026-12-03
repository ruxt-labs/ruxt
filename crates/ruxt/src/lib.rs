//! Typed request validation, problem details, and OpenAPI for Axum.

mod app;
mod error;
mod extract;
mod response_schema;
mod test_client;

pub use aide;
pub use aide::axum::{ApiRouter, routing};
pub use app::App;
pub use axum;
pub use axum::response::NoContent;
pub use error::{ApiError, FieldIssue, InputLocation, Problem};
pub use extract::{Created, Json, Path, Query};
pub use schemars;
pub use schemars::JsonSchema;
pub use test_client::TestClient;
