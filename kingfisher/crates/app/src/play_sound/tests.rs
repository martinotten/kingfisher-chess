use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::port::{PlayRequest, SoundPlayer};
use super::store_settings::{COLLECTION_KEY, ENABLED_KEY, VOLUME_KEY};
use super::*;
use crate::remember_choice::{ChoiceStore, MemoryStore, StoreError};

struct RecordingPlayer {
    requests: Mutex<Vec<PlayRequest>>,
}

impl RecordingPlayer {
    fn new() -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<PlayRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl SoundPlayer for RecordingPlayer {
    fn play(&self, request: PlayRequest) {
        self.requests.lock().unwrap().push(request);
    }
}

struct FailingStore {
    fail_at: usize,
    writes: AtomicUsize,
}

impl FailingStore {
    fn new(fail_at: usize) -> Self {
        Self {
            fail_at,
            writes: AtomicUsize::new(0),
        }
    }
}

impl ChoiceStore for FailingStore {
    fn read(&self, _: &str) -> Option<String> {
        None
    }

    fn write(&self, _: &str, _: &str) -> Result<(), StoreError> {
        let count = self.writes.fetch_add(1, Ordering::SeqCst) + 1;
        if count == self.fail_at {
            Err(StoreError::ReadOnly)
        } else {
            Ok(())
        }
    }
}

fn stored(entries: &[(&str, &str)]) -> MemoryStore {
    let store = MemoryStore::new();
    for (key, value) in entries {
        store.write(key, value).unwrap();
    }
    store
}

#[test]
fn move_choices_cover_plain_moves_and_captures() {
    assert_eq!(
        SoundChoice::for_move("e4"),
        SoundChoice {
            sound: Sound::Move,
            fallback: Sound::Move
        }
    );
    assert_eq!(
        SoundChoice::for_move("exd5"),
        SoundChoice {
            sound: Sound::Capture,
            fallback: Sound::Capture
        }
    );
}

#[test]
fn move_choices_cover_checks_checks_mate_and_capture_checks() {
    assert_eq!(SoundChoice::for_move("Qh5+").sound, Sound::Check);
    assert_eq!(SoundChoice::for_move("Qh5+").fallback, Sound::Move);
    assert_eq!(SoundChoice::for_move("Qh5#").sound, Sound::Check);
    assert_eq!(SoundChoice::for_move("Qxd7+").sound, Sound::Check);
    assert_eq!(SoundChoice::for_move("Qxd7+").fallback, Sound::Capture);
    assert_eq!(SoundChoice::for_move("Qxf7#").fallback, Sound::Capture);
}

#[test]
fn move_choices_cover_castling_and_promotion() {
    assert_eq!(SoundChoice::for_move("O-O").sound, Sound::Castling);
    assert_eq!(SoundChoice::for_move("O-O-O+").sound, Sound::Castling);
    assert_eq!(SoundChoice::for_move("O-O-O+").fallback, Sound::Move);
    assert_eq!(SoundChoice::for_move("O-O#").sound, Sound::Check);
    assert_eq!(SoundChoice::for_move("e8=Q").sound, Sound::Promotion);
    assert_eq!(SoundChoice::for_move("e8=Q").fallback, Sound::Move);
    assert_eq!(SoundChoice::for_move("exd8=Q+").fallback, Sound::Capture);
}

#[test]
fn game_event_choices_request_their_sounds_with_move_fallback() {
    assert_eq!(
        SoundChoice::game_start(),
        SoundChoice {
            sound: Sound::GameStart,
            fallback: Sound::Move
        }
    );
    assert_eq!(
        SoundChoice::game_end(),
        SoundChoice {
            sound: Sound::GameEnd,
            fallback: Sound::Move
        }
    );
    assert_eq!(
        SoundChoice::low_clock(),
        SoundChoice {
            sound: Sound::LowClock,
            fallback: Sound::Move
        }
    );
}

#[test]
fn default_settings_enable_standard_sound_at_eighty_percent() {
    let settings = SoundSettings::default();
    assert!(settings.enabled());
    assert_eq!(settings.volume().value(), 0.8);
    assert_eq!(settings.collection().id(), "standard");
    assert_eq!(
        SoundCollection::ALL
            .iter()
            .map(|collection| collection.id())
            .collect::<Vec<_>>(),
        [
            "futuristic",
            "lisp",
            "nes",
            "piano",
            "robot",
            "sfx",
            "standard",
            "woodland"
        ]
    );
    assert_eq!(SoundCollection::Standard.id(), "standard");
}

#[test]
fn volume_and_enabled_newtypes_apply_rules() {
    assert_eq!(Volume::new(0.25).value(), 0.25);
    assert_eq!(Volume::new(0.0).value(), 0.0);
    assert_eq!(Volume::new(1.0).value(), 1.0);
    assert_eq!(Volume::new(-0.5).value(), 0.0);
    assert_eq!(Volume::new(2.0).value(), 1.0);
    assert_eq!(Volume::new(f32::NAN).value(), 0.8);
    assert_eq!(Volume::new(f32::INFINITY).value(), 0.8);
    assert!(SoundEnabled::new(true).is_on());
    assert!(!SoundEnabled::new(false).is_on());
}

#[test]
fn settings_setters_update_values() {
    let mut settings = SoundSettings::default();
    settings.set_enabled(false);
    settings.set_volume(Volume::new(0.35));
    assert!(!settings.enabled());
    assert_eq!(settings.volume().value(), 0.35);
    assert_eq!(settings.collection().id(), "standard");
    settings.set_volume(Volume::new(3.0));
    assert_eq!(settings.volume().value(), 1.0);
}

#[test]
fn missing_settings_load_defaults_without_reporting_replacement() {
    let store = MemoryStore::new();
    let (settings, replaced) = SoundSettings::load(&store);
    assert_eq!(settings, SoundSettings::default());
    assert!(!replaced);
}

#[test]
fn valid_stored_settings_load_unchanged_and_keep_other_keys() {
    let store = stored(&[
        (ENABLED_KEY, "false"),
        (VOLUME_KEY, "0.25"),
        (COLLECTION_KEY, "\"standard\""),
        ("other.key", "kept"),
    ]);
    let (settings, replaced) = SoundSettings::load(&store);
    assert!(!replaced);
    assert!(!settings.enabled());
    assert_eq!(settings.volume().value(), 0.25);
    assert_eq!(store.read("other.key"), Some("kept".to_owned()));
}

#[test]
fn invalid_volume_is_replaced_while_other_values_survive() {
    for value in ["\"loud\"", "2.0", "-0.1", "null"] {
        let store = stored(&[
            (ENABLED_KEY, "false"),
            (VOLUME_KEY, value),
            (COLLECTION_KEY, "\"standard\""),
        ]);
        let (settings, replaced) = SoundSettings::load(&store);
        assert!(replaced, "{value}");
        assert!(!settings.enabled());
        assert_eq!(settings.volume().value(), 0.8);
    }
}

#[test]
fn invalid_enabled_and_collection_values_are_replaced() {
    let bad_enabled = stored(&[(ENABLED_KEY, "\"yes\"")]);
    let (settings, replaced) = SoundSettings::load(&bad_enabled);
    assert!(replaced);
    assert_eq!(settings, SoundSettings::default());
    let good_collection = stored(&[(COLLECTION_KEY, "\"piano\"")]);
    let (settings, replaced) = SoundSettings::load(&good_collection);
    assert!(!replaced);
    assert_eq!(settings.collection().id(), "piano");
    let bad_collection = stored(&[(COLLECTION_KEY, "\"unknown\"")]);
    let (settings, replaced) = SoundSettings::load(&bad_collection);
    assert!(replaced);
    assert_eq!(settings.collection().id(), "standard");
}

#[test]
fn saving_settings_writes_three_json_values() {
    let store = MemoryStore::new();
    let mut settings = SoundSettings::default();
    settings.save(&store).unwrap();
    assert_eq!(store.read(ENABLED_KEY).as_deref(), Some("true"));
    assert_eq!(store.read(VOLUME_KEY).as_deref(), Some("0.8"));
    assert_eq!(store.read(COLLECTION_KEY).as_deref(), Some("\"standard\""));
    settings.set_enabled(false);
    settings.set_volume(Volume::new(0.25));
    settings.save(&store).unwrap();
    assert_eq!(store.read(ENABLED_KEY).as_deref(), Some("false"));
    assert_eq!(store.read(VOLUME_KEY).as_deref(), Some("0.25"));
}

#[test]
fn saving_settings_propagates_store_failures_at_each_key() {
    for fail_at in 1..=3 {
        let store = FailingStore::new(fail_at);
        assert!(matches!(
            SoundSettings::default().save(&store),
            Err(StoreError::ReadOnly)
        ));
    }
}

#[test]
fn controller_loads_and_saves_settings() {
    let store = stored(&[(ENABLED_KEY, "false"), (VOLUME_KEY, "0.5")]);
    let (mut controller, replaced) = PlaySound::load(&store);
    assert!(!replaced);
    assert!(!controller.settings().enabled());
    controller.set_enabled(true);
    controller.set_volume(Volume::new(0.4));
    assert!(controller.settings().enabled());
    assert_eq!(controller.settings().volume().value(), 0.4);
    controller.save(&store).unwrap();
    assert_eq!(store.read(ENABLED_KEY).as_deref(), Some("true"));
    assert_eq!(store.read(VOLUME_KEY).as_deref(), Some("0.4"));
}

#[test]
fn controller_plays_enabled_moves_with_settings() {
    let player = RecordingPlayer::new();
    let mut settings = SoundSettings::default();
    settings.set_volume(Volume::new(0.35));
    let controller = PlaySound::new(settings);
    assert!(controller.play_move(&player, "exd5"));
    let requests = player.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].collection, SoundCollection::Standard);
    assert_eq!(requests[0].sound, Sound::Capture);
    assert_eq!(requests[0].fallback, Sound::Capture);
    assert_eq!(requests[0].volume.value(), 0.35);
}

