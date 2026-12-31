//! The owned background event stream of one game.

use tokio::sync::{mpsc, watch};

use super::describe_game::BackgroundEvent;

/// The stream of book replies and engine replies for one game.
///
/// It is owned separately from the game so a view can await it in a task while
/// still calling the game's input methods. It ends when the game is closed or
/// dropped, or when the stream itself is dropped.
pub struct GameEvents {
    receiver: mpsc::UnboundedReceiver<BackgroundEvent>,
    closed: watch::Receiver<bool>,
}

impl GameEvents {
    pub(super) fn new(
        receiver: mpsc::UnboundedReceiver<BackgroundEvent>,
        closed: watch::Receiver<bool>,
    ) -> Self {
        Self { receiver, closed }
    }

    /// Waits for the next background reply, or returns `None` once the game
    /// was closed or dropped.
    pub async fn next(&mut self) -> Option<BackgroundEvent> {
        if *self.closed.borrow() {
            return None;
        }
        tokio::select! {
            biased;
            _ = self.closed.changed() => None,
            event = self.receiver.recv() => event,
        }
    }
}
