//! Database format, connection ownership and preflight errors.
//!
//! Every database file stores its format version in `db_info`. A version newer
//! than [`CURRENT_FORMAT_VERSION`] is opened read-only and returned as its own
//! typed outcome; an older or unknown file is refused without ever being
//! rewritten. One registry owns the primary connection of each open file and
//! hands out cloned connections, so readers and a writer can share one
//! database instance without opening the file twice.

mod open_connections;
mod error;
pub(crate) mod store_schema;
pub(crate) mod check_source;

#[cfg(test)]
mod tests;

pub use open_connections::{Database, NewerFormat, OpenOutcome, open_database};
pub use error::OpenError;
pub use store_schema::CURRENT_FORMAT_VERSION;
