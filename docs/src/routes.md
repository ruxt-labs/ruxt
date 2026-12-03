# Routes and state

`App::new(name, version)` creates an application and sets the OpenAPI `info` metadata. Add routes with `App::api_route` and the functions in `ruxt::routing`, such as `get`, `post`, `put`, and `delete`. Chain the method builders to register several HTTP methods at the same path. For a path such as `/products/{id}`, you can extract `{id}` with `Path<T>`.

## Module state

Create an `ApiRouter`, register its handlers, and supply their state with `ApiRouter::with_state`. Add the module to the application with `App::merge`. Handlers extract state with `ruxt::axum::extract::State`. For a SQLite application, the state can be a `SqlitePool`.

In this example, `GET /products/{id}/quote` looks up a price in the catalog, multiplies it by the quantity, and returns the total in cents. The handler takes `id` from the path and `quantity` from the query string. The route explicitly documents a `404` response for an unknown product.

```rust
{{#include ../examples/examples/catalog_api.rs:program}}
```

Run the example from the Ruxt repository root. Stop any previous tutorial server using port 3000 first.

```text
cargo run --locked --manifest-path docs/examples/Cargo.toml --example catalog_api
```

```sh
curl -sS 'http://127.0.0.1:3000/products/2/quote?quantity=3'
```

```json
{"id":2,"quantity":3,"total_cents":1350}
```

In PowerShell, use `Invoke-RestMethod 'http://127.0.0.1:3000/products/2/quote?quantity=3'`. The handler defaults to a quantity of `1`. Ruxt returns `400` for `quantity=0`. The handler returns `404` for `id=3`. [Input validation](models.md) · [Documenting OpenAPI responses](openapi.md)

## Configure and finalize the application

| Method | Result |
| --- | --- |
| `App::into_router()` | Returns an `axum::Router` for `axum::serve` or `TestClient`. |
| `App::into_parts()` | Returns the same router and the `aide::openapi::OpenApi` document. |
| `App::body_limit(bytes)` | Limits buffered request bodies, including bodies read by `Json<T>`. The default is 2 MiB. |
| `App::with_tracing(false)` | Disables Ruxt's HTTP tracing layer. |

Ruxt adds `GET /healthz`, `GET /openapi.json`, and `GET /docs` when you call `into_router` or `into_parts`. Reserve these paths for the built-in routes. Requests for an unknown route return `404`. An unsupported method on a registered path returns `405`. [Error format](errors.md)
