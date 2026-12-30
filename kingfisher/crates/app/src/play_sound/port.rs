//! Port for playing one decided sound.

use super::{Sound, SoundCollection, Volume};

/// A sound request ready for the audio output.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayRequest {
    /// Selected sound collection.
    pub collection: SoundCollection,
    /// Sound preferred for the event.
    pub sound: Sound,
    /// Sound to use when the preferred clip is unavailable.
    pub fallback: Sound,
    /// Playback volume between zero and one.
    pub volume: Volume,
}

/// Blocking-free audio output that never reports device failures to the user.
pub trait SoundPlayer: Send + Sync {
    /// Requests playback of one sound.
    fn play(&self, request: PlayRequest);
}
