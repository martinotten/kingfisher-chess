//! Access closures and events for the puzzle import view.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::App;
use kingfisher_app::import_puzzles::{ImportAction, ImportSnapshot};

/// Something the import view asks its owner to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportPuzzlesEvent {
    /// Download the puzzles of Lichess into a new database.
    DownloadList,
    /// Choose the puzzle CSV list to import.
    ChooseSource,
    /// Choose the database file to create.
    ChooseTarget,
    /// Go on solving, with the new database once the import succeeded.
    SolvePuzzles,
}

/// Closure that reads the import tab snapshot.
pub(crate) type ImportReader = Rc<dyn Fn(&App) -> Option<Arc<ImportSnapshot>>>;

/// Closure that applies one action and returns the new snapshot.
pub(crate) type ImportUpdater =
    Rc<dyn Fn(&mut App, ImportAction, Duration) -> Option<Arc<ImportSnapshot>>>;

/// The read and update closures that connect the import view to its owner.
pub struct ImportAccess {
    read: ImportReader,
    update: ImportUpdater,
}

impl ImportAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<Arc<ImportSnapshot>> + 'static,
        update: impl Fn(&mut App, ImportAction, Duration) -> Option<Arc<ImportSnapshot>> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<Arc<ImportSnapshot>> {
        (self.read)(cx)
    }

    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: ImportAction,
        now: Duration,
    ) -> Option<Arc<ImportSnapshot>> {
        (self.update)(cx, action, now)
    }
}
