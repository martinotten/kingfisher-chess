# Kingfisher

Reimplementation of the Kingfisher chess app as a Rust workspace with a GPUI desktop application.
The binding layer and dependency rules are in [ARCHITECTURE.md](ARCHITECTURE.md); installers and
releases are described in [PACKAGING.md](PACKAGING.md).

## Commands

Run from this folder (`kingfisher/`):

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```
