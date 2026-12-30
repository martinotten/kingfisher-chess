//! Browser state for the file tree, filtering and selection.

use std::collections::BTreeSet;

use super::error::BrowseError;
use super::filter_entries;
use super::port::FileShelf;
use super::{EntryPath, FileEntry, FileKind};

/// One visible row of the browser tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    /// Nesting depth below the root; zero for top-level entries.
    pub depth: usize,
    /// Entry shown in the row.
    pub entry: FileEntry,
}

/// State of the file browser across reloads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileBrowser {
    entries: Vec<FileEntry>,
    expanded: BTreeSet<EntryPath>,
    selected: Option<EntryPath>,
    search: String,
    filter: Option<FileKind>,
}

impl FileBrowser {
    /// Creates an empty browser state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reloads the folder tree, keeping expanded folders and a surviving selection.
    pub fn reload(
        &mut self,
        shelf: &dyn FileShelf,
        count_games: fn(&str) -> usize,
    ) -> Result<(), BrowseError> {
        let mut entries = shelf.list(count_games)?;
        super::sort_entries::sort(&mut entries);
        self.entries = entries;
        let selection_survives = self
            .selected
            .as_ref()
            .is_some_and(|path| self.entry(path).is_some());
        if !selection_survives {
            self.selected = None;
        }
        Ok(())
    }

    /// All entries below the root.
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    /// Finds an entry by its relative path.
    pub fn entry(&self, path: &EntryPath) -> Option<&FileEntry> {
        self.entries.iter().find_map(|entry| entry.find(path))
    }

    /// Entries after applying the current search text and kind filter.
    pub fn visible_entries(&self) -> Vec<FileEntry> {
        filter_entries::filter(&self.entries, &self.search, self.filter)
    }

    /// Flattened rows of the visible tree, expanding all rows while filtering.
    pub fn visible_rows(&self) -> Vec<FileRow> {
        let entries = self.visible_entries();
        let context = RowContext {
            expanded: &self.expanded,
            expand_all: !self.search.trim().is_empty() || self.filter.is_some(),
        };
        let mut rows = Vec::new();
        push_rows(&mut rows, entries, 0, &context);
        rows
    }

    /// Current search text.
    pub fn search(&self) -> &str {
        &self.search
    }

    /// Replaces the search text.
    pub fn set_search(&mut self, search: impl Into<String>) {
        self.search = search.into();
    }

    /// Current file kind filter.
    pub fn filter(&self) -> Option<FileKind> {
        self.filter
    }

    /// Replaces the file kind filter.
    pub fn set_filter(&mut self, filter: Option<FileKind>) {
        self.filter = filter;
    }

    /// Selected entry path, if any.
    pub fn selected(&self) -> Option<&EntryPath> {
        self.selected.as_ref()
    }

    /// Selects an existing entry; a missing path clears the selection.
    pub fn select(&mut self, path: &EntryPath) {
        self.selected = self.entry(path).map(|_| path.clone());
    }

    /// Clears the selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Whether a folder is expanded.
    pub fn is_expanded(&self, path: &EntryPath) -> bool {
        self.expanded.contains(path)
    }

    /// Expands or collapses a folder that exists in the tree.
    pub fn set_expanded(&mut self, path: &EntryPath, expanded: bool) {
        let is_folder = self
            .entry(path)
            .is_some_and(|entry| entry.kind == FileKind::Folder);
        if !is_folder {
            return;
        }
        if expanded {
            self.expanded.insert(path.clone());
        } else {
            self.expanded.remove(path);
        }
    }

    /// Toggles a folder that exists in the tree.
    pub fn toggle_folder(&mut self, path: &EntryPath) {
        let expanded = !self.is_expanded(path);
        self.set_expanded(path, expanded);
    }
}

struct RowContext<'a> {
    expanded: &'a BTreeSet<EntryPath>,
    expand_all: bool,
}

fn push_rows(
    rows: &mut Vec<FileRow>,
    entries: Vec<FileEntry>,
    depth: usize,
    context: &RowContext<'_>,
) {
    for mut entry in entries {
        let is_folder = entry.kind == FileKind::Folder;
        let open = is_folder && (context.expand_all || context.expanded.contains(&entry.path));
        let children = std::mem::take(&mut entry.children);
        rows.push(FileRow { depth, entry });
        if open {
            push_rows(rows, children, depth + 1, context);
        }
    }
}
