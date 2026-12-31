//! Recognises files that are compiled only as tests.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use syn::{Item, ItemMod};

use super::read_attributes::is_cfg_test;
use super::read_sources::SourceFile;

/// Returns the paths of files that are reached only through `#[cfg(test)] mod`.
pub(super) fn find_test_only_files(files: &[SourceFile]) -> HashSet<PathBuf> {
    let by_path: HashMap<&Path, &SourceFile> = files
        .iter()
        .map(|file| (file.path.as_path(), file))
        .collect();
    let mut test_only = HashSet::new();
    for file in files {
        let module_dir = module_dir_for(&file.path);
        collect_in_items(&file.syntax.items, &module_dir, false, &mut test_only);
    }
    let mut queue: Vec<PathBuf> = files
        .iter()
        .filter(|file| test_only.contains(&file.path))
        .map(|file| file.path.clone())
        .collect();
    let mut processed = HashSet::new();
    while let Some(path) = queue.pop() {
        if !processed.insert(path.clone()) {
            continue;
        }
        if let Some(file) = by_path.get(path.as_path()) {
            let module_dir = module_dir_for(&file.path);
            collect_in_items(&file.syntax.items, &module_dir, true, &mut test_only);
        }
        for candidate in files {
            if test_only.contains(&candidate.path) && !processed.contains(&candidate.path) {
                queue.push(candidate.path.clone());
            }
        }
    }
    test_only
}

fn module_dir_for(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    match path.file_stem().and_then(|stem| stem.to_str()) {
        Some("lib" | "main" | "mod") => parent,
        Some(stem) => parent.join(stem),
        None => parent,
    }
}

fn collect_in_items(
    items: &[Item],
    module_dir: &Path,
    inherited_test: bool,
    out: &mut HashSet<PathBuf>,
) {
    for item in items {
        if let Item::Mod(module) = item {
            collect_in_module(module, module_dir, inherited_test, out);
        }
    }
}

fn collect_in_module(
    module: &ItemMod,
    module_dir: &Path,
    inherited_test: bool,
    out: &mut HashSet<PathBuf>,
) {
    let is_test = inherited_test || module.attrs.iter().any(is_cfg_test);
    let name = module.ident.to_string();
    if let Some((_, items)) = &module.content {
        collect_in_items(items, &module_dir.join(&name), is_test, out);
        return;
    }
    if is_test {
        out.insert(module_dir.join(format!("{name}.rs")));
        out.insert(module_dir.join(name).join("mod.rs"));
    }
}
