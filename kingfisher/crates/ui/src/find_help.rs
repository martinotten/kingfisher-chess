//! Describing where the data lies and where questions are answered.

use std::path::Path;

use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// What the user wants to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpAction {
    /// The data folder in the file manager.
    ShowData,
    /// The page of the program in the browser.
    OpenProject,
}

/// The rows for the data in `folder` and for the page of the program.
pub fn rows(folder: &Path, language: Language) -> Vec<Row<HelpAction>> {
    let folder = folder.display().to_string();
    let show = tr!(language, "help.data.show");
    let open = tr!(language, "help.project.open");
    vec![
        Row::new(
            "data",
            tr!(language, "help.data"),
            tr!(language, "help.data.description"),
            Control::button(folder, show, HelpAction::ShowData),
        ),
        Row::new(
            "project",
            tr!(language, "help.project"),
            tr!(language, "help.project.description"),
            Control::button(String::new(), open, HelpAction::OpenProject),
        ),
    ]
}
