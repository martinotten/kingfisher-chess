//! The databases page: catalogue, create, import, export, rename and remove.

#[cfg(test)]
mod tests;

mod create_databases_view;
mod edit_labels;
mod press_database_keys;
mod remove_database;
mod render_database_entries;
mod render_database_toolbar;
mod render_databases_page;
mod translate_errors;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, FocusHandle, ListState};
use kingfisher_app::browse_databases::{DatabaseLabels, ManageDatabasesState};
use kingfisher_app::clean_database::CleanDatabaseState;
use kingfisher_app::create_database::{CreateDatabaseRequest, CreateDatabaseState};
use kingfisher_app::export_games::ExportGamesState;
use kingfisher_app::import_games::ImportGamesState;

use crate::apply_theme::Dialog;
use crate::create_database::CreateDatabaseView;
use crate::export_games::ExportGamesView;
use crate::import_games::ImportGamesView;

use self::edit_labels::RenameFields;

const ROW_HEIGHT: f32 = 52.0;

/// State of the composed databases page from each owning flow.
#[derive(Clone, Debug)]
pub struct BrowseDatabasesState {
    /// Catalogue flow state.
    pub catalog: ManageDatabasesState,
    /// Create-database flow state.
    pub create: CreateDatabaseState,
    /// Import-games flow state.
    pub import: ImportGamesState,
    /// Export-games flow state.
    pub export: ExportGamesState,
    /// Clean-database flow state.
    pub clean: CleanDatabaseState,
}

/// Closure that reads the composed state from its owner.
pub(crate) type ManageReader = Rc<dyn Fn(&App) -> Option<Arc<BrowseDatabasesState>>>;

/// Read access from the view to the flows' database states.
pub struct ManageDatabasesAccess {
    read: ManageReader,
}

impl ManageDatabasesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<Arc<BrowseDatabasesState>> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    fn read(&self, cx: &App) -> Option<Arc<BrowseDatabasesState>> {
        (self.read)(cx)
    }
}

/// Events the composed database page reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageDatabasesEvent {
    /// Refresh the catalogue.
    Refresh,
    /// Select one database.
    Select(PathBuf),
    /// Open the selected database's games page.
    OpenDatabase(PathBuf),
    /// The create form changed.
    EditCreate(CreateDatabaseRequest),
    /// Create the database described by the form.
    Create(CreateDatabaseRequest),
    /// Cancel running database creation.
    CancelCreate,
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
    /// Cancel the running import.
    CancelImport,
    /// Cancel the running export.
    CancelExport,
    /// Ask before cleaning up this database.
    AskCleanUp(PathBuf),
    /// Stop the running cleaning or dismiss its result.
    EndCleanUp,
    /// Ask for confirmation before removing a database.
    AskRemove(PathBuf),
    /// Confirm the pending removal.
    ConfirmRemove,
    /// Cancel the pending removal.
    CancelRemove,
    /// Ask to rename a database.
    AskRename(PathBuf),
    /// A field of the rename form changed.
    RenameEdited(DatabaseLabels),
    /// Confirm the rename.
    ConfirmRename,
    /// Cancel the rename.
    CancelRename,
    /// Dismiss the catalogue error notice.
    DismissError,
}

type EventHandler = Rc<dyn Fn(ManageDatabasesEvent, &mut App)>;

/// The composed database management page.
pub struct ManageDatabasesView {
    access: ManageDatabasesAccess,
    state: Option<Arc<BrowseDatabasesState>>,
    handler: Option<EventHandler>,
    create: Entity<CreateDatabaseView>,
    create_dialog: Entity<Dialog>,
    create_open: bool,
    import: Entity<ImportGamesView>,
    export: Entity<ExportGamesView>,
    rename: RenameFields,
    list_state: ListState,
    focus_handle: FocusHandle,
    rows_len: usize,
    selected_index: Option<usize>,
}
