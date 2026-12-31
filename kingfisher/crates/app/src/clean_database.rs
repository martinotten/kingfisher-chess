//! Deleting games from a database and giving the space back.

mod clean_state;
mod error;
mod port;

pub use clean_state::CleanDatabaseState;
pub use error::CleanDatabaseError;
pub use port::{CleanDatabasePort, CleanReport};
