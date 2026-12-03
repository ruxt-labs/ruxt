# Deployment

Build the generated application on the target platform. Keep `Cargo.lock` with the application source. The build embeds the SQL migrations in the binary.

```text
cargo build --release --locked
```

For a package named `notes-api`, the binary is `target/release/notes-api` or `target/release/notes-api.exe` on Windows. Set the package name when you create the project.

## Storage and startup

Create a directory on persistent storage that the service account can write to. On Linux, after creating `/var/lib/ruxt` you can start the server as follows.

```sh
./target/release/notes-api \
  --database-url sqlite:///var/lib/ruxt/notes.db \
  --bind 127.0.0.1:3000 serve
```

A relative database URL resolves from the process's working directory. In WAL mode, SQLite uses adjacent `-wal` and `-shm` files. Use a consistent SQLite snapshot to back up a running service. A file-backed WAL database requires its processes to run on the same host and a filesystem that supports the required locking. [SQLite WAL](https://www.sqlite.org/wal.html) · [SQLite Online Backup API](https://www.sqlite.org/backup.html)

`serve` binds to the address first, then opens SQLite and applies pending migrations. The server handles requests once migrations succeed. If the port is occupied, startup exits before opening the database. To apply migrations as a separate deployment step, run `migrate` with the same binary and database URL. Plan for both the rollback SQL and the binary you will start afterward. [Apply and roll back migrations](sqlite.md#apply-and-roll-back)

## HTTP and operations

- The default listening address is `127.0.0.1:3000`. For HTTPS, terminate TLS at a reverse proxy. If you publish Scalar, the browser needs access to `/openapi.json` from the same origin.
- `GET /healthz` returns `{"status":"ok"}` and checks that the HTTP process responds. Add separate application readiness checks for external dependencies.
- Logs go to stderr. Set `RUST_LOG` to filter them, for example `RUST_LOG=warn`. In code, `App::with_tracing(false)` disables Ruxt's HTTP tracing.
- The generated server shuts down on Ctrl+C. On Unix, it also handles SIGTERM.

Ruxt 0.1 supports SQLite for storage. Add application-level support for user accounts, role-based access, an admin interface, and background jobs as needed. Define access policies for the API, `/docs`, and `/openapi.json` as part of deployment.
