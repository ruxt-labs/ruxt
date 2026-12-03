use std::collections::BTreeMap;

use ruxt::{
    ApiError, ApiRouter, App, Created, Json, JsonSchema, NoContent, Path, Query, TestClient,
    aide::UseApi,
    axum::{
        body::{self, Body},
        http::{Method, Request, StatusCode, header},
        response::Response,
    },
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewItem {
    #[schemars(length(min = 2, max = 10))]
    name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Filters {
    #[schemars(range(min = 1, max = 10))]
    quantity: u32,
}

#[derive(Serialize, JsonSchema)]
struct Item {
    id: u32,
    name: String,
    quantity: u32,
}

async fn create(
    Path(id): Path<u32>,
    Query(filters): Query<Filters>,
    Json(item): Json<NewItem>,
) -> Result<Created<Item>, ApiError> {
    Ok(Created(Item {
        id,
        name: item.name,
        quantity: filters.quantity,
    }))
}

fn client() -> TestClient {
    TestClient::new(
        App::new("Contract test", "0.1.0")
            .body_limit(64)
            .api_route("/items/{id}", post(create))
            .api_route("/empty", delete(|| async { NoContent }))
            .into_router(),
    )
}

async fn payload(response: Response) -> Value {
    let bytes = body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn problem(response: Response, status: StatusCode, code: &str) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let body = payload(response).await;
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    body
}

#[tokio::test]
async fn typed_json_route_can_use_an_infallible_result() {
    async fn item() -> UseApi<Result<Json<Item>, !>, Json<Item>> {
        Ok(Json(Item {
            id: 1,
            name: "example".into(),
            quantity: 2,
        }))
        .into()
    }

    let client = TestClient::new(
        App::new("Contract test", "0.1.0")
            .api_route("/item", get(item))
            .into_router(),
    );
    let response = client.request(Method::GET, "/item").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        payload(response).await,
        json!({"id": 1, "name": "example", "quantity": 2})
    );

    let document = payload(client.request(Method::GET, "/openapi.json").await).await;
    assert!(
        document["paths"]["/item"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
            .is_object()
    );
}

#[tokio::test]
async fn request_and_openapi_report_the_same_contract() {
    let client = client();
    let response = client
        .json(
            Method::POST,
            "/items/123?quantity=2",
            &json!({"name": "ok"}),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        payload(response).await,
        json!({"id": 123, "name": "ok", "quantity": 2})
    );

    let response = client.request(Method::GET, "/openapi.json").await;
    assert_eq!(response.status(), StatusCode::OK);
    let document = payload(response).await;
    assert_eq!(document["info"]["title"], "Contract test");
    let operation = &document["paths"]["/items/{id}"]["post"];
    let parameters = operation["parameters"].as_array().unwrap();
    let id = parameters
        .iter()
        .find(|parameter| parameter["name"] == "id")
        .unwrap();
    assert_eq!(id["in"], "path");
    assert_eq!(id["required"], true);
    assert_eq!(id["schema"]["type"], "integer");
    let quantity = parameters
        .iter()
        .find(|parameter| parameter["name"] == "quantity")
        .unwrap();
    assert_eq!(quantity["schema"]["maximum"], 10);
    for status in ["400", "413", "415", "422", "default"] {
        assert!(
            operation["responses"][status]["content"]["application/problem+json"]["schema"]
                .is_object()
        );
    }
    let problem_schema =
        operation["responses"]["default"]["content"]["application/problem+json"]["schema"]["$ref"]
            .as_str()
            .and_then(|reference| reference.strip_prefix('#'))
            .and_then(|pointer| document.pointer(pointer))
            .unwrap();
    assert!(problem_schema["properties"]["errors"].is_object());
    assert!(
        !problem_schema["required"]
            .as_array()
            .unwrap()
            .contains(&json!("errors"))
    );
    assert!(operation["responses"]["201"]["content"]["application/json"].is_object());
    assert!(document["paths"]["/empty"]["delete"]["responses"]["204"].is_object());
    assert_eq!(
        document["components"]["schemas"]["NewItem"]["properties"]["name"]["minLength"],
        2
    );
}

#[tokio::test]
async fn openapi_path_uses_value_schemas_for_sequence_and_map_captures() {
    let client = TestClient::new(
        App::new("Path collections", "0.1.0")
            .api_route(
                "/sequence/{first}/{second}",
                get(|Path(values): Path<Vec<u32>>| async move { Json(values) }),
            )
            .api_route(
                "/map/{first}/{second}",
                get(|Path(values): Path<BTreeMap<String, u32>>| async move { Json(values) }),
            )
            .api_route(
                "/pairs/{first}/{second}",
                get(|Path(values): Path<Vec<(String, u32)>>| async move { Json(values) }),
            )
            .into_router(),
    );

    assert_eq!(
        payload(client.request(Method::GET, "/sequence/5/7").await).await,
        json!([5, 7])
    );
    assert_eq!(
        payload(client.request(Method::GET, "/map/5/7").await).await,
        json!({"first": 5, "second": 7})
    );
    assert_eq!(
        payload(client.request(Method::GET, "/pairs/5/7").await).await,
        json!([["first", 5], ["second", 7]])
    );

    let document = payload(client.request(Method::GET, "/openapi.json").await).await;
    for path in [
        "/sequence/{first}/{second}",
        "/map/{first}/{second}",
        "/pairs/{first}/{second}",
    ] {
        let parameters = document["paths"][path]["get"]["parameters"]
            .as_array()
            .unwrap();
        assert_eq!(parameters.len(), 2);
        for (parameter, name) in parameters.iter().zip(["first", "second"]) {
            assert_eq!(parameter["name"], name);
            assert_eq!(parameter["in"], "path");
            assert_eq!(parameter["required"], true);
            assert_eq!(parameter["schema"]["type"], "integer");
        }
    }
}

#[tokio::test]
async fn openapi_path_matches_wildcard_template_names() {
    #[derive(Deserialize, Serialize, JsonSchema)]
    struct AssetPath {
        /// Path to the asset.
        tail: String,
    }

    let client = TestClient::new(
        App::new("Wildcard", "0.1.0")
            .api_route(
                "/assets/{*tail}",
                get(|Path(path): Path<AssetPath>| async move { Json(path.tail) }),
            )
            .into_router(),
    );
    let value = payload(client.request(Method::GET, "/assets/images/logo.svg").await).await;
    assert_eq!(value, "images/logo.svg");
    let value = payload(
        client
            .request(Method::GET, "/assets/images%2Flogo.svg")
            .await,
    )
    .await;
    assert_eq!(value, "images/logo.svg");

    let document = payload(client.request(Method::GET, "/openapi.json").await).await;
    let parameters = document["paths"]["/assets/{*tail}"]["get"]["parameters"]
        .as_array()
        .unwrap();
    assert_eq!(parameters.len(), 1);
    assert_eq!(parameters[0]["name"], "*tail");
    assert_eq!(parameters[0]["in"], "path");
    assert_eq!(parameters[0]["required"], true);
    assert_eq!(parameters[0]["description"], "Path to the asset.");
}

#[tokio::test]
async fn json_accepts_structured_suffix_and_mixed_case_media_types() {
    let client = client();
    for content_type in [
        "application/vnd.ruxt+json; charset=UTF-8",
        "Application/JSON",
    ] {
        let response = client
            .send(
                Request::post("/items/1?quantity=2")
                    .header(header::CONTENT_TYPE, content_type)
                    .body(Body::from(r#"{"name":"ok"}"#))
                    .unwrap(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            payload(response).await,
            json!({"id": 1, "name": "ok", "quantity": 2})
        );
    }
}

#[tokio::test]
async fn url_parameters_with_hidden_constraints_fail_closed_only_when_supplied() {
    fn default_quantity() -> u32 {
        1
    }

    #[derive(Deserialize, Serialize, JsonSchema)]
    struct Parameters {
        #[serde(default = "default_quantity", skip_serializing)]
        #[schemars(range(min = 1, max = 10))]
        quantity: u32,
    }

    let client = TestClient::new(
        App::new("Hidden parameters", "0.1.0")
            .api_route(
                "/query",
                get(
                    |Query(parameters): Query<Parameters>| async move { Json(parameters.quantity) },
                ),
            )
            .api_route(
                "/path/{quantity}",
                get(|Path(parameters): Path<Parameters>| async move { Json(parameters.quantity) }),
            )
            .into_router(),
    );

    assert_eq!(
        payload(client.request(Method::GET, "/query").await).await,
        1
    );
    for (uri, location) in [
        ("/query?quantity=11", "query"),
        ("/query?quant%69ty=0", "query"),
        ("/query?quantity=5", "query"),
        ("/path/11", "path"),
    ] {
        let body = problem(
            client.request(Method::GET, uri).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        )
        .await;
        assert_eq!(body["errors"][0]["location"], location);
        assert_eq!(body["errors"][0]["pointer"], "/quantity");
    }
}

#[tokio::test]
async fn malformed_and_invalid_inputs_return_safe_specific_errors() {
    let client = client();
    let invalid_path = client
        .json(
            Method::POST,
            "/items/wrong?quantity=1",
            &json!({"name": "ok"}),
        )
        .await;
    let body = problem(invalid_path, StatusCode::BAD_REQUEST, "validation_error").await;
    assert_eq!(body["errors"][0]["location"], "path");

    let invalid_query = client
        .json(Method::POST, "/items/1?quantity=11", &json!({"name": "ok"}))
        .await;
    let body = problem(invalid_query, StatusCode::BAD_REQUEST, "validation_error").await;
    assert_eq!(body["errors"][0]["pointer"], "/quantity");

    let invalid_body = client
        .json(Method::POST, "/items/1?quantity=1", &json!({"name": "x"}))
        .await;
    let body = problem(
        invalid_body,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    )
    .await;
    assert_eq!(body["errors"][0]["pointer"], "/name");
    assert_eq!(body["errors"][0]["code"], "minLength");

    let missing_field = client
        .json(Method::POST, "/items/1?quantity=1", &json!({}))
        .await;
    let body = problem(
        missing_field,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    )
    .await;
    assert_eq!(body["errors"][0]["pointer"], "/name");
    assert_eq!(body["errors"][0]["code"], "required");

    let type_error = client
        .json(
            Method::POST,
            "/items/1?quantity=1",
            &json!({"name": 918576}),
        )
        .await;
    let body = problem(
        type_error,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    )
    .await;
    assert!(!body.to_string().contains("918576"));

    let unexpected = client
        .json(
            Method::POST,
            "/items/1?quantity=1",
            &json!({"name": "ok", "secret-parameter": 5}),
        )
        .await;
    let body = problem(
        unexpected,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    )
    .await;
    assert!(!body.to_string().contains("secret-parameter"));

    for (body, content_type, status, code) in [
        (
            "{",
            "application/json",
            StatusCode::BAD_REQUEST,
            "invalid_json",
        ),
        (
            "{}",
            "text/plain",
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
        (
            r#"{"name":"ab","name":"cd"}"#,
            "application/json",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
    ] {
        let response = client
            .send(
                Request::builder()
                    .method(Method::POST)
                    .uri("/items/1?quantity=1")
                    .header(header::CONTENT_TYPE, content_type)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await;
        problem(response, status, code).await;
    }

    let oversized = client
        .json(
            Method::POST,
            "/items/1?quantity=1",
            &json!({"name": "m".repeat(65)}),
        )
        .await;
    problem(
        oversized,
        StatusCode::PAYLOAD_TOO_LARGE,
        "payload_too_large",
    )
    .await;
}

#[tokio::test]
async fn fallbacks_keep_protocol_headers_and_builtin_routes_are_available() {
    let client = client();
    let not_found = client.request(Method::GET, "/absent").await;
    problem(not_found, StatusCode::NOT_FOUND, "not_found").await;

    let bad_method = client.request(Method::PUT, "/items/1").await;
    assert_eq!(bad_method.headers()[header::ALLOW], "POST");
    problem(
        bad_method,
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
    )
    .await;

    let no_content = client.request(Method::DELETE, "/empty").await;
    assert_eq!(no_content.status(), StatusCode::NO_CONTENT);
    assert!(
        body::to_bytes(no_content.into_body(), 1)
            .await
            .unwrap()
            .is_empty()
    );

    let health = client.request(Method::GET, "/healthz").await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(health.headers()[header::CONTENT_TYPE], "application/json");
    let health = body::to_bytes(health.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(health.as_ref(), br#"{"status":"ok"}"#);

    let docs = client.request(Method::GET, "/docs").await;
    assert_eq!(docs.status(), StatusCode::OK);
    assert_eq!(
        docs.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    let page = body::to_bytes(docs.into_body(), usize::MAX).await.unwrap();
    assert!(String::from_utf8_lossy(&page).contains("/openapi.json"));
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct DirectionalPayload {
    #[serde(skip_serializing)]
    input_only: String,
    #[serde(skip_deserializing)]
    output_only: String,
    node: DirectionalNode,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct DirectionalNode {
    #[serde(rename(serialize = "label", deserialize = "heading"))]
    heading: String,
    children: Vec<DirectionalNode>,
}

fn resolve_schema<'a>(document: &'a Value, schema: &'a Value) -> &'a Value {
    match schema["$ref"].as_str() {
        Some(reference) => document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap(),
        None => schema,
    }
}

#[tokio::test]
async fn interleaved_apps_keep_their_own_input_schema_definitions() {
    #[derive(Deserialize, JsonSchema)]
    struct LeftPayload {
        left: u32,
    }

    #[derive(Deserialize, JsonSchema)]
    struct RightPayload {
        right: String,
    }

    #[derive(Deserialize, Serialize, JsonSchema)]
    enum Mode {
        Fast,
        Slow,
    }

    #[derive(Deserialize, Serialize, JsonSchema)]
    struct Filters {
        filter: Mode,
    }

    let left_module = ApiRouter::new().api_route(
        "/item",
        post(|Json(input): Json<LeftPayload>| async move { Json(input.left) }),
    );
    let right_module = ApiRouter::new().api_route(
        "/item/{selected}",
        post(
            |Path(_): Path<Mode>, Query(_): Query<Filters>, Json(input): Json<RightPayload>| async move {
                Json(input.right)
            },
        ),
    );
    let left = App::new("Left", "0.1.0").merge(left_module);
    let right = App::new("Right", "0.1.0").merge(right_module);
    let left = TestClient::new(left.into_router());
    let right = TestClient::new(right.into_router());

    let left = payload(left.request(Method::GET, "/openapi.json").await).await;
    let right = payload(right.request(Method::GET, "/openapi.json").await).await;
    let left_operation = &left["paths"]["/item"]["post"];
    let right_operation = &right["paths"]["/item/{selected}"]["post"];

    for (document, operation, field, kind) in [
        (&left, left_operation, "left", "integer"),
        (&right, right_operation, "right", "string"),
    ] {
        let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
        assert_eq!(
            resolve_schema(document, schema)["properties"][field]["type"],
            kind
        );
        let document = document.to_string();
        assert!(!document.contains("x-ruxt-input-definitions"));
        assert!(!document.contains("/$defs/ruxt-input/"));
    }
    assert!(left["components"]["schemas"].get("RightPayload").is_none());
    assert!(right["components"]["schemas"].get("LeftPayload").is_none());
    let parameters = right_operation["parameters"].as_array().unwrap();
    assert_eq!(parameters.len(), 2);
    assert_eq!(
        parameters[0]["schema"]["$ref"],
        parameters[1]["schema"]["$ref"]
    );
    for parameter in parameters {
        assert_eq!(
            resolve_schema(&right, &parameter["schema"])["enum"],
            json!(["Fast", "Slow"])
        );
    }
}

#[tokio::test]
async fn openapi_uses_the_serialize_contract_for_nested_response_types() {
    let client = TestClient::new(
        App::new("Directional", "0.1.0")
            .api_route(
                "/directional",
                get(|| async {
                    Json(DirectionalPayload {
                        input_only: String::new(),
                        output_only: "generated".into(),
                        node: DirectionalNode {
                            heading: "example".into(),
                            children: Vec::new(),
                        },
                    })
                })
                .post(|Json(mut input): Json<DirectionalPayload>| async move {
                    input.output_only = input.input_only.clone();
                    Created(input)
                }),
            )
            .into_router(),
    );
    let body = json!({"input_only":"hello", "node":{"heading":"parent", "children":[{"heading":"child", "children":[]}]}});
    let response = client.json(Method::POST, "/directional", &body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        payload(response).await,
        json!({"output_only":"hello", "node":{"label":"parent", "children":[{"label":"child", "children":[]}]}})
    );

    let document = payload(client.request(Method::GET, "/openapi.json").await).await;
    let operation = &document["paths"]["/directional"]["post"];
    let request = &operation["requestBody"]["content"]["application/json"]["schema"];
    let created = &operation["responses"]["201"]["content"]["application/json"]["schema"];
    let found = &document["paths"]["/directional"]["get"]["responses"]["200"]["content"]["application/json"]
        ["schema"];
    assert_ne!(request["$ref"], created["$ref"]);
    assert_eq!(found["$ref"], created["$ref"]);

    let input_properties = &resolve_schema(&document, request)["properties"];
    let output_properties = &resolve_schema(&document, created)["properties"];
    assert!(input_properties["input_only"].is_object());
    assert!(input_properties["output_only"].is_null());
    assert!(output_properties["input_only"].is_null());
    assert!(output_properties["output_only"].is_object());

    let input_node = resolve_schema(&document, &input_properties["node"]);
    let output_node = resolve_schema(&document, &output_properties["node"]);
    assert!(input_node["properties"]["heading"].is_object());
    assert!(output_node["properties"]["label"].is_object());
    assert_eq!(
        output_node["properties"]["children"]["items"]["$ref"],
        output_properties["node"]["$ref"]
    );
    assert!(!document.to_string().contains("x-ruxt-output-definitions"));
}

#[tokio::test]
async fn nested_tuples_use_openapi_31_prefix_items() {
    #[derive(Deserialize, Serialize, JsonSchema)]
    struct Pair {
        value: (u32, bool),
    }

    let client = TestClient::new(
        App::new("Tuple contract", "0.1.0")
            .api_route(
                "/pair",
                post(|Json(input): Json<Pair>| async move { Json(input) }),
            )
            .into_router(),
    );
    let example = json!({"value": [5, true]});
    let response = client.json(Method::POST, "/pair", &example).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(payload(response).await, example);
    problem(
        client
            .json(Method::POST, "/pair", &json!({"value": [true, 5]}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    )
    .await;

    let document = payload(client.request(Method::GET, "/openapi.json").await).await;
    let operation = &document["paths"]["/pair"]["post"];
    for schema in [
        &operation["requestBody"]["content"]["application/json"]["schema"],
        &operation["responses"]["200"]["content"]["application/json"]["schema"],
    ] {
        let value = &resolve_schema(&document, schema)["properties"]["value"];
        assert_eq!(value["prefixItems"][0]["type"], "integer");
        assert_eq!(value["prefixItems"][1]["type"], "boolean");
        assert_eq!(value["minItems"], 2);
        assert_eq!(value["maxItems"], 2);
    }
}
