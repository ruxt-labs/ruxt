# Models and input validation

Schemars provides `JsonSchema` to describe a type's schema. `Deserialize` specifies how Serde reads values. `Serialize` specifies how it writes them. Separate request and response types let you choose fields and rules for each direction.

| Ruxt type | Use | Typical derives |
| --- | --- | --- |
| `Json<T>` as an argument | Reads, validates, and deserializes a JSON body. | `Deserialize`, `JsonSchema` |
| `Path<T>` | Parses path parameters. | `Deserialize`, `Serialize`, `JsonSchema` |
| `Query<T>` | Parses query string parameters. | `Deserialize`, `Serialize`, `JsonSchema` |
| `Json<T>` as a return value | Serializes a response with status `200 OK`. | `Serialize`, `JsonSchema` |
| `Created<T>` | Serializes a response with status `201 Created`. | `Serialize`, `JsonSchema` |
| `NoContent` | Returns `204 No Content` with an empty body. | — |

Place `Json<T>` last in a handler that consumes a request body. `State`, `Path`, and `Query` extract values from the other parts of the request. [Extractor order in Axum 0.8](https://docs.rs/axum/0.8.9/axum/extract/index.html#the-order-of-extractors)

## JSON request bodies

Send `Content-Type: application/json`. Ruxt also accepts `application/*+json` media types. It parses the JSON, validates it against the input schema, and then deserializes the original body into `T`. This preserves Serde checks such as rejecting duplicate struct fields.

Use `#[schemars(length(min = 1, max = 120))]` to limit string length and `#[schemars(range(min = 1, max = 100))]` to limit numeric values. `#[serde(deny_unknown_fields)]` restricts the object to its declared fields. The [`/preview` example](tutorials/first-api.md) enforces these rules at request time and describes them in OpenAPI.

Use `#[schemars(rename = "...")]` to set a schema name for a nested model. Serde controls the JSON field names. Ruxt resolves the named schema when it validates nested values and generates the OpenAPI contract.

## Path and query parameters

For named path segments, use a struct with matching field names, such as `id` for `{id}`. Ruxt uses Axum to parse path parameters and scalar queries, with form decoding for query collections. Ruxt validates the serialized Rust values after Serde supplies defaults. Give constrained fields the same names and representations in both Serde directions. Ruxt returns `400` if it cannot validate a supplied constrained parameter in the serialized struct. See `ProductPath` and `QuoteQuery` in the [catalog example](routes.md#module-state).

OpenAPI derives its path parameter list from the route placeholders. Each capture is required. A field filled by a Serde default can also appear in the Rust struct.

For a query collection, send one value with `?id=1` or repeat the parameter name with `?id=1&id=2`. Use `#[serde(default)]` on `Vec<T>` to default an omitted list to empty, or use `Option<Vec<T>>` to represent omission separately. Serialize the collection under its incoming query name so Ruxt can validate it. OpenAPI describes these arrays with `form` serialization.

## Responses

Outgoing JSON is serialized with the Serde settings. The response schema reflects which fields are serialized and under what names. Schema validation runs in the request extractors. Check domain constraints that span fields in the handler, for example with `ApiError::validation`. [Error responses](errors.md)
