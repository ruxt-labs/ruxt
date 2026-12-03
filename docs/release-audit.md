# Ruxt 0.1.0 release audit

The audit covers the public HTTP contract, OpenAPI, application generation, SQLite, the tutorials, and the build. Both supported versions of Rust are checked independently. The [contributor guide](src/contributing.md) lists the commands for reproducing the checks.

## Reproduced defects

| Observed behavior before the fix | Protection in 0.1.0 |
| --- | --- |
| A route with multiple segments and a `Path<Vec<u32>>` extractor described the first segment as an array and the remaining segments as strings. The typed wildcard parameter's name differed from the path template. | The test sends requests to a real route and verifies each parameter type against OpenAPI. The parameter name matches the placeholder in the document. |
| Building two independent applications on the same thread could give the first application schemas from the second and leave unresolved `$ref` values in the second. | Ruxt retains the input schema definitions with each operation and assigns them to components when it finalizes that `App`. The regression test uses two prebuilt route modules. |
| A field with a constraint could disappear from the serialized representation of a `Path` or `Query` value. | Ruxt returns `400` when a caller supplies such a parameter and its constraint cannot be checked. The test covers plain and percent-encoded keys and an omitted parameter that has a default. |
| A tuple inside a named schema could use the Draft 7 form of `items` in OpenAPI 3.1. | OpenAPI now represents positional schemas with `prefixItems`. The regression test checks request and response schemas and a live `422` response for values in the wrong order. |
| SQLite rollback could succeed after the SQL changed for a migration that was supposed to remain applied. | Rollback checks the checksums of all available applied migrations and executes its plan under `BEGIN IMMEDIATE`. If the second down script fails, SQLite restores both the schema and the history from the previous step. |
| A single version could have two different scripts for the same direction. | Ruxt validates the migration source before writing to the database. An up-only migration can still be applied. Rolling it back requires a matching down script. |
| Git could change SQL line endings during a Windows checkout. | The repository and projects created by `ruxt new` enforce LF for SQL files. The generator test checks `.gitattributes` and both license texts. |
| The application could open the database and apply migrations before reporting that its port was occupied. | `serve` binds the port first. A test runs the binary with an occupied port and checks that it exits without creating the SQLite file. |
| The build used an older bundled SQLite affected by RUSTSEC-2026-0459. | SQLx 0.9.1 and the `libsqlite3-sys` 0.40 requirement select SQLite 3.54.1. A test queries the version from the linked library. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) |

## Performance

Measurements used Windows/MSVC, Rust 1.100.1, and the `release` profile. The HTTP benchmark uses one thread and the same `TestClient`, reads each response body in full, and runs 11 alternating pairs of 50,000 requests per case after warm-up. The SQLite benchmark starts with an in-memory database and 256 applied SQL migrations. For a full rollback, it prepares the database before starting the timer. These are measurements of individual operations within the process.

| Scenario | Median before | Median after |
| --- | ---: | ---: |
| Valid typed JSON body | 3.54 µs | 3.35 µs |
| `GET /healthz` | 1.02 µs | 0.90 µs |
| Check rollback to the current SQLite version | 398 µs | 224 µs |
| Revert 256 SQLite migrations | 10.60 ms | 5.48 ms |

The valid JSON path now uses a fast check and collects detailed errors when validation fails. Latency for rejecting JSON that violates the schema was nearly the same in both builds. `/healthz` returns a prebuilt body. Rollback reads history once and runs the down scripts in a single transaction. Both SQLite implementations were built with SQLx 0.9.1 for a direct comparison. The baseline was adapted to that version's function signatures without changing its algorithm.

## Release checks

GitHub Actions checks the source and a fresh `ruxt new` application on Windows and Linux. Workspace packages use the repository's lockfile. The generated application resolves its own lockfile. CI runs the book examples and compares the OpenAPI document exported to a file with the export written to stdout. [GitHub Actions checks](https://github.com/ruxt-labs/ruxt/actions)

`openapi-typescript` 7.13.0 processed the generated contract. Its output preserves the string wildcard parameter and the `[number, boolean]` tuple for the request and response.

After the SQLite update, `cargo-audit` 0.23.0 checked both lockfiles. It checked 240 workspace packages and 217 packages for the book examples. The RustSec database at revision `7a3b44c6877a878e00632e8177af5636e07403ee` reported no advisories for either lockfile. [RustSec Advisory Database](https://github.com/RustSec/advisory-db/tree/7a3b44c6877a878e00632e8177af5636e07403ee)
