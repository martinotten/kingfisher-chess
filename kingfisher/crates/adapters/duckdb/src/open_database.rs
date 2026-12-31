//! Database format, connection ownership and preflight errors.
//!
//! Every database file stores its format version in `db_info`. A version newer
//! than [`CURRENT_FORMAT_VERSION`] is opened read-only and returned as its own
//! typed outcome; an older or unknown file is refused without ever being
//! rewritten. One registry owns the primary connection of each open file and
//! hands out cloned connections, so readers and a writer can share one
//! database instance without opening the file twice.

pub(crate) mod check_source;
mod error;
mod open_connections;
pub(crate) mod store_schema;

#[cfg(test)]
pub(crate) mod lock_database;

#[cfg(test)]
mod tests;

pub use error::OpenError;
pub use open_connections::{
    Database, NewerFormat, OpenOutcome, open_database, position_index_boundary,
};
pub(crate) use open_connections::{
    ReadOnlyLease, is_database_in_use, open_read_only_for_search, replace_closed_file,
};
pub use store_schema::CURRENT_FORMAT_VERSION;
