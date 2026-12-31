//! Public state, events and command descriptions of the Engines page.

use gpui::App;
use kingfisher_app::install_engine::{EngineEntry, InstalledEngine};
use kingfisher_app::run_engine::{EngineId, OptionValue};

use crate::apply_theme::Theme;
use crate::report_problem::Problem;
use crate::translate_text::Language;

/// One installed engine together with whether its program is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineRow {
    /// Installed engine state.
    pub engine: InstalledEngine,
    /// Whether the binary path does not exist.
    pub missing: bool,
}

/// Progress or result of the current catalogue download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadView {
    /// Display name of the downloaded engine.
    pub name: String,
    /// Bytes received so far.
    pub received: u64,
    /// Expected total size when the catalogue listed one.
    pub total: Option<u64>,
    /// Whether the download is still running.
    pub active: bool,
    /// Failure of the download, if any.
    pub failure: Option<Problem>,
    /// Success text shown after the archive was received.
    pub message: Option<String>,
}

impl DownloadView {
    /// Creates an active download view.
    pub fn active(name: String, total: Option<u64>) -> Self {
        Self {
            name,
            received: 0,
            total,
            active: true,
            failure: None,
            message: None,
        }
    }

    /// Fraction between 0 and 1 for the progress bar.
    pub fn fraction(&self) -> f32 {
        match self.total {
            Some(total) if total > 0 => self.received as f32 / total as f32,
            _ => 0.0,
        }
    }
}

/// State of the catalogue list on the Engines page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogueView {
    /// Catalogue entries loaded for the platform.
    pub entries: Vec<EngineEntry>,
    /// For each entry in `entries`, whether an installed engine matches it.
    pub installed: Vec<bool>,
    /// Whether a catalogue request is running.
    pub loading: bool,
    /// Failure of the catalogue list request.
    pub failure: Option<Problem>,
    /// Whether the list was requested at least once.
    pub loaded: bool,
}

impl CatalogueView {
    /// Whether the catalogue entry at `index` is already installed.
    pub(super) fn is_installed(&self, index: usize) -> bool {
        self.installed.get(index).copied().unwrap_or(false)
    }
}

/// Everything the Engines page draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallEngineState {
    /// Installed engines in display order.
    pub engines: Vec<EngineRow>,
    /// Whether network requests are currently allowed.
    pub network_allowed: bool,
    /// Catalogue list state.
    pub catalogue: CatalogueView,
    /// Current or last download state.
    pub download: Option<DownloadView>,
    /// Failure of one engine operation.
    pub failure: Option<Problem>,
    /// Short result text of the last successful option action.
    pub notice: Option<String>,
}

/// Something the user asked for on the Engines page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallEngineEvent {
    /// Ask for one engine binary and add it.
    AddFromFile,
    /// Recompute the list and missing paths.
    Refresh,
    /// Remove an engine after confirmation.
    Remove(EngineId),
    /// Rename an installed engine.
    Rename {
        /// Engine to rename.
        id: EngineId,
        /// New display name.
        name: String,
    },
    /// Change one UCI option value.
    SetOption {
        /// Engine whose option changes.
        id: EngineId,
        /// New option value.
        value: OptionValue,
    },
    /// Reset one option to its engine default.
    ResetOption {
        /// Engine whose option resets.
        id: EngineId,
        /// Option name.
        name: String,
    },
    /// Reset all option values of one engine.
    ResetOptions(EngineId),
    /// Press one UCI button option.
    PressButton {
        /// Engine whose button is pressed.
        id: EngineId,
        /// Button option name.
        name: String,
    },
    /// Grant or deny network permission.
    SetNetworkAllowed(bool),
    /// Load the engine catalogue.
    LoadCatalogue,
    /// Download one catalogue entry by index.
    Download(usize),
    /// Cancel the running catalogue download.
    CancelDownload,
}

/// Identity of one command of the Engines page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallEngineCommandId {
    /// Add an engine from a file.
    AddFromFile,
    /// Refresh installed engines.
    Refresh,
    /// Load the catalogue.
    LoadCatalogue,
    /// Cancel the active download.
    CancelDownload,
}

/// One command with name, key and enabled state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallEngineCommand {
    /// Stable identity.
    pub id: InstallEngineCommandId,
    /// Translated visible name.
    pub name: &'static str,
    /// Default key, empty when unbound.
    pub key: &'static str,
    /// Whether the command currently applies.
    pub enabled: bool,
}

/// Values needed to open the string-option editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringEdit {
    /// Engine whose option is edited.
    pub id: EngineId,
    /// Option name being edited.
    pub name: String,
    /// Current text shown in the editor.
    pub current: String,
}

/// One editor target opened over the Engines page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditTarget {
    StringOption {
        /// Engine whose option is edited.
        id: EngineId,
        /// Option name being edited.
        name: String,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct EnginePaint {
    pub(crate) language: Language,
    pub(crate) theme: Theme,
}

impl EnginePaint {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            language: Language::current(cx),
            theme: Theme::current(cx),
        }
    }
}
