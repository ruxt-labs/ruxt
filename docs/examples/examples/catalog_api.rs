// ANCHOR: program
use std::{collections::BTreeMap, sync::Arc};

use ruxt::{
    ApiError, ApiRouter, App, Json, JsonSchema, Path, Query, axum::extract::State,
    routing::get_with,
};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
struct Catalog {
    price_cents: Arc<BTreeMap<u32, u32>>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct ProductPath {
    #[schemars(range(min = 1))]
    id: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QuoteQuery {
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
}

fn one() -> u32 {
    1
}

#[derive(Serialize, JsonSchema)]
struct Quote {
    id: u32,
    quantity: u32,
    total_cents: u64,
}

async fn quote(
    State(catalog): State<Catalog>,
    Path(product): Path<ProductPath>,
    Query(query): Query<QuoteQuery>,
) -> Result<Json<Quote>, ApiError> {
    let price = catalog
        .price_cents
        .get(&product.id)
        .ok_or_else(|| ApiError::not_found("This product is absent from the catalog."))?;
    Ok(Json(Quote {
        id: product.id,
        quantity: query.quantity,
        total_cents: u64::from(*price) * u64::from(query.quantity),
    }))
}

fn application() -> App {
    let catalog = Catalog {
        price_cents: Arc::new(BTreeMap::from([(1, 299), (2, 450)])),
    };
    // ANCHOR: route
    let routes = ApiRouter::new()
        .api_route(
            "/products/{id}/quote",
            get_with(quote, |op| {
                op.id("quote_product")
                    .summary("Calculate the price of an order")
                    .response::<404, ApiError>()
            }),
        )
        .with_state(catalog);
    App::new("Catalog API", "0.1.0").merge(routes)
    // ANCHOR_END: route
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    ruxt::axum::serve(listener, application().into_router()).await
}
// ANCHOR_END: program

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
    async fn route_checks_parameters_and_reports_missing_products() {
        let client = TestClient::new(application().into_router());
        for (uri, quantity, total_cents) in [
            ("/products/2/quote", 1, 450),
            ("/products/2/quote?quantity=3", 3, 1350),
        ] {
            let response = client.request(Method::GET, uri).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                payload(response).await,
                json!({ "id": 2, "quantity": quantity, "total_cents": total_cents })
            );
        }

        let response = client
            .request(Method::GET, "/products/2/quote?quantity=0")
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(payload(response).await["errors"][0]["location"], "query");

        let response = client.request(Method::GET, "/products/0/quote").await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(payload(response).await["errors"][0]["location"], "path");

        let response = client.request(Method::GET, "/products/3/quote").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        assert_eq!(payload(response).await["code"], "not_found");

        let spec = payload(client.request(Method::GET, "/openapi.json").await).await;
        let operation = &spec["paths"]["/products/{id}/quote"]["get"];
        assert_eq!(operation["operationId"], "quote_product");
        assert!(
            operation["responses"]["404"]["content"]["application/problem+json"]["schema"]
                .is_object()
        );
    }
}
