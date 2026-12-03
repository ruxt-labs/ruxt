# Installation

Install Rust with rustup and set up a linker for your platform. Building an application with SQLite also uses a C toolchain. On Windows, the `x86_64-pc-windows-msvc` target requires the MSVC build tools. [Install Rust](https://www.rust-lang.org/tools/install) · [Rust 1.100.1 platform support](https://doc.rust-lang.org/1.100.1/rustc/platform-support.html)

Clone the `release/0.1.2` branch and check that Cargo can run the generator. The checkout contains the CLI, its starter template, and the libraries that generated applications use through Cargo path dependencies. [Ruxt 0.1.2 source branch](https://github.com/ruxt-labs/ruxt/tree/release/0.1.2)

```text
git clone --branch release/0.1.2 https://github.com/ruxt-labs/ruxt.git
cd ruxt
rustc --version
cargo run --locked -p ruxt-cli -- --version
```

`rust-toolchain.toml` selects Rust 1.100.1. Use `cargo +1.100.0` to check the minimum supported version explicitly. Cargo downloads dependencies on the first build. [Rust 1.100.1 release](https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/)

For builds that must use identical source, record the checkout commit with `git rev-parse HEAD` and retain the generated application's `Cargo.lock`.

## Install the `ruxt` command

Install the CLI from your checkout to run the generator from other directories.

```text
cargo install --locked --path crates/ruxt-cli
ruxt --help
```

The command records the path to the checkout it was built from. If you move that checkout or want to use a different one, pass its root directory with `--framework-path`. [CLI reference](cli.md)

## Add the library

Use this `Cargo.toml` when your application directory is next to the `ruxt` checkout.

```toml
[package]
name = "my-api"
version = "0.1.0"
edition = "2024"
rust-version = "1.100.0"

[dependencies]
ruxt = { path = "../ruxt/crates/ruxt" }
schemars = "0.9"
serde = { version = "1", features = ["derive"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
```

`ruxt` re-exports `ruxt::axum` and `ruxt::JsonSchema`. The code produced by the `JsonSchema` derive uses the `schemars` dependency. These dependencies are enough for the [HTTP example](tutorials/first-api.md). For SQLite, add `ruxt-db = { path = "../ruxt/crates/ruxt-db" }` and the [SQLx dependency](sqlite.md#connect-to-sqlite). Cargo resolves `path` relative to the application manifest. [Cargo path dependencies](https://doc.rust-lang.org/1.100.1/cargo/reference/specifying-dependencies.html#specifying-path-dependencies)
