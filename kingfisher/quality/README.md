# Kingfisher quality gates

Every change to `kingfisher/` passes these gates in CI before review. The binding rules are in
[ARCHITECTURE.md](../ARCHITECTURE.md).

| Rule | Check | Run locally |
| --- | --- | --- |
| Formatting | `rustfmt` | `cd kingfisher && cargo fmt --check` |
| Lints and limits | `cargo clippy -- -D warnings`, `clippy.toml` limits | `cd kingfisher && cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Architecture | Layers, module names and imports, file and function limits, no `unwrap`/`expect`/`panic`/indexing, reason on `#[allow]` | `cd kingfisher && cargo run --locked -p kingfisher-checks` |
| Dependencies | Allowed crates per layer | `cd kingfisher && cargo deny check` |
| Tests | Workspace builds and tests on Linux, Windows and macOS | `cd kingfisher && cargo test --workspace --locked` |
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
  package repeats them in its own `clippy.toml` (`../crates/<layer>/clippy.toml`,
  `../checks/clippy.toml`).
- `../../quality/config.json`: thresholds shared with the existing quality gates.

## Common failures

- **Architecture finding:** fix the named file and line. Rename modules to verb and object, add a
  reason to `#[allow]`, split long files or functions, or remove the forbidden dependency/import.
  Do not edit `layers.toml`, `modules.toml` or `clippy.toml` to make a violation disappear.
- **Clippy or limits:** fix the warning; do not raise thresholds in `clippy.toml`. Do not suppress
  without `reason = "..."` and a real explanation.
- **Formatting:** run `cargo fmt` in `kingfisher/`.
- **Dependencies:** use an allowed crate or move the code to the layer that owns the dependency.
- **Diff coverage:** add tests for the listed uncovered lines. Test files and module-only files are
  not counted as changed source. A changed source file missing from the report fails.
- **Mutation:** add or sharpen tests for the listed surviving mutants. A failed test baseline or a
  tool error fails the gate; "no mutants in the diff" is a pass that says so.

The gates only get stricter: thresholds and limits may go up or down in the strict direction, never
loosen. Changing the tooling to get a green run is a reviewed change of the gates, not a fix.
