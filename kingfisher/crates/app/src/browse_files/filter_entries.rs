//! Text and kind filtering for the file tree.

use super::{FileEntry, FileKind};

pub(super) fn filter(
    entries: &[FileEntry],
    search: &str,
    kind: Option<FileKind>,
) -> Vec<FileEntry> {
    let query = search.trim().to_lowercase();
    let active = !query.is_empty() || kind.is_some();
    let mut result = if active {
        filter_inner(entries, &query, kind)
    } else {
        entries.to_vec()
    };
    super::sort_entries::sort(&mut result);
    result
}

fn filter_inner(entries: &[FileEntry], query: &str, kind: Option<FileKind>) -> Vec<FileEntry> {
    entries
        .iter()
        .filter_map(|entry| filter_entry(entry, query, kind))
        .collect()
}

fn filter_entry(entry: &FileEntry, query: &str, kind: Option<FileKind>) -> Option<FileEntry> {
    if entry.kind != FileKind::Folder {
        return matches_file(entry, query, kind).then(|| entry.clone());
    }
    let children = filter_inner(&entry.children, query, kind);
    if kind == Some(FileKind::Folder) {
        let name_matches = query.is_empty() || entry.name.to_lowercase().contains(query);
        return (name_matches || !children.is_empty()).then(|| with_children(entry, children));
    }
    (!children.is_empty()).then(|| with_children(entry, children))
}

fn matches_file(entry: &FileEntry, query: &str, kind: Option<FileKind>) -> bool {
    let kind_matches = kind.is_none_or(|wanted| wanted == entry.kind);
    let text_matches = query.is_empty() || entry.name.to_lowercase().contains(query);
    kind_matches && text_matches
}

fn with_children(entry: &FileEntry, children: Vec<FileEntry>) -> FileEntry {
    let mut clone = entry.clone();
    clone.children = children;
    clone
}
