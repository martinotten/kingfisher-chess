//! Browser state for the file tree, filtering and selection.

use std::collections::BTreeSet;

use super::filter_entries::Filter;
use super::sort_entries;
use super::{EntryPath, EntryStatus, FileEntry, FileKind};

/// One visible row of the browser tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRow<'a> {
    /// Nesting depth below the root; zero for top-level entries.
    pub depth: usize,
    /// Entry shown in the row.
    pub entry: &'a FileEntry,
}

/// State of the file browser across entry updates.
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

    /// Replaces the tree with finished entries, sorting once and keeping state.
    pub fn set_entries(&mut self, mut entries: Vec<FileEntry>) {
        sort_entries::sort(&mut entries);
        self.entries = entries;
        let selection_survives = self
            .selected
            .as_ref()
            .is_some_and(|path| self.entry(path).is_some());
        if !selection_survives {
            self.selected = None;
        }
    }

    /// All entries below the root.
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    /// Finds an entry by its relative path.
    pub fn entry(&self, path: &EntryPath) -> Option<&FileEntry> {
        self.entries.iter().find_map(|entry| entry.find(path))
    }

    /// Flattened rows of the visible tree; filtered trees expand all folders.
    pub fn visible_rows(&self) -> Vec<FileRow<'_>> {
        let filter = Filter::new(&self.search, self.filter);
        let expand_all = filter.active();
        let mut walker = RowWalker {
            rows: Vec::new(),
            expanded: &self.expanded,
            expand_all,
            filter,
        };
        walker.walk(&self.entries, 0);
        walker.rows
    }

    /// The first visible file whose games were not counted yet.
    pub fn next_uncounted(&self) -> Option<&EntryPath> {
        let rows = self.visible_rows();
        let uncounted = |entry: &FileEntry| {
            entry.kind != FileKind::Folder
                && entry.game_count.is_none()
                && entry.status == EntryStatus::Readable
        };
        let row = rows.into_iter().find(|row| uncounted(row.entry))?;
        Some(&row.entry.path)
    }

    /// Stores how many games a file has; without a count it could not be read.
    pub fn set_game_count(&mut self, path: &EntryPath, count: Option<u64>) {
        let mut entries = self.entries.iter_mut();
        let Some(entry) = entries.find_map(|entry| entry.find_mut(path)) else {
            return;
        };
        entry.game_count = count;
        if count.is_none() {
            entry.status = EntryStatus::Unreadable;
        }
    }

    /// Remaps expansion and selection below a renamed or moved folder.
    pub fn replace_path(&mut self, from: &EntryPath, to: &EntryPath) {
        if from == to {
            return;
        }
        let remapped: BTreeSet<EntryPath> = self
            .expanded
            .iter()
            .map(|path| path.replace_prefix(from, to))
            .collect();
        self.expanded = remapped;
        if let Some(selected) = &self.selected {
            self.selected = Some(selected.replace_prefix(from, to));
        }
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

struct RowWalker<'a> {
    rows: Vec<FileRow<'a>>,
    expanded: &'a BTreeSet<EntryPath>,
    expand_all: bool,
    filter: Filter,
}

impl<'a> RowWalker<'a> {
    fn walk(&mut self, entries: &'a [FileEntry], depth: usize) {
        for entry in entries {
            if !self.filter.entry_visible(entry) {
                continue;
            }
            self.rows.push(FileRow { depth, entry });
            if entry.kind == FileKind::Folder
                && (self.expand_all || self.expanded.contains(&entry.path))
            {
                self.walk(&entry.children, depth + 1);
            }
        }
    }
}
