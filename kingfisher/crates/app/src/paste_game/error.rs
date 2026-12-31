//! Why nothing can be opened from a text.

use crate::allow_network::RequestError;

/// Why a text or a link leads to no game.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    /// The text is empty or holds neither a tag nor a move.
    #[error("the text contains no game")]
    NoGame,
    /// The text looks like a FEN, but the position cannot be played.
    #[error("the FEN does not describe a playable position")]
    InvalidFen,
    /// The address does not lead to a game on Lichess or Chess.com.
    #[error("the address does not lead to a known game")]
    UnknownLink,
    /// The server does not know the game or does not show it.
    #[error("the server does not know the game")]
    GameNotFound,
    /// The server was not asked or did not answer.
    #[error(transparent)]
    Request(RequestError),
    /// The server answered with something that is not a game.
    #[error("the answer of the server is not a game")]
    UnreadableAnswer,
}

impl From<RequestError> for PasteError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Status(404) => Self::GameNotFound,
            // Chess.com sometimes shows its games to browsers only.
            RequestError::Status(403) => Self::UnreadableAnswer,
            other => Self::Request(other),
        }
    }
}
