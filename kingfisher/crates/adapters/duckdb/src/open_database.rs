//! Database format, connection ownership and preflight errors.
//!
//! Every database file stores its format version in `db_info`. A version newer
//! than [`CURRENT_FORMAT_VERSION`] is opened read-only and returned as its own
//! typed outcome; an older or unknown file is refused without ever being
//! rewritten. One registry owns the primary connection of each open file and
//! hands out cloned connections, so readers and a writer can share one
//! database instance without opening the file twice.

pub(crate) mod check_source;
mod choose_games;
mod error;
mod open_connections;
pub(crate) mod store_schema;

#[cfg(test)]
pub(crate) mod lock_database;

#[cfg(test)]
mod tests;

pub(crate) use choose_games::choose_games;
pub use error::OpenError;
pub use open_connections::{
    Database, NewerFormat, OpenOutcome, open_database, position_index_boundary,
};
pub(crate) use open_connections::{
    ReadOnlyLease, open_read_only_for_search, replace_closed_file, wait_until_unused,
};
pub use store_schema::CURRENT_FORMAT_VERSION;
