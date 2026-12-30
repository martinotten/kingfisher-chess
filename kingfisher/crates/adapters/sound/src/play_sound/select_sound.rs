//! Embedded clip selection with fallback for missing sound kinds.

use kingfisher_app::play_sound::Sound;
use kingfisher_app::play_sound::port::PlayRequest;

const MOVE_MP3: &[u8] = include_bytes!("../../assets/standard/Move.mp3");
const CAPTURE_MP3: &[u8] = include_bytes!("../../assets/standard/Capture.mp3");

/// Returns the embedded clip for a sound kind when one is bundled.
pub(super) fn clip(sound: Sound) -> Option<&'static [u8]> {
    match sound {
        Sound::Move => Some(MOVE_MP3),
        Sound::Capture => Some(CAPTURE_MP3),
        _ => None,
    }
}

/// Picks the preferred clip, falling back when the preferred kind is absent.
pub(super) fn playable(request: &PlayRequest) -> Option<(Sound, &'static [u8])> {
    if let Some(bytes) = clip(request.sound) {
        return Some((request.sound, bytes));
    }
    clip(request.fallback).map(|bytes| (request.fallback, bytes))
}
