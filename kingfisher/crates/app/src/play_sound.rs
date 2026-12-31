//! Sound decisions for game events, settings and the playback port.

mod play_requests;
pub mod port;
mod store_settings;

pub use play_requests::PlaySound;
pub use store_settings::{SoundCollection, SoundEnabled, SoundSettings, Volume};

/// One sound event the app can request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// A quiet move.
    Move,
    /// A capture.
    Capture,
    /// A check or checkmate.
    Check,
    /// Castling.
    Castling,
    /// A promotion.
    Promotion,
    /// A game begins.
    GameStart,
    /// A game ends.
    GameEnd,
    /// A clock runs low.
    LowClock,
}

impl Sound {
    /// Stable name used for test assertions and translation keys.
    pub fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Capture => "capture",
            Self::Check => "check",
            Self::Castling => "castling",
            Self::Promotion => "promotion",
            Self::GameStart => "game_start",
            Self::GameEnd => "game_end",
            Self::LowClock => "low_clock",
        }
    }
}

/// The preferred sound and the fallback for one event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundChoice {
    /// Sound preferred for the event.
    pub sound: Sound,
    /// Sound used when the preferred clip is unavailable.
    pub fallback: Sound,
}

impl SoundChoice {
    /// Decides the sounds for a move in SAN notation.
    pub fn for_move(san: &str) -> Self {
        let capture = san.contains('x');
        let mate = san.contains('#');
        let check = san.contains('+') || mate;
        let castling = san.starts_with("O-O");
        let promotion = san.contains('=');
        let sound = if promotion {
            Sound::Promotion
        } else if mate {
            Sound::Check
        } else if castling {
            Sound::Castling
        } else if check {
            Sound::Check
        } else if capture {
            Sound::Capture
        } else {
            Sound::Move
        };
        let fallback = if capture { Sound::Capture } else { Sound::Move };
        Self { sound, fallback }
    }

    /// Decides the sounds for a game start.
    pub fn game_start() -> Self {
        Self {
            sound: Sound::GameStart,
            fallback: Sound::Move,
        }
    }

    /// Decides the sounds for a game end.
    pub fn game_end() -> Self {
        Self {
            sound: Sound::GameEnd,
            fallback: Sound::Move,
        }
    }

    /// Decides the sounds for a low clock warning.
    pub fn low_clock() -> Self {
        Self {
            sound: Sound::LowClock,
            fallback: Sound::Move,
        }
    }
}

#[cfg(test)]
mod tests;
