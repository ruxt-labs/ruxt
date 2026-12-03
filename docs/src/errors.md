# Error responses

Ruxt extractors, `ApiError`, and built-in router error responses return `Content-Type: application/problem+json`. The `Problem` object follows the Problem Details format. The `code` and `errors` fields add a Ruxt error code and field-level details. [RFC 9457, Section 3](https://www.rfc-editor.org/rfc/rfc9457.html#section-3)

| Condition | HTTP status | `code` |
| --- | ---: | --- |
| Malformed JSON body | 400 | `invalid_json` |
| A path or query parameter fails to parse or violates a constraint | 400 | `validation_error` |
| Body exceeds the buffer limit | 413 | `payload_too_large` |
| Unsupported or missing `Content-Type` for `Json<T>` | 415 | `unsupported_media_type` |
| Parsed JSON violates the schema or deserialization rules | 422 | `validation_error` |
| Missing resource or route | 404 | `not_found` |
| Unsupported method on a registered path | 405 | `method_not_allowed` |
| Handler detects a conflict | 409 | `conflict` |
| Internal error | 500 | `internal_error` |

Reading a missing note returns this object.

```json
{
  "type": "about:blank",
  "title": "Not Found",
  "status": 404,
  "code": "not_found",
  "detail": "No note exists with that ID."
}
```

Clients can use `code` to identify the error, and `detail` explains the specific failure to a person. For field errors, `errors` contains `FieldIssue` entries with `location`, `pointer`, `code`, and `message`. The location is `body`, `path`, or `query`. The pointer `/title` identifies the `title` field, and an empty string identifies the root of the input. Automatic schema validation returns up to 32 entries. [JSON Pointer syntax](https://www.rfc-editor.org/rfc/rfc6901.html#section-3)

## Handler errors

Return `Result<Json<T>, ApiError>` or `Result<Created<T>, ApiError>`. Use `ApiError::bad_request`, `not_found`, or `conflict` for those specific conditions. `ApiError::validation` accepts a list of `FieldIssue` values and returns `422`. `ApiError::internal` logs the cause on the server and returns a generic error message to the client. Add explicit status codes for domain errors to the route documentation. [Catalog `404` example](routes.md#module-state) · [OpenAPI documentation](openapi.md)
