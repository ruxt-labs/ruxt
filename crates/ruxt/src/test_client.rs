use axum::{
    Router,
    body::Body,
    http::{Method, Request, header},
    response::Response,
};
use serde::Serialize;
use tower::ServiceExt;

/// Sends requests to a router in process, without opening a listening socket.
#[derive(Clone)]
pub struct TestClient {
    router: Router,
}

impl TestClient {
    pub fn new(router: Router) -> Self {
        Self { router }
    }

    pub async fn send(&self, request: Request<Body>) -> Response {
        let Ok(response) = self.router.clone().oneshot(request).await;
        response
    }

    pub async fn request(&self, method: Method, uri: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("test request URI must be valid");
        self.send(request).await
    }

    pub async fn json(&self, method: Method, uri: &str, body: &impl Serialize) -> Response {
        let bytes = serde_json::to_vec(body).expect("test request must serialize as JSON");
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .expect("test request URI must be valid");
        self.send(request).await
    }
}
