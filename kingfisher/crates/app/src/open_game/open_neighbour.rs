//! Stepping to the game before or after an opened one in its file.

use super::error::OpenGameError;
use super::open_file::open_file;
use super::port::GameFileReader;
use crate::locate_game::{FilePlace, Located, OpenedGame, locate_game};

/// Which game of the file comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbour {
    /// The game before the opened one.
    Previous,
    /// The game after the opened one.
    Next,
}

/// Reads the file again and opens the game beside `place`, if there is one.
///
/// The opened game is found by its content, so games other programs added
/// before it do not shift the order.
///
/// # Errors
///
/// Returns the reason the file could not be read.
pub fn open_neighbour(
    port: &dyn GameFileReader,
    place: &FilePlace,
    neighbour: Neighbour,
) -> Result<Option<OpenedGame>, OpenGameError> {
    let file = open_file(port, &place.path)?;
    let current = match locate_game(file.file().text(), place) {
        Located::Range { index, .. } => index,
        Located::Empty | Located::Missing | Located::Ambiguous => place.index,
    };
    let index = match neighbour {
        Neighbour::Previous => file.previous_index(current),
        Neighbour::Next => file.next_index(current),
    };
    index
        .map(|index| file.open_game(index).map_err(OpenGameError::from))
        .transpose()
}
