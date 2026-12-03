// ANCHOR: program
use ruxt::{App, Json, JsonSchema, routing::post};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    #[schemars(length(min = 1, max = 120))]
    title: String,
}

#[derive(Serialize, JsonSchema)]
struct Preview {
    title: String,
    characters: usize,
}

async fn preview(Json(input): Json<PreviewInput>) -> Json<Preview> {
    let characters = input.title.chars().count();
    Json(Preview {
        title: input.title,
        characters,
    })
}

fn application() -> App {
    App::new("Preview API", "0.1.0").api_route("/preview", post(preview))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    ruxt::axum::serve(listener, application().into_router()).await
}
// ANCHOR_END: program

// ANCHOR: test
#[cfg(test)]
mod tests {
    use super::application;
    use ruxt::{
        TestClient,
        axum::{
            body::to_bytes,
            http::{Method, StatusCode, header},
            response::Response,
        },
    };
    use serde_json::{Value, json};

    async fn payload(response: Response) -> Value {
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn preview_validates_input_and_documents_the_same_constraint() {
        let client = TestClient::new(application().into_router());

        let accepted = client
            .json(Method::POST, "/preview", &json!({ "title": "Ruxt" }))
            .await;
        assert_eq!(accepted.status(), StatusCode::OK);
        assert_eq!(
            payload(accepted).await,
            json!({ "title": "Ruxt", "characters": 4 })
        );

        let rejected = client
            .json(Method::POST, "/preview", &json!({ "title": "" }))
            .await;
        assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            rejected.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        let problem = payload(rejected).await;
        assert_eq!(problem["code"], "validation_error");
        assert_eq!(problem["errors"][0]["pointer"], "/title");

        let response = client.request(Method::GET, "/openapi.json").await;
        assert_eq!(response.status(), StatusCode::OK);
        let document = payload(response).await;
        assert_eq!(document["openapi"], "3.1.0");
        assert_eq!(
            document["components"]["schemas"]["PreviewInput"]["properties"]["title"]["minLength"],
            1
        );
    }
}
// ANCHOR_END: test
