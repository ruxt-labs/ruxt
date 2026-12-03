// ANCHOR: handler
use ruxt::{Json, JsonSchema, aide::UseApi};
use serde::Serialize;

#[derive(Serialize, JsonSchema)]
struct Version {
    version: &'static str,
}

async fn version() -> UseApi<Result<Json<Version>, !>, Json<Version>> {
    Ok(Json(Version { version: "0.1.0" })).into()
}
// ANCHOR_END: handler

use ruxt::{
    App, TestClient,
    axum::{
        body::to_bytes,
        http::{Method, StatusCode},
    },
    routing::get,
};
use serde_json::{Value, json};

#[tokio::test]
async fn rust_100_never_type_is_compatible_with_the_json_success_schema() {
    let app = App::new("Version API", "0.1.0").api_route("/version", get(version));
    let (router, document) = app.into_parts();
    let response = TestClient::new(router)
        .request(Method::GET, "/version")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 2_048).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload, json!({ "version": "0.1.0" }));

    let spec = serde_json::to_value(document).unwrap();
    assert!(
        spec["paths"]["/version"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
            .is_object()
    );
}
