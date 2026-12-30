//! Deterministic folder-first ordering for the file tree.

use super::{FileEntry, FileKind};

pub(super) fn sort(entries: &mut [FileEntry]) {
    for entry in entries.iter_mut() {
        sort(&mut entry.children);
    }
    entries.sort_by(|left, right| {
        let left_folder = left.kind == FileKind::Folder;
        let right_folder = right.kind == FileKind::Folder;
        right_folder
            .cmp(&left_folder)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
}
