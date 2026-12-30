//! Saving a game back into its PGN file, as a new file, or appending it.
//!
//! The flow decides encoding, line endings, conflicts and the exact bytes to
//! write before handing a finished [`SavePlan`] to its blocking port. Saves
//! for the same file run through one shared queue so tabs of one file never
//! overwrite each other's earlier games.

mod auto_save;
mod encode_file;
mod error;
mod locate_game;
mod port;
mod prepare_save;
mod run_save;
mod save_request;
#[cfg(test)]
mod tests;

pub use auto_save::{
    AUTO_SAVE_DEBOUNCE_MS, AUTO_SAVE_KEY, AutoSave, AutoSaveEvent, AutoSaveSetting, SaveIo,
};
pub use error::{CloseDecision, SaveGameError, SaveOutcome, SavedGame, decide_closing};
pub use port::{PlanExpectation, ReadFile, SaveFilePort, SavePlan, WrittenFile};
pub use run_save::{SaveService, reload_game};
pub use save_request::{ConflictPolicy, EncodingPolicy, ExistingTarget, SaveRequest, SaveTarget};
