//! Files section supplied by the Files page flow.

use std::path::PathBuf;

use gpui::{App, Global};

use crate::describe_settings::{Control, Row, Section};
use crate::translate_text::{Language, tr};

/// The Files folder currently shown, kept for the settings page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilesRootView(PathBuf);

impl Global for FilesRootView {}

impl FilesRootView {
    /// The current folder path.
    pub fn root(&self) -> &PathBuf {
        &self.0
    }

    /// The current folder path installed globally.
    pub fn current(cx: &App) -> PathBuf {
        cx.try_global::<Self>()
            .map(|view| view.0.clone())
            .unwrap_or_default()
    }
}

/// Installs the current Files folder for the settings page.
pub fn apply_files_root(cx: &mut App, root: PathBuf) {
    cx.set_global(FilesRootView(root));
}

/// Builds the Files rows owned by the Files page module.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    let root = FilesRootView::current(cx);
    Section::new(
        "files",
        tr!(language, "settings.section.files"),
        tr!(language, "settings.section.files.description"),
    )
    .words(&[
        "files", "folder", "directory", "path", "dateien", "ordner", "verzeichnis", "pfad",
    ])
    .row(
        Row::new(
            "files-folder",
            tr!(language, "settings.files_folder"),
            tr!(language, "settings.files_folder.description"),
            Control::TextButton {
                text: root.display().to_string(),
                label: tr!(language, "settings.change").to_owned(),
                action: "files.choose_folder",
            },
        )
        .words(&["folder", "directory", "path", "ordner", "verzeichnis", "pfad"]),
    )
}
