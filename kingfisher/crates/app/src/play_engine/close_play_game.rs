//! Background replies and bounded shutdown of one running game.

use super::describe_game::{BackgroundEvent, GameUpdate};
use super::error::PlayError;
use super::play_game::PlayGame;
use super::run_clock::Timestamp;

impl PlayGame {
    /// Applies a background reply with the timestamp it arrived at.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::StaleBackground`] when the reply belongs to an
    /// older search, or a game error if the state no longer accepts it.
    pub fn apply_background(
        &mut self,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        self.apply_background_impl(event, now)
    }

    /// Stops all engine processes and book work within a bounded time.
    pub async fn close(mut self) {
        self.stop_jobs();
        let white = self.white_worker.take();
        let black = self.black_worker.take();
        match (white, black) {
            (Some(white), Some(black)) => {
                tokio::join!(white.close(), black.close());
            }
            (Some(worker), None) | (None, Some(worker)) => worker.close().await,
            (None, None) => {}
        }
    }

    fn stop_jobs(&mut self) {
        self.lifecycle.send_replace(true);
        if let Some((_, cancel)) = self.active_cancel.take() {
            cancel.cancel();
        }
        self.book_slot.cancel();
        self.book_pending = None;
        self.events = None;
    }
}
