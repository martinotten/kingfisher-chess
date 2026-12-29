//! Data shared by the module checks.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// One crate the module rules look at.
pub(crate) struct CrateSpec {
    pub(crate) short: &'static str,
    pub(crate) folder: &'static str,
    pub(crate) check_imports: bool,
}

/// Crates named in the architecture table, in a stable order.
pub(crate) const CRATES: [CrateSpec; 10] = [
    CrateSpec {
        short: "domain",
        folder: "crates/domain",
        check_imports: true,
    },
    CrateSpec {
        short: "app",
        folder: "crates/app",
        check_imports: true,
    },
    CrateSpec {
        short: "ui",
        folder: "crates/ui",
        check_imports: true,
    },
    CrateSpec {
        short: "engine",
        folder: "crates/adapters/engine",
        check_imports: true,
    },
    CrateSpec {
        short: "duckdb",
        folder: "crates/adapters/duckdb",
        check_imports: true,
    },
    CrateSpec {
        short: "files",
        folder: "crates/adapters/files",
        check_imports: true,
    },
    CrateSpec {
        short: "network",
        folder: "crates/adapters/network",
        check_imports: true,
    },
    CrateSpec {
        short: "sound",
        folder: "crates/adapters/sound",
        check_imports: true,
    },
    CrateSpec {
        short: "desktop",
        folder: "crates/desktop",
        check_imports: false,
    },
    CrateSpec {
        short: "checks",
        folder: "checks",
        check_imports: false,
    },
];

/// Finds the crate with a short name.
pub(crate) fn find_crate(short: &str) -> Option<&'static CrateSpec> {
    CRATES.iter().find(|spec| spec.short == short)
}

/// Maps a library name such as `kingfisher_domain` to its short crate name.
pub(crate) fn crate_short_from_lib(name: &str) -> Option<&'static str> {
    match name {
        "kingfisher_domain" => Some("domain"),
        "kingfisher_app" => Some("app"),
        "kingfisher_ui" => Some("ui"),
        "kingfisher_engine" => Some("engine"),
        "kingfisher_duckdb" => Some("duckdb"),
        "kingfisher_files" => Some("files"),
        "kingfisher_network" => Some("network"),
        "kingfisher_sound" => Some("sound"),
        "kingfisher_desktop" => Some("desktop"),
        "kingfisher_checks" => Some("checks"),
        _ => None,
    }
}

/// Whether a name is a workspace library crate name.
pub(crate) fn is_workspace_lib(name: &str) -> bool {
    crate_short_from_lib(name).is_some()
}

/// The register in `quality/modules.toml`.
#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) verbs: BTreeSet<String>,
    pub(crate) forbidden: BTreeSet<String>,
    pub(crate) roles: BTreeSet<String>,
    pub(crate) shared: Vec<SharedEntry>,
    pub(crate) composer: Vec<ComposerEntry>,
}

/// A registered shared module.
#[derive(Clone, Debug)]
pub(crate) struct SharedEntry {
    pub(crate) module: String,
    pub(crate) rule: String,
    pub(crate) users: Vec<String>,
    pub(crate) line: Option<usize>,
}

/// A registered composer module.
#[derive(Clone, Debug)]
pub(crate) struct ComposerEntry {
    pub(crate) module: String,
    pub(crate) reason: String,
    pub(crate) line: Option<usize>,
}

/// What kind a top-level module has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModuleKind {
    /// A flow, the default.
    Flow,
    /// A registered shared module.
    Shared,
    /// A registered composer.
    Composer,
}

impl Config {
    /// Looks up whether a top-level module is registered as shared.
    pub(crate) fn is_shared(&self, crate_short: &str, module: &str) -> bool {
        let full = format!("{crate_short}::{module}");
        self.shared.iter().any(|entry| entry.module == full)
    }

    /// Looks up whether a top-level module is registered as a composer.
    pub(crate) fn is_composer(&self, crate_short: &str, module: &str) -> bool {
        let full = format!("{crate_short}::{module}");
        self.composer.iter().any(|entry| entry.module == full)
    }

    /// The kind of a top-level module.
    pub(crate) fn kind(&self, crate_short: &str, module: &str) -> ModuleKind {
        if self.is_composer(crate_short, module) {
            ModuleKind::Composer
        } else if self.is_shared(crate_short, module) {
            ModuleKind::Shared
        } else {
            ModuleKind::Flow
        }
    }
}

/// A parsed source file.
pub(crate) struct SourceFile {
    pub(crate) crate_short: &'static str,
    pub(crate) rel_path: PathBuf,
    pub(crate) base_path: Vec<String>,
    pub(crate) is_tests_file: bool,
    pub(crate) syntax: syn::File,
}

/// A module found from a file or an inline declaration.
#[derive(Clone, Debug)]
pub(crate) struct ModuleInfo {
    pub(crate) crate_short: &'static str,
    pub(crate) path: Vec<String>,
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
}

impl ModuleInfo {
    /// The last path segment, which is the module's own name.
    pub(crate) fn name(&self) -> &str {
        self.path.last().map(String::as_str).unwrap_or_default()
    }
}

