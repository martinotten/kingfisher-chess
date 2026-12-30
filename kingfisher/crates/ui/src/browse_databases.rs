#![allow(
    clippy::excessive_nesting,
    clippy::too_many_lines,
    reason = "the databases page shows its list, forms, progress and dialogs in one view"
)]

//! The databases page: list, create, import, export, rename and remove.

#[cfg(test)]
mod tests;

mod create_database_form;
mod create_databases_view;
mod edit_database_dialogs;
mod format_database_labels;
mod press_database_keys;
mod render_database_entries;
mod render_database_toolbar;
mod render_databases_page;
mod render_export_progress;
mod render_import_progress;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Entity, FocusHandle, ListState};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::enter_text::TextInputView;

const ROW_HEIGHT: f32 = 52.0;

/// Closure that reads the database page state from its owner.
pub(crate) type ManageReader = Rc<dyn Fn(&App) -> Option<ManageDatabasesState>>;

/// Read access from the view to the app flow's database state.
pub struct ManageDatabasesAccess {
    read: ManageReader,
}

impl ManageDatabasesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<ManageDatabasesState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    fn read(&self, cx: &App) -> Option<ManageDatabasesState> {
        (self.read)(cx)
    }
}

/// Events the database page reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageDatabasesEvent {
    /// Refresh the database list.
    Refresh,
    /// Select one database.
    Select(PathBuf),
    /// Open the selected database's games page.
    OpenDatabase(PathBuf),
    /// The create form changed.
    EditCreate(kingfisher_app::browse_databases::DatabaseCreateForm),
    /// Create the database described by the form.
    Create,
    /// Ask for PGN files and import them into this database.
    Import(PathBuf),
    /// PGN files were dropped on the window.
    DropImport(Vec<PathBuf>),
    /// Ask where to export this database and start.
    Export(PathBuf),
    /// Export destination chosen.
    ExportChosen {
        /// Source database.
        database: PathBuf,
        /// Export file.
        target: PathBuf,
    },
    /// Cancel the running import or export.
    CancelRunning,
    /// Ask for confirmation before removing a database.
    AskRemove(PathBuf),
    /// Confirm the pending removal.
    ConfirmRemove,
    /// Cancel the pending removal.
    CancelRemove,
    /// Ask to rename a database.
    AskRename(PathBuf),
    /// Rename text changed.
    RenameEdited(String),
    /// Confirm the rename.
    ConfirmRename,
    /// Cancel the rename.
    CancelRename,
    /// Cancel the running or finished operation.
    CloseProgress,
    /// Dismiss the error notice.
    DismissError,
}

type EventHandler = Rc<dyn Fn(ManageDatabasesEvent, &mut App)>;

/// The database management page.
pub struct ManageDatabasesView {
    access: ManageDatabasesAccess,
    state: Option<ManageDatabasesState>,
    handler: Option<EventHandler>,
    create_path: Entity<TextInputView>,
    create_title: Entity<TextInputView>,
    create_description: Entity<TextInputView>,
    rename_input: Entity<TextInputView>,
    list_state: ListState,
    focus_handle: FocusHandle,
    rows_len: usize,
    selected_index: Option<usize>,
    import_started: Option<(u64, Instant)>,
    import_total_bytes: Option<u64>,
}
