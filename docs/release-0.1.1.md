# Ruxt 0.1.1 release plan

Ruxt 0.1.1 is a maintenance release for applications built with 0.1.0. Keep the public Rust API, the existing migration format and history table, and the supported edition 2024 toolchains, Rust 1.100.0 and 1.100.1. Treat changes to HTTP responses or generated OpenAPI as caller-visible. [Rust API evolution](https://rust-lang.github.io/rfcs/1105-api-evolution.html) · [Cargo compatibility guidance](https://doc.rust-lang.org/cargo/reference/semver.html)

## Work plan

| Area | Work | Verification |
| --- | --- | --- |
| Typed HTTP and OpenAPI | Infer required path parameters from route captures and honor explicit path-item annotations. Accept the repeated query keys advertised for array fields. | Exercise the live routes through `TestClient`. Check the generated path parameter names, required flags, annotations, array schema, and validation responses. [OpenAPI parameter rules](https://spec.openapis.org/oas/v3.1.0.html#parameter-object) |
| SQLite migration history | Prevent a late lower-numbered migration from changing an existing database in a different order than a fresh installation. Validate pending versions while holding the existing write transaction. | Compare the rows and migration history of a fresh database and an incrementally upgraded database. Verify rejection preserves both and that the corrected migration can be retried. [SQLite write transactions](https://www.sqlite.org/lang_transaction.html#deferred_immediate_and_exclusive_transactions) |
| SQLite startup | Handle transient write contention when independent processes open a new file and enable WAL. | Repeatedly open a fresh file through independent pools, asserting that every pool retains WAL and foreign-key enforcement. Check that regular file and in-memory connection behavior still passes. [SQLite WAL concurrency](https://sqlite.org/wal.html#concurrency) |
| Migration generator | Count regular SQL files when choosing a version. In 0.1.0, a directory named `9223372036854775807_archive.sql` exhausts the version counter even though SQLx ignores that directory. | Generate a complete up/down pair alongside such a directory and an existing high-version SQL file. |
| Generated application | Parse the bind address when starting the HTTP server. The 0.1.0 exporter exits before producing JSON when `BIND_ADDR` is invalid, even though it opens no listener. | Invoke the generated binary for export, migration, and serve. Confirm export writes valid OpenAPI, migration runs, and serve reports the invalid address before creating a database. |
| Release process | Align the workspace version, locked dependency graphs, changelog, and installation guide with the GitHub source release. Build from a clean source snapshot to catch dependencies on local files. | Run formatting, Clippy, workspace tests, documentation examples, rustdoc, and a fresh generated project with both supported compilers. Build the book and check its local links. |

## Release checks

- Confirm the library crates and generator identify themselves as `0.1.1`. Generated projects keep their own application version.
- Test an application and migration history created with 0.1.0 against the updated libraries.
- Compare the generated application's OpenAPI export on stdout, in a file, and through `/openapi.json`.
- Verify a clean source archive contains the licenses, examples, and generator templates.

## Reproduction results

- A database created by the 0.1.0 starter retained its note and original migration checksum through a 0.1.1 update, rollback to version `1`, and reapplication of the new migration.
- On Windows with Rust 1.100.1 and SQLite 3.54.1, 24 fresh database files were each opened by six synchronized connections. The 0.1.0 implementation returned `SQLITE_BUSY` on 41 of 144 cold opens. The 0.1.1 candidate completed all 144 cold opens. Both completed all 144 warm opens.

## GitHub source distribution

1. Run the compatibility workflow for the release commit. Verify results for Rust 1.100.0 and 1.100.1 on Windows and Ubuntu.
2. Tag the verified commit `v0.1.1`. Run the same compatibility workflow on that tag to verify the workspace package versions.
3. Use the 0.1.1 changelog for the GitHub release notes. Check that the generated tag archives contain the same files as the verified source snapshot.
4. Check the GitHub Pages deployment and the installation and API reference links after publishing the book. [Manual workflow runs](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow)
