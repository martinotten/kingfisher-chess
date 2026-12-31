//! The two paths an import needs: the list to read and the database to write.

use std::path::Path;

use super::ImportPuzzlesEvent;
use crate::translate_text::{Language, tr, tr_args};

/// One of the paths the user chooses before an import starts.
#[derive(Clone, Copy)]
pub(super) enum PathChoice {
    Source,
    Target,
}

impl PathChoice {
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Source => "import-choose-source",
            Self::Target => "import-choose-target",
        }
    }

    pub(super) const fn row_id(self) -> &'static str {
        match self {
            Self::Source => "import-picker-source",
            Self::Target => "import-picker-target",
        }
    }

    pub(super) const fn event(self) -> ImportPuzzlesEvent {
        match self {
            Self::Source => ImportPuzzlesEvent::ChooseSource,
            Self::Target => ImportPuzzlesEvent::ChooseTarget,
        }
    }

    pub(super) fn title(self, language: Language) -> &'static str {
        match self {
            Self::Source => tr!(language, "import.choose_source"),
            Self::Target => tr!(language, "import.choose_target"),
        }
    }

    /// Names the chosen path, or what to choose while there is none.
    pub(super) fn label(self, language: Language, path: Option<&Path>) -> String {
        let text = path.map_or_else(
            || self.title(language).to_owned(),
            |path| path.display().to_string(),
        );
        match self {
            Self::Source => tr_args!(language, "import.source_label", "path" => text),
            Self::Target => tr_args!(language, "import.target_label", "path" => text),
        }
    }
}
