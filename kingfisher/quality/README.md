# Kingfisher quality gates

Every change to `kingfisher/` passes these gates in CI before review. The binding rules are in
[ARCHITECTURE.md](../ARCHITECTURE.md).

| Rule | Check | Run locally |
| --- | --- | --- |
| Formatting | `rustfmt` | `cd kingfisher && cargo fmt --check` |
| Lints and limits | Function limits, no `unwrap`/`expect`/`panic`/indexing, calls a layer may not make | `cd kingfisher && cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Architecture | Dependencies between layers, module names and imports, shared modules, file length, typed errors, reason on `#[allow]` | `cd kingfisher && cargo run --locked -p kingfisher-checks` |
| Dependencies | Licences, advisories, sources | `cd kingfisher && cargo deny check` |
| Tests | Workspace builds and tests on Linux, Windows and macOS | `cd kingfisher && cargo test --workspace --locked` |
| Start | The built app shows a visible window and ends when it is closed (Linux) | `xvfb-run -a scripts/quality/kingfisher-window.sh kingfisher/target/debug/kingfisher` |
| Coverage | Workspace coverage report, repo-relative paths | `node scripts/quality/kingfisher.mjs coverage` |
| Diff coverage | Changed source lines and branches ≥ `thresholds.diffCoverage` in `quality/config.json` | `node scripts/quality/kingfisher.mjs diff-coverage <base-sha>` |
| Mutation | Changed code mutation score ≥ `thresholds.mutation.rust` | `node scripts/quality/kingfisher.mjs mutation <base-sha>` |
| Gate tooling | Tests for the script above | `node --test scripts/quality/kingfisher.test.mjs` |

Scripts run from the repository root. `diff-coverage` reads `coverage/kingfisher.lcov` written by
`coverage`. Coverage needs `cargo-llvm-cov` and `llvm-tools-preview`; mutation needs `cargo-mutants`
and tests a temporary copy, never the checkout.

## Configuration files

- `layers.toml` and `modules.toml` in this folder: allowed layer dependencies and the module rules
  and registers read by `kingfisher-checks`.
- `../deny.toml`: dependency policy for `cargo deny check`.
- `../clippy.toml`: shared clippy limits. Clippy does not merge configuration files, so each
  layer repeats them in its own `clippy.toml`.
- `../../quality/config.json`: thresholds shared with the existing quality gates.

## Common failures

- **Architecture finding:** fix the named file and line. Rename modules to verb and object, add a
  reason to `#[allow]`, split long files or functions, or remove the forbidden dependency/import.
  Do not edit `layers.toml`, `modules.toml` or `clippy.toml` to make a violation disappear.
- **Clippy or limits:** fix the warning; do not raise thresholds in `clippy.toml`. Do not suppress
  without `reason = "..."` and a real explanation.
- **Formatting:** run `cargo fmt` in `kingfisher/`.
- **Dependencies:** replace or update the crate. Ignore an advisory only by ID and with a reason.
- **Diff coverage:** add tests for the listed uncovered lines. Test files and module-only files are
  not counted as changed source. A changed source file missing from the report fails.
- **Mutation:** add or sharpen tests for the listed surviving mutants. A failed test baseline or a
  tool error fails the gate; "no mutants in the diff" is a pass that says so.

The gates only get stricter. No script enforces that, so a reviewer has to agree to every change of
the files above.
