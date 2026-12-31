//! Turns the Rust files of the workspace into a module tree.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use syn::spanned::Spanned;

use crate::report_finding::CheckError;

use super::find_references::{GlobUse, Reference};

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

/// Reads and parses every `.rs` file below each crate's `src` folder.
pub(crate) fn read_modules(root: &Path) -> Result<Workspace, CheckError> {
    let mut files = Vec::new();
    for spec in &CRATES {
        let src = root.join(spec.folder).join("src");
        let _ = fs::read_dir(&src).map_err(|source| CheckError::Read {
            path: src.clone(),
            source,
        })?;
        let mut paths = Vec::new();
        collect_rs_files(&src, Path::new(""), &mut paths)?;
        paths.sort();
        for rel_src in paths {
            files.push(read_source_file(root, spec, &rel_src)?);
        }
    }
    let modules = collect_modules(&files);
    Ok(Workspace {
        files,
        modules,
        references: Vec::new(),
        globs: Vec::new(),
    })
}

/// Returns the items declared directly in a module.
pub(crate) fn module_items<'a>(
    workspace: &'a Workspace,
    crate_short: &str,
    path: &[String],
) -> Option<&'a [syn::Item]> {
    for file in &workspace.files {
        if file.crate_short != crate_short {
            continue;
        }
        if file.base_path == path {
            return Some(&file.syntax.items);
        }
        if let Some(items) = find_inline_items(&file.syntax.items, &file.base_path, path) {
            return Some(items);
        }
    }
    None
}

fn find_inline_items<'a>(
    items: &'a [syn::Item],
    base: &[String],
    target: &[String],
) -> Option<&'a [syn::Item]> {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let Some((_, content)) = &module.content else {
            continue;
        };
        let mut path = base.to_vec();
        path.push(module.ident.to_string());
        if path == target {
            return Some(content);
        }
        if let Some(found) = find_inline_items(content, &path, target) {
            return Some(found);
        }
    }
    None
}

fn read_source_file(
    root: &Path,
    spec: &CrateSpec,
    rel_src: &Path,
) -> Result<SourceFile, CheckError> {
    let abs = root.join(spec.folder).join("src").join(rel_src);
    let rel_path = Path::new(spec.folder).join("src").join(rel_src);
    let text = fs::read_to_string(&abs).map_err(|source| CheckError::Read {
        path: abs.clone(),
        source,
    })?;
    let syntax = syn::parse_file(&text).map_err(|error| CheckError::Parse {
        path: abs,
        message: error.to_string(),
    })?;
    Ok(SourceFile {
        crate_short: spec.short,
        rel_path,
        base_path: module_path_from_rel(rel_src),
        is_tests_file: is_tests_path(rel_src),
        syntax,
    })
}

fn collect_rs_files(dir: &Path, rel_dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CheckError> {
    let entries = fs::read_dir(dir).map_err(|source| CheckError::Read {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| CheckError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        names.push(entry.file_name());
    }
    names.sort();
    for name in names {
        let path = dir.join(&name);
        let rel = rel_dir.join(&name);
        if path.is_dir() {
            collect_rs_files(&path, &rel, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(rel);
        }
    }
    Ok(())
}

fn module_path_from_rel(rel: &Path) -> Vec<String> {
    let file_name = rel
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut parts: Vec<String> = rel
        .parent()
        .map(|parent| {
            parent
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let stem = file_name.strip_suffix(".rs").unwrap_or(&file_name);
    if parts.is_empty() && (stem == "lib" || stem == "main") {
        return Vec::new();
    }
    if stem != "mod" {
        parts.push(stem.to_owned());
    }
    parts
}

fn is_tests_path(rel: &Path) -> bool {
    rel.components().any(|part| part.as_os_str() == "tests")
        || rel.file_name().and_then(|name| name.to_str()) == Some("tests.rs")
}

struct ModuleTree {
    declarations: BTreeMap<(&'static str, Vec<String>), (PathBuf, usize)>,
    inline: Vec<ModuleInfo>,
}

fn collect_modules(files: &[SourceFile]) -> Vec<ModuleInfo> {
    let mut tree = ModuleTree {
        declarations: BTreeMap::new(),
        inline: Vec::new(),
    };
    for file in files {
        collect_item_mods(&file.syntax.items, &file.base_path, file, &mut tree);
    }
    let mut modules = Vec::new();
    for file in files {
        if file.base_path.is_empty() {
            continue;
        }
        let key = (file.crate_short, file.base_path.clone());
        let (decl_file, line) = tree
            .declarations
            .get(&key)
            .cloned()
            .unwrap_or_else(|| (file.rel_path.clone(), 1));
        modules.push(ModuleInfo {
            crate_short: file.crate_short,
            path: file.base_path.clone(),
            file: decl_file,
            line,
        });
    }
    modules.extend(tree.inline);
    modules.sort_by(|left, right| {
        (left.crate_short, &left.path, &left.file, left.line).cmp(&(
            right.crate_short,
            &right.path,
            &right.file,
            right.line,
        ))
    });
    modules
}

fn collect_item_mods(
    items: &[syn::Item],
    parent: &[String],
    file: &SourceFile,
    tree: &mut ModuleTree,
) {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let mut path = parent.to_vec();
        path.push(module.ident.to_string());
        let line = module.span().start().line;
        if let Some((_, content)) = &module.content {
            tree.inline.push(ModuleInfo {
                crate_short: file.crate_short,
                path: path.clone(),
                file: file.rel_path.clone(),
                line,
            });
            collect_item_mods(content, &path, file, tree);
        } else {
            tree.declarations
                .insert((file.crate_short, path), (file.rel_path.clone(), line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn module_paths_follow_files_and_mod_rs() {
        assert_eq!(
            module_path_from_rel(Path::new("lib.rs")),
            Vec::<String>::new()
        );
        assert_eq!(
            module_path_from_rel(Path::new("main.rs")),
            Vec::<String>::new()
        );
        assert_eq!(
            module_path_from_rel(Path::new("find_games.rs")),
            segs(&["find_games"])
        );
        assert_eq!(
            module_path_from_rel(Path::new("find_games/mod.rs")),
            segs(&["find_games"])
        );
        assert_eq!(
            module_path_from_rel(Path::new("find_games/inner.rs")),
            segs(&["find_games", "inner"])
        );
        assert_eq!(
            module_path_from_rel(Path::new("find_games/lib.rs")),
            segs(&["find_games", "lib"])
        );
    }

    #[test]
    fn tests_paths_are_files_and_folders_named_tests() {
        assert!(is_tests_path(Path::new("tests.rs")));
        assert!(is_tests_path(Path::new("find_games/tests.rs")));
        assert!(is_tests_path(Path::new("tests/find_games.rs")));
        assert!(!is_tests_path(Path::new("find_games.rs")));
        assert!(!is_tests_path(Path::new("find_tests.rs")));
    }

    #[test]
    fn find_inline_items_descends_into_nested_inline_modules() {
        let file = syn::parse_file("mod find_outer { mod find_inner { pub fn used() {} } }")
            .expect("parse file");
        let outer =
            find_inline_items(&file.items, &[], &segs(&["find_outer"])).expect("outer items");
        assert!(matches!(outer.first(), Some(syn::Item::Mod(_))));
        let inner = find_inline_items(&file.items, &[], &segs(&["find_outer", "find_inner"]))
            .expect("inner items");
        assert_eq!(inner.len(), 1);
        assert!(matches!(inner.first(), Some(syn::Item::Fn(item)) if item.sig.ident == "used"));
        assert!(find_inline_items(&file.items, &[], &segs(&["find_missing"])).is_none());
    }
}
