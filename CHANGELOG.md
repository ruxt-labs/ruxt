# Ruxt changelog

## 0.1.0

- Typed Axum routes with OpenAPI 3.1, validation for `Json`, `Path`, and `Query`, `application/problem+json` responses, and an interactive API reference.
- SQLite with foreign keys and transactional migrations. Rollback validates migration history before running down scripts in reverse version order.
- SQLx 0.9.1 and bundled SQLite 3.54.1 with the fix for RUSTSEC-2026-0459.
- A CLI that scaffolds a notes CRUD API and creates paired SQL migrations. The starter can export OpenAPI in CI without starting a server.
- An in-process test client. The workspace and generated applications are tested on Rust 1.100.0 and 1.100.1.
- The [Ruxt book](https://ruxt-labs.github.io/ruxt/) and the [contributor guide](CONTRIBUTING.md).
