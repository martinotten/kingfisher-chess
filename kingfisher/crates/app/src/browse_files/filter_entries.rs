//! Text and kind filtering decisions for visible rows.

use super::{FileEntry, FileKind};

pub(super) struct Filter {
    query: String,
    kind: Option<FileKind>,
}

impl Filter {
    pub(super) fn new(search: &str, kind: Option<FileKind>) -> Self {
        Self {
            query: search.trim().to_lowercase(),
            kind,
        }
    }

    pub(super) fn active(&self) -> bool {
        !self.query.is_empty() || self.kind.is_some()
    }

    pub(super) fn entry_visible(&self, entry: &FileEntry) -> bool {
        if entry.kind == FileKind::Folder {
            self.folder_visible(entry)
        } else {
            self.file_visible(entry)
        }
    }

    fn folder_visible(&self, entry: &FileEntry) -> bool {
        if !self.active() {
            return true;
        }
        if self.kind == Some(FileKind::Folder) && self.text_matches(&entry.name) {
            return true;
        }
        entry.children.iter().any(|child| self.entry_visible(child))
    }

    fn file_visible(&self, entry: &FileEntry) -> bool {
        let kind_matches = self.kind.is_none_or(|wanted| wanted == entry.kind);
        kind_matches && self.text_matches(&entry.name)
    }

    fn text_matches(&self, name: &str) -> bool {
        if self.query.is_empty() {
            return true;
        }
        if self.query.is_ascii() {
            let needle = self.query.as_bytes();
            return name
                .as_bytes()
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle));
        }
        name.to_lowercase().contains(&self.query)
    }
}
