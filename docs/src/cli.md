# CLI and project layout

The `ruxt` command generates source files. The generated application's binary runs the `serve`, `migrate`, `rollback`, and `openapi` commands.

## Generator

| Command | What it does |
| --- | --- |
| `ruxt new <path>` | Creates an application in a new directory. The directory name becomes the Cargo package name unless you pass `--name`. |
| `ruxt new <path> --framework-path <root>` | Records dependency paths to `crates/ruxt` and `crates/ruxt-db` in the specified checkout. |
| `ruxt make migration <name> --project <path>` | Adds two SQL files under `migrations/`, next to the project's `Cargo.toml`. `--project` defaults to the current directory. |

A SQL migration name starts with an ASCII letter and can contain ASCII letters, digits, hyphens, and underscores. Both files receive the same version number, which is based on the current time and versions of existing SQL migration files. Subdirectories are ignored.

From the Ruxt repository root, you can also run the generator with `cargo run --locked -p ruxt-cli -- <arguments>`. To list options, run `ruxt new --help` or `ruxt make migration --help`.

## Generated files

| Application path | Purpose |
| --- | --- |
| `Cargo.toml` | A standalone workspace and local Ruxt dependencies. The paths point to the checkout used to generate the project. |
| `rust-toolchain.toml` | Selects Rust 1.100.1 for development and builds. |
| `src/main.rs` | Application CLI, HTTP startup, shutdown signals, and logging. |
| `src/lib.rs` | Builds the `App` and router and embeds `MIGRATOR`. |
| `src/notes.rs` | Request and response models, CRUD routes, and SQL queries. |
| `migrations/` and `build.rs` | SQL files and a rebuild rule for migration changes. |
| `tests/api.rs` | Route tests that use in-memory SQLite. |

If you move the checkout, update both `path` dependencies in the application manifest. Generate and retain the application's own `Cargo.lock` for reproducible builds.

## Application commands

Run these commands from the generated application directory.

| Cargo command | Result |
| --- | --- |
| `cargo run --locked -- serve` | Applies pending migrations and starts the HTTP server. `serve` is the default command. |
| `cargo run --locked -- migrate` | Applies pending migrations and exits. |
| `cargo run --locked -- rollback <version>` | Rolls back applied migrations above the specified version. The version must be nonnegative and a file database must already exist. `0` rolls back all applied migrations. |
| `cargo run --locked -- openapi` | Writes OpenAPI JSON to stdout. Use `--output <file>` or `-o <file>` to write to a file. |

Set the server address with `--bind` or `BIND_ADDR`. The default is `127.0.0.1:3000`. Only `serve` uses this setting. Set the database URL with `--database-url` or `DATABASE_URL`. The default is `sqlite://ruxt.db`. A CLI option takes precedence over its environment variable. `RUST_LOG` sets the log filter. Logs go to stderr.

[Migrations and rollback](sqlite.md) · [Deployment settings](deploy.md)
