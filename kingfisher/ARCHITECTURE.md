# Kingfisher architecture contract

This folder holds the reimplementation of Kingfisher. The old app (`apps/ec-gpui`, `crates/ec-*`) is
frozen: it is a reference for behaviour and test data, never a dependency. Nothing in here may
import it.

The rules below are binding. Automated checks enforce those marked **[check]**.

## Layers

| Folder | Package | Does | May depend on |
| --- | --- | --- | --- |
| `crates/domain` | `kingfisher-domain` | Chess rules and everything decidable without an environment | – |
| `crates/app` | `kingfisher-app` | Use cases, tab and job state, the ports they need | domain |
| `crates/adapters/engine` | `kingfisher-engine` | UCI engine processes | app, domain |
| `crates/adapters/duckdb` | `kingfisher-duckdb` | Game databases | app, domain |
| `crates/adapters/files` | `kingfisher-files` | PGN files and stored choices | app, domain |
| `crates/adapters/network` | `kingfisher-network` | HTTP, sign-in, downloads | app, domain |
| `crates/adapters/sound` | `kingfisher-sound` | Audio output | app, domain |
| `crates/ui` | `kingfisher-ui` | GPUI views, keyboard, focus, translation | app, domain |
| `crates/desktop` | `kingfisher-desktop` | `main`: reads configuration, creates adapters, wires everything | all of the above |
| `checks` | `kingfisher-checks` | The architecture checks; a tool, not part of the app | none of the above |

- An adapter never depends on another adapter, and `ui` never on an adapter. **[check]**
- `gpui` appears only in `ui` and `desktop`; `gpui_platform` only in `desktop`. **[check]**
- `duckdb`, `rusqlite`, `reqwest`, `keyring` and `rodio` appear only in the adapter that wraps them. **[check]**
- `domain` does no I/O, starts no threads, reads no clock and does not know Tokio. **[check]**
- Types of wrapped libraries never appear in an adapter's public API.
- `desktop` owns the only Tokio runtime. **[check]**

## Modules are flows

A module is named after what it does: verb and object, such as `find_games` or `save_game`. The same
flow has the same name in every layer.

There are three kinds of top-level modules in `domain`, `app`, `ui` and the adapters:

1. **Flow** (the default). Holds everything only it needs: use case, port, types, errors, tests,
   its settings with default and validation. No other flow imports it. **[check]**
2. **Shared module.** Protects one rule that several modules rely on. Registered in
   `quality/modules.toml` with the rule and its exact users. Needs at least two users; code with one
   user stays with that user. **[check]**
3. **Composer.** Brings flows together, such as the settings page or the tab list. May import many
   flows; nothing but another composer or `desktop` imports it. Registered with a reason. **[check]**

Naming, at every depth: **[check]**

- The first word is a verb from the list in `quality/modules.toml`.
- `manage`, `handle`, `process`, `do` and `perform` say nothing and are not on it.
- `utils`, `util`, `misc`, `tools`, `helpers`, `common`, `shared`, `base`, `core`, `models`, `types`
  and `prelude` are forbidden.
- Inside a flow, the role names `port`, `error` and `tests` are allowed.
- A registered shared module in `domain` may be named after a concept whose rules it protects.
  The only one is `game_tree`.
- Types stay nouns.

Imports: **[check]**

- A crate root (`lib.rs`) holds only docs, attributes and `mod` declarations. No re-exports: a path always shows
  which flow it reaches into.
- No glob imports from workspace crates. `use super::*` is fine in tests.
- Across crates a flow reaches only the flow with its own name, shared modules and the domain's
  shared modules. `desktop` is exempt, it wires everything.
- Modules have no cycles.

A shared module whose users touch disjoint, unconnected parts is probably several modules. The
checks report this as a warning for review; it does not fail the build.

## Settings

"Settings" is a page, not a subject. Each value belongs to the flow whose behaviour it changes, with
its type, default and validation, and is stored under its own key. There is no central settings
struct. A flow receives only its own values. `ui::show_settings` is a composer that collects the
sections supplied by the modules that own each setting; it owns none of the values itself.

## Code

- Nothing is public that only tests use: remove it, or move it to the tests that need it.
  **[check]**
- No `unwrap`, `expect`, `panic!`, `todo!`, `dbg!` or unchecked indexing outside tests. **[check]**
- At most 50 lines and 4 arguments per function, cognitive complexity 10, nesting 4. The UI has no
  exception, and only tests may switch a limit off. **[check]**
- At most 400 lines per file, not counting `#[cfg(test)]` modules. **[check]**
- Public functions return typed errors, never `Result<_, String>`. **[check]**
- `#[allow]` and `#[expect]` need a `reason`. **[check]**
- Processes start only in `engine`, runtimes only in `desktop`, files are written only in `files`,
  `duckdb` and `network`. **[check]**
- No global state: no `static` with a lock, no `thread_local!`. No `#[doc(hidden)]` and no re-export
  of foreign crates: what a module offers is documented and its own. **[check]**
- A view lays itself out by its own size, not by the size of the window. **[check]**
- States are enums, not combinations of `bool` and `Option`. IDs and units are their own types.
- An operation checks everything first and then changes state in one step.
- No trait without an I/O boundary or a second implementation.
- Comments explain why. No references to React or Tauri.

## Tests

- Changed code needs at least 98 % line coverage and a mutation score of at least 99 %. **[check]**
- Use cases are tested without GPUI. Adapters pass the same contract tests as the fakes.
- Tests never use the real network, with one exception outside the normal run: fakes repeat what we
  believe a server sends, `desktop/tests/live_servers.rs` asks the real ones. Run it before a release
  and after changing a request or a parser:
  `cargo test --release -p kingfisher-desktop --test live_servers -- --ignored`.
- A pin tests the real caller, not a helper.
- A flow counts as built in when a journey in `desktop/tests/e2e` uses it: the whole program with real
  files, databases, jobs and engine processes, driven by keys and clicks, checked by what is on disk.
