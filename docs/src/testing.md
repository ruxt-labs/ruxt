# Testing

`TestClient` sends requests to an `axum::Router` in-process. Each request goes through routing, input extraction and validation, the handler, and response serialization. The test runs without opening a listening port.

| Method | When to use it |
| --- | --- |
| `TestClient::new(router)` | Pass the result of `App::into_router()` or another ready-to-use `axum::Router`. |
| `client.request(method, uri)` | Send a request with an empty body, such as a `GET` or `DELETE`. |
| `client.json(method, uri, &value)` | Send a serializable value with `Content-Type: application/json`. |
| `client.send(request)` | Pass a `Request<Body>` with custom headers or a raw body. |

## Test a handler and its schema

Put this test module after the [`POST /preview` code](tutorials/first-api.md). The first request checks the handler response. The second checks the error status, content type, and field pointer. The test then reads the matching constraint from `/openapi.json`.

```rust
{{#include ../examples/examples/first_api.rs:test}}
```

To use this test in your application, add `serde_json = "1"` to `[dev-dependencies]`. The guide's examples already declare this dependency. Run the tests on both supported compilers from the Ruxt repository root.

```text
cargo +1.100.0 test --locked --all-targets --manifest-path docs/examples/Cargo.toml
cargo +1.100.1 test --locked --all-targets --manifest-path docs/examples/Cargo.toml
```

In the generated application directory, generate `Cargo.lock` and run `cargo test --locked`. The tests open a `sqlite::memory:` pool, apply the embedded migrations, and check CRUD and OpenAPI. Use a separate temporary database for each test that checks file storage or persistence across restarts.
