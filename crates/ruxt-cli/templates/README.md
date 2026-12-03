# {{project_name}}

A Ruxt application with SQLite and a notes API. The minimum compiler version is Rust 1.100.0. `rustup` selects 1.100.1 from `rust-toolchain.toml`. Run `cargo +1.100.0 test` to check compatibility with the minimum version.

```powershell
cargo run -- serve
```

The server applies migrations before serving requests at `127.0.0.1:3000`. Set the address, database file, and log level with `BIND_ADDR`, `DATABASE_URL`, and `RUST_LOG`. The interactive API reference is at `/docs`, the OpenAPI document is at `/openapi.json`, and the liveness check is at `/healthz`.

| Method | Path | Action |
| --- | --- | --- |
| GET | `/notes` | List notes with `limit` and `after_id` |
| POST | `/notes` | Create a note |
| GET | `/notes/{id}` | Read a note |
| PUT | `/notes/{id}` | Replace a note |
| DELETE | `/notes/{id}` | Delete a note |

```powershell
Invoke-RestMethod http://127.0.0.1:3000/notes -Method Post -ContentType 'application/json' -Body '{"title":"First note","body":"Hello"}'
cargo test
```

The tests run the router against a separate in-memory database. Find the routes and API models in `src/notes.rs`.

`cargo run --quiet -- openapi` writes the contract to stdout without starting the server or creating a database. Add `--output openapi.json` to write the contract to a file. Use the export in CI or pass it to a client generator.

## Migrations

```powershell
ruxt make migration add_note_tags
cargo run -- migrate
cargo run -- rollback 1
```

Fill in both SQL files before applying the migration. Rollback keeps the specified version and undoes newer ones. `rollback 0` reverts every migration, including the one that creates the notes table. A file database must already exist for rollback. The next `serve` applies all pending migrations again. Keep the path to your local Ruxt checkout in `Cargo.toml` up to date if you move the framework source.

Keep applied migrations unchanged. SQLx checks their checksums, and `.gitattributes` keeps SQL line endings consistent across platforms.

## Template license

The original template is available under either the [MIT license](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option.
