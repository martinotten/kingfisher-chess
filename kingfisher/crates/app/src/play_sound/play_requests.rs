//! Use cases that combine sound settings with one decided sound.

use super::SoundChoice;
use super::port::{PlayRequest, SoundPlayer};
use super::store_settings::SoundSettings;
use crate::remember_choice::{ChoiceStore, StoreError};

/// Owns sound settings and plays decided sounds when sound is enabled.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySound {
    settings: SoundSettings,
}

impl PlaySound {
    /// Creates a controller from settings.
    pub fn new(settings: SoundSettings) -> Self {
        Self { settings }
    }

    /// Loads stored settings; the flag reports whether any value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (settings, replaced) = SoundSettings::load(store);
        (Self::new(settings), replaced)
    }

    /// Current sound settings.
    pub fn settings(&self) -> &SoundSettings {
        &self.settings
    }

    /// Persists the current settings.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.settings.save(store)
    }

    /// Turns sound on or off.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.settings.set_enabled(enabled);
    }

    /// Sets and clamps the volume.
    pub fn set_volume(&mut self, volume: f32) {
        self.settings.set_volume(volume);
    }

    /// Plays a decided sound unless sound is turned off.
    pub fn play(&self, player: &dyn SoundPlayer, choice: SoundChoice) -> bool {
        if !self.settings.enabled.is_on() {
            return false;
        }
        player.play(PlayRequest {
            collection: self.settings.collection,
            sound: choice.sound,
            fallback: choice.fallback,
            volume: self.settings.volume,
        });
        true
    }

    /// Plays the sound for a move in SAN notation.
    pub fn play_move(&self, player: &dyn SoundPlayer, san: &str) -> bool {
        self.play(player, SoundChoice::for_move(san))
    }

    /// Plays the game start sound.
    pub fn play_game_start(&self, player: &dyn SoundPlayer) -> bool {
        self.play(player, SoundChoice::game_start())
    }

    /// Plays the game end sound.
    pub fn play_game_end(&self, player: &dyn SoundPlayer) -> bool {
        self.play(player, SoundChoice::game_end())
    }

    /// Plays the low clock warning sound.
    pub fn play_low_clock(&self, player: &dyn SoundPlayer) -> bool {
        self.play(player, SoundChoice::low_clock())
    }
}