/// A reference from code to a module or an item inside one.
#[derive(Clone, Debug)]
pub(crate) struct Reference {
    pub(crate) from_crate: &'static str,
    pub(crate) from_top: Option<String>,
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
    pub(crate) in_test: bool,
    pub(crate) target_crate: &'static str,
    pub(crate) target_module: Option<String>,
    pub(crate) member: Vec<String>,
}

/// A glob import use tree, kept so the glob rule can inspect its path.
#[derive(Clone, Debug)]
pub(crate) struct GlobUse {
    pub(crate) crate_short: &'static str,
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
    pub(crate) in_test: bool,
    pub(crate) segments: Vec<String>,
}

/// Everything read from the workspace before rules are judged.
pub(crate) struct Workspace {
    pub(crate) files: Vec<SourceFile>,
    pub(crate) modules: Vec<ModuleInfo>,
    pub(crate) references: Vec<Reference>,
    pub(crate) globs: Vec<GlobUse>,
}

impl Workspace {
    /// Whether a crate has a top-level module with this name.
    pub(crate) fn has_top_module(&self, crate_short: &str, module: &str) -> bool {
        self.modules.iter().any(|info| {
            info.crate_short == crate_short && info.path.len() == 1 && info.name() == module
        })
    }

    /// The first module entry for a crate and top-level name.
    pub(crate) fn top_module(&self, crate_short: &str, module: &str) -> Option<&ModuleInfo> {
        self.modules.iter().find(|info| {
            info.crate_short == crate_short && info.path.len() == 1 && info.name() == module
        })
    }
}

#[cfg(test)]
mod test_private {
    use std::path::PathBuf;

    use super::*;

    fn module(crate_short: &'static str, segments: &[&str]) -> ModuleInfo {
        ModuleInfo {
            crate_short,
            path: segments.iter().map(|part| (*part).to_owned()).collect(),
            file: PathBuf::from("quality/modules.toml"),
            line: 1,
        }
    }

    fn config() -> Config {
        Config {
            verbs: BTreeSet::from(["find".to_owned()]),
            forbidden: BTreeSet::from(["utils".to_owned()]),
            roles: BTreeSet::from(["port".to_owned()]),
            shared: vec![SharedEntry {
                module: "app::run_jobs".to_owned(),
                rule: "x".to_owned(),
                users: Vec::new(),
                line: None,
            }],
            composer: vec![ComposerEntry {
                module: "ui::show_settings".to_owned(),
                reason: "x".to_owned(),
                line: None,
            }],
        }
    }

    #[test]
    fn crates_and_library_names_are_mapped_both_ways() {
        for (lib, short) in [
            ("kingfisher_domain", "domain"),
            ("kingfisher_app", "app"),
            ("kingfisher_ui", "ui"),
            ("kingfisher_engine", "engine"),
            ("kingfisher_duckdb", "duckdb"),
            ("kingfisher_files", "files"),
            ("kingfisher_network", "network"),
            ("kingfisher_sound", "sound"),
            ("kingfisher_desktop", "desktop"),
            ("kingfisher_checks", "checks"),
        ] {
            assert_eq!(crate_short_from_lib(lib), Some(short));
            assert_eq!(find_crate(short).map(|spec| spec.short), Some(short));
        }
        assert_eq!(crate_short_from_lib("other"), None);
        assert!(find_crate("other").is_none());
        assert!(is_workspace_lib("kingfisher_domain"));
        assert!(!is_workspace_lib("other"));
    }

    #[test]
    fn module_kinds_follow_the_register() {
        let config = config();
        assert!(config.is_shared("app", "run_jobs"));
        assert!(!config.is_shared("app", "find_games"));
        assert!(config.is_composer("ui", "show_settings"));
        assert!(!config.is_composer("ui", "find_games"));
        assert_eq!(config.kind("app", "run_jobs"), ModuleKind::Shared);
        assert_eq!(config.kind("ui", "show_settings"), ModuleKind::Composer);
        assert_eq!(config.kind("app", "find_games"), ModuleKind::Flow);
    }

    #[test]
    fn module_infos_use_the_last_path_segment_as_the_name() {
        assert_eq!(module("app", &["find_games"]).name(), "find_games");
        assert_eq!(module("app", &["find_games", "port"]).name(), "port");
    }

    #[test]
    fn workspace_module_lookup_checks_crate_depth_and_name() {
        let workspace = Workspace {
            files: Vec::new(),
            modules: vec![
                module("app", &["find_games"]),
                module("app", &["find_games", "save_game"]),
                module("domain", &["save_game"]),
            ],
            references: Vec::new(),
            globs: Vec::new(),
        };
        assert!(workspace.has_top_module("app", "find_games"));
        assert!(!workspace.has_top_module("app", "save_game"));
        assert!(!workspace.has_top_module("domain", "find_games"));
        assert!(workspace.has_top_module("domain", "save_game"));
        assert_eq!(
            workspace
                .top_module("app", "find_games")
                .map(ModuleInfo::name),
            Some("find_games")
        );
        assert!(workspace.top_module("app", "save_game").is_none());
        assert!(workspace.top_module("domain", "find_games").is_none());
    }
}