#[test]
fn controller_plays_game_events() {
    let player = RecordingPlayer::new();
    let controller = PlaySound::new(SoundSettings::default());
    assert!(controller.play_game_start(&player));
    assert!(controller.play_game_end(&player));
    assert!(controller.play_low_clock(&player));
    let requests = player.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].sound, Sound::GameStart);
    assert_eq!(requests[1].sound, Sound::GameEnd);
    assert_eq!(requests[2].sound, Sound::LowClock);
    assert!(
        requests
            .iter()
            .all(|request| request.fallback == Sound::Move)
    );
}

#[test]
fn controller_is_silent_when_disabled() {
    let player = RecordingPlayer::new();
    let mut controller = PlaySound::new(SoundSettings::default());
    controller.set_enabled(false);
    assert!(!controller.play_move(&player, "e4"));
    assert!(!controller.play_game_start(&player));
    assert!(player.requests().is_empty());
}

#[test]
fn controller_plays_at_zero_volume_as_a_request() {
    let player = RecordingPlayer::new();
    let mut controller = PlaySound::new(SoundSettings::default());
    controller.set_volume(Volume::new(0.0));
    assert!(controller.play(&player, SoundChoice::for_move("e4")));
    let requests = player.requests();
    assert_eq!(requests[0].volume.value(), 0.0);
}

