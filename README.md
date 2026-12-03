# Ruxt

Ruxt is a framework for typed HTTP APIs built on Rust and Axum. Define routes, input validation, and OpenAPI contracts alongside your Rust types. Ruxt includes an application generator, SQLite migrations, and an in-process test client.

## Documentation

The [Ruxt book](https://ruxt-labs.github.io/ruxt/) includes tutorials, an API reference, and tested examples. [Book source](docs/src/SUMMARY.md)

## Quick start

Build Ruxt 0.1.2 from source with Rust 1.100.0 or 1.100.1 and the build tools for your platform. [Ruxt 0.1.2 source branch](https://github.com/ruxt-labs/ruxt/tree/release/0.1.2)

```console
git clone --branch release/0.1.2 https://github.com/ruxt-labs/ruxt.git
cd ruxt
cargo run --locked -p ruxt-cli -- new .work/notes-api
cd .work/notes-api
cargo generate-lockfile
cargo run --locked -- serve
```

Open the application's [interactive API reference](http://127.0.0.1:3000/docs).

## Contributing and licensing

[Contributor guide](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

Ruxt is available under either the [MIT license](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option. [Licensing for code, templates, and documentation](docs/src/license.md)
