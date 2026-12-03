# Ruxt 0.1.2 release plan

Ruxt 0.1.2 builds on the 0.1.1 maintenance release with the same public Rust entry points, SQLite migration history format, and Rust 1.100.0 and 1.100.1 toolchains. Use runtime requests and a fresh generated project to verify the contracts callers see. [Cargo compatibility guidance](https://doc.rust-lang.org/cargo/reference/semver.html)

| Area | Work | Verification |
| --- | --- | --- |
| JSON validation | Resolve generated references to request models whose schema names contain JSON Pointer delimiters. | Send a valid and invalid request using the same nested model. Check the HTTP response and the resolved OpenAPI schema. [JSON Pointer syntax](https://www.rfc-editor.org/rfc/rfc6901.html#section-3) |
| OpenAPI documents | Finalize inline callback operations and other inline operation containers through the same schema pipeline as routes. | Check request and response schemas, local references, and the published OpenAPI document for temporary schema metadata. [OpenAPI callback objects](https://spec.openapis.org/oas/v3.1.0.html#callback-object) |
| SQLite connection pools | Resolve ordinary relative database filenames before a pool opens its first connection. Honor native SQLite memory and read-only URI modes when configuring a pool. | Change the working directory in an isolated process and check that two pool connections address the same file. Check native URI memory and read-only behavior against real databases. [SQLite URI filenames](https://www.sqlite.org/uri.html) |
| Generated rollback command | Open existing file databases for rollback and reject negative versions at argument parsing. Preserve the ordinary creation path for `serve` and `migrate` and deliberate in-memory databases. | Roll back a missing file with the default URL and with `mode=rwc`, then migrate and roll back an existing database. Check the exit status and the filesystem after each command. |
| Validator cache | Measure the shared validator lookup under single and concurrent requests. Keep one compiled result per schema and reuse it across requests. | Compare the 0.1.1 baseline and candidate using the same client, request data, compiler, dependency versions, and worker counts. |
| Source integration | Update version metadata and the contributor-facing installation commands for the published branch. | Verify a clean source snapshot on both compilers, install the CLI from source, and build and test a fresh generated application. Compare the OpenAPI file, stdout, and live HTTP exports. |

## Validator cache study

Benchmarks used Windows, Rust 1.100.1, and the release profile. The in-process client sent 35,000 requests per worker after warm-up, with nine paired measurements alternating the execution order. Each version used the same dependency versions. The workload covered a constrained JSON model and a mix of JSON and typed query requests with one, four, and eight workers.

A read-write lock and two bounded per-thread caches produced mixed results across worker counts and request types. The read-write lock increased the median from 73.0 ms to 80.2 ms with four workers and reduced it from 126.8 ms to 119.3 ms with eight workers on the JSON workload.

## Branch integration

Push `release/0.1.2` after local verification, then merge it into `main`. Include `[skip ci]` in the release and merge commit messages. Verify the pushed references, merge ancestry, and GitHub workflow run counts for both commits. [GitHub skip instructions](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/skip-workflow-runs)
