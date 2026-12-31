//! Restoring open tabs lazily and writing the session with debounce.
//!
//! Only the active tab's game is parsed when a session is restored; the
//! other tabs carry their stored PGN as pending content until activation.
//! Unsaved games are never lost when a file changed or vanished.

mod error;
mod port;
mod resolve_tab;
mod restore_tabs;
mod store_session;
#[cfg(test)]
mod tests;
mod write_session;
mod write_tabs;

pub use error::{RestoreNotice, RestoreSessionError, RestoredTabInfo, SESSION_VERSION, TabReport};
pub use port::{FileMeta, QuarantineReason, SessionFilePort};
pub use resolve_tab::{
    ActivateTab, ActivatedTab, CheckTab, CheckedTab, apply_activation, apply_check,
    take_activation, take_check,
};
pub use restore_tabs::{RestoredTabs, restore};
pub use write_session::{
    SESSION_DEBOUNCE_MS, SessionWriteRequest, SessionWriteResult, WriteSession,
};
pub use write_tabs::ActivityGame;
