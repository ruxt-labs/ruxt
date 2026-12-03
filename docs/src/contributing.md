# Contributing

Ruxt is tested with edition 2024 on Rust 1.100.0 and 1.100.1. Use 1.100.0 to check the minimum supported version and 1.100.1 for day-to-day development. Rustup reads the selected version from `rust-toolchain.toml` in the repository root.

## Where to make changes

| Directory | Responsibility |
| --- | --- |
| `crates/ruxt` | HTTP, input extraction and validation, Problem Details responses, OpenAPI, and the test client. |
| `crates/ruxt-db` | SQLite configuration, SQLx migration application, and transactional rollback. |
| `crates/ruxt-cli` | The `ruxt new` and `ruxt make migration` commands and the application template. |
| `docs` | The guide, reference, examples, and mdBook configuration. |

Reproduce the problem through a public entry point. For an HTTP error change, check the status code, `Content-Type` header, response body, and documented OpenAPI operation. For migrations, open one database through two pools and compare the schema and migration history after a failure. For generator changes, run the CLI in a separate directory and build the resulting application.

## Local checks

Run these commands from the repository root. You need the `clippy` and `rustfmt` components. Build the guide with mdBook 0.5.4.

```console
cargo +1.100.0 test --workspace --locked --all-targets --all-features
cargo +1.100.1 test --workspace --locked --all-targets --all-features
cargo +1.100.1 test --workspace --locked --doc
cargo +1.100.1 clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo +1.100.1 fmt --all -- --check
cargo +1.100.1 test --locked --all-targets --manifest-path docs/examples/Cargo.toml
mdbook build docs
```

The generated HTML is in `target/ruxt-book`. Open `index.html` and review the changed pages. When examples change, also test the `docs/examples` package with `+1.100.0`.

For generator changes, check a freshly generated application. Run the first command from the Ruxt repository root, then switch to the application directory. Retain the `Cargo.lock` from the first dependency resolution.

```console
cargo run --locked -p ruxt-cli -- new .work/review-app
cd .work/review-app
cargo +1.100.0 generate-lockfile
cargo +1.100.0 test --locked
cargo +1.100.1 test --locked
cargo run --quiet --locked -- openapi --output openapi.json
```

## Writing a guide or a fix

Show readers the result they will get before explaining it. In a tutorial, state the prerequisites, walk through the action, show the expected output, and explain it. In a reference, define the inputs, observable behavior, and errors. Use terms consistently across chapters. Keep examples short so readers can see which rule each example demonstrates. [RFC 2026, §1.2](https://www.rfc-editor.org/rfc/rfc2026.html#section-1.2) · [RFC 7322, §2](https://www.rfc-editor.org/rfc/rfc7322.html#section-2)

Explain the change as people will use it. Document the exact contract and edge cases separately. If public behavior changes, show the old call, the new call, and how to migrate. Add a reproducible test when a new guarantee depends on the code. Submit ordinary fixes and editorial changes directly in a pull request. For a substantial change, first discuss the motivation, alternatives, and compatibility in an issue. [Rust RFC process](https://github.com/rust-lang/rfcs/tree/3413cff9191dbc3d0f3853d2dca633a48aa26fc9)

In the pull request, state the observed behavior, expected result, and commands that passed. For a performance improvement, use the same workload before and after the change and report the Rust version, build profile, and measurement conditions. Identify the scenario the result applies to.

Follow the [Ruxt license terms](license.md) when submitting contributions.
