# Your first HTTP route

Build a `POST /preview` route that accepts a title and returns its length in Unicode scalar values. Ruxt rejects an empty title before the handler runs. The same input constraint appears in OpenAPI.

## Code

Run this example from the Ruxt repository root or copy it to `src/main.rs` in a separate [application that depends on Ruxt](../install.md#add-the-library).

```rust
{{#include ../../examples/examples/first_api.rs:program}}
```

`PreviewInput` describes the input, and `Preview` describes the result. `Json<PreviewInput>` extracts and validates the request body. `Json<Preview>` serializes the response with status `200 OK`. `App::api_route` registers the handler with the router and adds the operation to the OpenAPI document.

## Test a request

If another tutorial server is using port 3000, stop it. Run the example from the Ruxt repository root.

```text
cargo run --locked --manifest-path docs/examples/Cargo.toml --example first_api
```

Send the request from a second terminal.

```sh
curl -i -H 'Content-Type: application/json' \
  --data '{"title":"Ruxt"}' http://127.0.0.1:3000/preview
```

```powershell
Invoke-RestMethod http://127.0.0.1:3000/preview -Method Post -ContentType 'application/json' -Body '{"title":"Ruxt"}'
```

The response contains the original title and its character count.

```json
{"title":"Ruxt","characters":4}
```

Repeat the request with `{"title":""}`. The server returns `422`, and `errors[0].pointer` in the response points to `/title`. [Request and response schemas in Scalar](http://127.0.0.1:3000/docs)

## Next steps

- Add URL parameters and state. [Routes and state](../routes.md)
- Use a test to check the route's behavior. [Testing](../testing.md)
