# Kingfisher

Reimplementation of the Kingfisher chess app as a Rust workspace with a GPUI desktop application.
The binding layer and dependency rules are in [ARCHITECTURE.md](ARCHITECTURE.md), which module owns
what and the rules of its look in [DESIGN.md](DESIGN.md). [PACKAGING.md](PACKAGING.md) describes
installers and releases, [PARITY.md](PARITY.md) what the old app did and this one leaves out.

## Commands

Run from this folder (`kingfisher/`):

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo run -p kingfisher-checks                 # the rules of ARCHITECTURE.md
../scripts/quality/kingfisher-mutants.sh       # changes no test notices; takes days
cargo run --release -p kingfisher-desktop      # the app; KINGFISHER_DATA_DIR sets another profile
```
