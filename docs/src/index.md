# Ruxt 0.1

Ruxt is a framework for HTTP APIs built with Rust and Axum. Handlers receive Rust types, Ruxt validates incoming data, and registering a route adds its schema to OpenAPI. The same router serves HTTP traffic and in-process test requests.

The [notes application tutorial](tutorials/notes.md) takes you from starting the server to writing a record to SQLite. To use Ruxt in your own application, start with [your first HTTP route](tutorials/first-api.md). This guide assumes familiarity with Cargo, Rust structs, and `async` functions.

| Package | Purpose | Reference |
| --- | --- | --- |
| `ruxt` | Axum routing, input validation, RFC 9457 errors, OpenAPI 3.1, Scalar, and `TestClient`. | [ruxt API](api/ruxt/index.html) |
| `ruxt-db` | SQLite connections and SQL migrations through SQLx. | [ruxt-db API](api/ruxt_db/index.html) |
| `ruxt-cli` | The `ruxt` command for creating projects and paired SQL migrations. | [CLI commands](cli.md) |

This guide covers Ruxt 0.1.1. The minimum compiler version is Rust 1.100.0. The repository and newly generated projects select 1.100.1 by default. Applications use the libraries from a checkout of the release branch. [Installation and dependencies](install.md)

Ruxt supports SQLite for persistence. The application defines its data access models, authentication, authorization, admin interface, and background jobs. [Deployment](deploy.md)
