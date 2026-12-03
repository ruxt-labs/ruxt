# OpenAPI and Scalar

Ruxt builds an OpenAPI 3.1 document when you finalize the `App`. `GET /openapi.json` serves the document over HTTP. `GET /docs` serves a Scalar page that reads the specification. Use `App::into_parts()` to obtain the document programmatically.

## Document an operation

Functions such as `get_with` and `post_with` accept a handler and a callback that configures its OpenAPI operation. Use `id` to set a stable operation identifier, `summary` for a short description, and explicit response declarations for domain-specific outcomes. The [catalog example](routes.md) declares a `404` response.

```rust
{{#include ../examples/examples/catalog_api.rs:route}}
```

Ruxt adds request body or parameter schemas for supported inputs. `Json<T>`, `Created<T>`, and `NoContent` describe responses with statuses 200, 201, and 204. Extractors also document their errors. A returned `ApiError` supplies the Problem Details schema, and `response::<404, ApiError>()` documents the specific status for clients. The handler sets the actual response status at runtime.

When you describe an outbound callback with Aide's `callback` operation transform, you can document its body with `input::<Json<T>>()` and its fallback error with `default_response::<ApiError>()`. The callback uses the document's shared schema components.

## Export the document without starting the server

Run this command from the generated application directory.

```text
cargo run --quiet --locked -- openapi --output openapi.json
```

The command writes JSON to stdout by default. It assembles the routes and document without opening an HTTP listener or connecting to a file-backed database. Save the file as a build artifact, compare it with the previous contract, or pass it to a client generator. [Application commands](cli.md#application-commands)

## Specify a schema for `Result<T, !>`

`ruxt::aide::UseApi` lets you specify the type Aide uses to document a response. Here Rust 1.100 checks `Result<Json<Version>, !>`, and the OpenAPI document uses the `Json<Version>` schema.

```rust
{{#include ../examples/tests/infallible.rs:handler}}
```

Register the handler with `ruxt::routing::get(version)`. [`UseApi` in Aide 0.15.1](https://docs.rs/aide/0.15.1/aide/struct.UseApi.html) · [Stabilization of the `!` type](https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/#never-type)