#[test]
fn collection_setter_and_test_preview_use_current_settings() {
    let store = stored(&[(COLLECTION_KEY, "\"piano\"")]);
    let (mut controller, _) = PlaySound::load(&store);
    assert_eq!(controller.settings().collection(), SoundCollection::Piano);
    controller.set_collection(SoundCollection::Woodland);
    controller.set_volume(Volume::new(0.25));
    controller.set_enabled(false);
    let player = RecordingPlayer::new();
    controller.play_test(&player);
    let requests = player.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].collection, SoundCollection::Woodland);
    assert_eq!(requests[0].sound, Sound::Move);
    assert_eq!(requests[0].volume.value(), 0.25);
}

#[test]
fn volume_moves_in_even_steps_and_stops_at_both_ends() {
    let mut volume = Volume::new(1.0);
    assert_eq!(volume.louder(), None);
    for percent in (0..100).step_by(5).rev() {
        volume = volume.quieter().expect("not silent yet");
        assert_eq!(volume.percent(), percent);
    }
    assert_eq!(volume.quieter(), None);
    for percent in (5..=100).step_by(5) {
        volume = volume.louder().expect("not full yet");
        assert_eq!(volume.percent(), percent);
    }
    let between = Volume::new(0.82);
    assert_eq!(between.quieter().map(Volume::percent), Some(80));
    assert_eq!(between.louder().map(Volume::percent), Some(85));
}
