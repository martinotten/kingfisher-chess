//! Restoring open tabs lazily and writing the session with debounce.
//!
//! Only the active tab's game is parsed when a session is restored; the
//! other tabs carry their stored PGN as pending content until activation.
//! Unsaved games are never lost when a file changed or vanished.

mod error;
mod port;
mod restore_tabs;
mod schedule_save;
mod store_session;
#[cfg(test)]
mod tests;
mod write_tabs;

pub use crate::arrange_tabs::TabIssue;
pub use error::{RestoreNotice, RestoreSessionError, RestoredTabInfo, SESSION_VERSION, TabReport};
pub use port::{FileMeta, QuarantineReason, SessionFilePort};
pub use restore_tabs::{RestoredSession, SESSION_DEBOUNCE_MS, restore, restore_with_debounce};
