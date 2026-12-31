//! Stored sound settings: enabled switch, volume and collection.

use serde::{Deserialize, Serialize};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

pub(super) const ENABLED_KEY: &str = "play_sound.enabled";
pub(super) const VOLUME_KEY: &str = "play_sound.volume";
pub(super) const COLLECTION_KEY: &str = "play_sound.collection";

/// Whether sound is turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SoundEnabled(bool);

impl Default for SoundEnabled {
    fn default() -> Self {
        Self(true)
    }
}

impl SoundEnabled {
    /// Creates an enabled or silenced setting.
    pub fn new(enabled: bool) -> Self {
        Self(enabled)
    }

    /// Whether sound is enabled.
    pub fn is_on(self) -> bool {
        self.0
    }
}

fn enabled_valid(_: &SoundEnabled) -> bool {
    true
}

/// Steps between silence and full volume.
const VOLUME_STEPS: f32 = 20.0;

/// Playback volume clamped to the range zero through one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Volume(f32);

impl Default for Volume {
    fn default() -> Self {
        Self(0.8)
    }
}

impl Volume {
    /// Clamps finite values into range; invalid values fall back to the default.
    pub fn new(value: f32) -> Self {
        if value.is_finite() {
            Self(value.clamp(0.0, 1.0))
        } else {
            Self::default()
        }
    }

    /// The volume as a plain number between zero and one.
    pub fn value(self) -> f32 {
        self.0
    }

    /// The volume in whole percent.
    pub fn percent(self) -> u8 {
        (self.0 * 100.0).round() as u8
    }

    /// The next lower five percent step, or `None` when silent.
    pub fn quieter(self) -> Option<Self> {
        let step = (self.0 * VOLUME_STEPS).ceil() - 1.0;
        (step >= 0.0).then(|| Self(step / VOLUME_STEPS))
    }

    /// The next higher five percent step, or `None` at full volume.
    pub fn louder(self) -> Option<Self> {
        let step = (self.0 * VOLUME_STEPS).floor() + 1.0;
        (step <= VOLUME_STEPS).then(|| Self(step / VOLUME_STEPS))
    }

    fn is_valid(self) -> bool {
        self.0.is_finite() && (0.0..=1.0).contains(&self.0)
    }
}

fn volume_valid(value: &Volume) -> bool {
    value.is_valid()
}

/// Bundled sound collections, in the old app's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundCollection {
    /// Electronic futuristic sounds.
    Futuristic,
    /// Short cartoon-like sounds.
    Lisp,
    /// Eight-bit sounds.
    Nes,
    /// Piano-like sounds.
    Piano,
    /// Robotic sounds.
    Robot,
    /// Generic sound effects.
    Sfx,
    /// The bundled standard collection.
    #[default]
    Standard,
    /// Soft woodland sounds.
    Woodland,
}

impl SoundCollection {
    /// All collections that can be selected.
    pub const ALL: [Self; 8] = [
        Self::Futuristic,
        Self::Lisp,
        Self::Nes,
        Self::Piano,
        Self::Robot,
        Self::Sfx,
        Self::Standard,
        Self::Woodland,
    ];

    /// Stable identifier stored in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Futuristic => "futuristic",
            Self::Lisp => "lisp",
            Self::Nes => "nes",
            Self::Piano => "piano",
            Self::Robot => "robot",
            Self::Sfx => "sfx",
            Self::Standard => "standard",
            Self::Woodland => "woodland",
        }
    }
}

fn collection_valid(_: &SoundCollection) -> bool {
    true
}

fn enabled_choice() -> Choice<SoundEnabled> {
    Choice::new(ENABLED_KEY, enabled_valid)
}

fn volume_choice() -> Choice<Volume> {
    Choice::new(VOLUME_KEY, volume_valid)
}

fn collection_choice() -> Choice<SoundCollection> {
    Choice::new(COLLECTION_KEY, collection_valid)
}

/// The three settings that control sound playback.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundSettings {
    pub(super) enabled: SoundEnabled,
    pub(super) volume: Volume,
    pub(super) collection: SoundCollection,
}

impl SoundSettings {
    /// Loads all settings; the flag reports whether any stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (enabled, enabled_replaced) = enabled_choice().read(store);
        let (volume, volume_replaced) = volume_choice().read(store);
        let (collection, collection_replaced) = collection_choice().read(store);
        let settings = Self {
            enabled,
            volume,
            collection,
        };
        (
            settings,
            enabled_replaced || volume_replaced || collection_replaced,
        )
    }

    /// Stores all settings under their own keys.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        enabled_choice().write(store, &self.enabled)?;
        volume_choice().write(store, &self.volume)?;
        collection_choice().write(store, &self.collection)
    }

    /// Whether sound playback is enabled.
    pub fn enabled(&self) -> bool {
        self.enabled.is_on()
    }

    /// Turns sound playback on or off.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = SoundEnabled::new(enabled);
    }

    /// Current volume between zero and one.
    pub fn volume(&self) -> Volume {
        self.volume
    }

    /// Sets and clamps the volume.
    pub fn set_volume(&mut self, volume: Volume) {
        self.volume = volume;
    }

    /// Selected collection.
    pub fn collection(&self) -> SoundCollection {
        self.collection
    }

    /// Selects one of the bundled collections.
    pub fn set_collection(&mut self, collection: SoundCollection) {
        self.collection = collection;
    }
}
