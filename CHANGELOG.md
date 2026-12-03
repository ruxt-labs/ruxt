# Ruxt changelog

## 0.1.2

- JSON validation resolves generated schema references for names containing JSON Pointer delimiters. OpenAPI finalizes inline callback, webhook, and component path operations alongside ordinary routes.
- SQLite pools resolve ordinary relative filenames before opening connections. Native SQLite URI settings for memory and read-only databases control how the pool opens them.
- The generated `rollback` command requires an existing SQLite file and validates the version before opening a database. Deliberate in-memory URLs are supported.

## 0.1.1

- OpenAPI infers path parameters from the route captures and preserves explicit path-item annotations. Typed query collections accept repeated form keys such as `?ids=1&ids=2` and retain input validation.
- SQLite rejects a pending version older than the latest applied migration before changing the database. A batch applies in version order under one write transaction.
- On Tokio, concurrent startup retries transient SQLite lock contention when opening a writable database and enabling WAL.
- `ruxt make migration` ignores directories that look like SQL files when choosing the next version. The generated `openapi` and `migrate` commands work independently of the HTTP bind address.
- The compatibility workflow verifies that a release tag matches all three workspace package versions when run for that tag.

## 0.1.0

- Typed Axum routes with OpenAPI 3.1, validation for `Json`, `Path`, and `Query`, `application/problem+json` responses, and an interactive API reference.
- SQLite with foreign keys and transactional migrations. Rollback validates migration history before running down scripts in reverse version order.
- SQLx 0.9.1 and bundled SQLite 3.54.1 with the fix for RUSTSEC-2026-0459.
- A CLI that scaffolds a notes CRUD API and creates paired SQL migrations. The starter can export OpenAPI in CI without starting a server.
- An in-process test client. The workspace and generated applications are tested on Rust 1.100.0 and 1.100.1.
- The [Ruxt book](https://ruxt-labs.github.io/ruxt/) and the [contributor guide](CONTRIBUTING.md).
