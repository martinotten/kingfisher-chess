//! Embedded clips of every bundled collection with fallback for missing kinds.

use kingfisher_app::play_sound::Sound;
use kingfisher_app::play_sound::SoundCollection;
use kingfisher_app::play_sound::port::PlayRequest;

const FUTURISTIC_MOVE: &[u8] = include_bytes!("../../assets/futuristic/Move.mp3");
const FUTURISTIC_CAPTURE: &[u8] = include_bytes!("../../assets/futuristic/Capture.mp3");
const FUTURISTIC_CHECK: &[u8] = include_bytes!("../../assets/futuristic/Check.mp3");

const LISP_MOVE: &[u8] = include_bytes!("../../assets/lisp/Move.mp3");
const LISP_CAPTURE: &[u8] = include_bytes!("../../assets/lisp/Capture.mp3");
const LISP_CHECK: &[u8] = include_bytes!("../../assets/lisp/Check.mp3");
const LISP_CASTLES: &[u8] = include_bytes!("../../assets/lisp/Castles.mp3");

const NES_MOVE: &[u8] = include_bytes!("../../assets/nes/Move.mp3");
const NES_CAPTURE: &[u8] = include_bytes!("../../assets/nes/Capture.mp3");
const NES_CHECK: &[u8] = include_bytes!("../../assets/nes/Check.mp3");

const PIANO_MOVE: &[u8] = include_bytes!("../../assets/piano/Move.mp3");
const PIANO_CAPTURE: &[u8] = include_bytes!("../../assets/piano/Capture.mp3");
const PIANO_CHECK: &[u8] = include_bytes!("../../assets/piano/Check.mp3");

const ROBOT_MOVE: &[u8] = include_bytes!("../../assets/robot/Move.mp3");
const ROBOT_CAPTURE: &[u8] = include_bytes!("../../assets/robot/Capture.mp3");
const ROBOT_CHECK: &[u8] = include_bytes!("../../assets/robot/Check.mp3");

const SFX_MOVE: &[u8] = include_bytes!("../../assets/sfx/Move.mp3");
const SFX_CAPTURE: &[u8] = include_bytes!("../../assets/sfx/Capture.mp3");
const SFX_CHECK: &[u8] = include_bytes!("../../assets/sfx/Check.mp3");

const STANDARD_MOVE: &[u8] = include_bytes!("../../assets/standard/Move.mp3");
const STANDARD_CAPTURE: &[u8] = include_bytes!("../../assets/standard/Capture.mp3");

const WOODLAND_MOVE: &[u8] = include_bytes!("../../assets/woodland/Move.mp3");
const WOODLAND_CAPTURE: &[u8] = include_bytes!("../../assets/woodland/Capture.mp3");
const WOODLAND_CHECK: &[u8] = include_bytes!("../../assets/woodland/Check.mp3");

/// Returns the embedded clip for a collection and sound kind when one is bundled.
pub(super) fn clip(collection: SoundCollection, sound: Sound) -> Option<&'static [u8]> {
    match collection {
        SoundCollection::Futuristic => match sound {
            Sound::Move => Some(FUTURISTIC_MOVE),
            Sound::Capture => Some(FUTURISTIC_CAPTURE),
            Sound::Check => Some(FUTURISTIC_CHECK),
            _ => None,
        },
        SoundCollection::Lisp => match sound {
            Sound::Move => Some(LISP_MOVE),
            Sound::Capture => Some(LISP_CAPTURE),
            Sound::Check => Some(LISP_CHECK),
            Sound::Castling => Some(LISP_CASTLES),
            _ => None,
        },
        SoundCollection::Nes => match sound {
            Sound::Move => Some(NES_MOVE),
            Sound::Capture => Some(NES_CAPTURE),
            Sound::Check => Some(NES_CHECK),
            _ => None,
        },
        SoundCollection::Piano => match sound {
            Sound::Move => Some(PIANO_MOVE),
            Sound::Capture => Some(PIANO_CAPTURE),
            Sound::Check => Some(PIANO_CHECK),
            _ => None,
        },
        SoundCollection::Robot => match sound {
            Sound::Move => Some(ROBOT_MOVE),
            Sound::Capture => Some(ROBOT_CAPTURE),
            Sound::Check => Some(ROBOT_CHECK),
            _ => None,
        },
        SoundCollection::Sfx => match sound {
            Sound::Move => Some(SFX_MOVE),
            Sound::Capture => Some(SFX_CAPTURE),
            Sound::Check => Some(SFX_CHECK),
            _ => None,
        },
        SoundCollection::Standard => match sound {
            Sound::Move => Some(STANDARD_MOVE),
            Sound::Capture => Some(STANDARD_CAPTURE),
            _ => None,
        },
        SoundCollection::Woodland => match sound {
            Sound::Move => Some(WOODLAND_MOVE),
            Sound::Capture => Some(WOODLAND_CAPTURE),
            Sound::Check => Some(WOODLAND_CHECK),
            _ => None,
        },
    }
}

/// Picks the preferred clip, falling back when the preferred kind is absent.
pub(super) fn playable(request: &PlayRequest) -> Option<(Sound, &'static [u8])> {
    if let Some(bytes) = clip(request.collection, request.sound) {
        return Some((request.sound, bytes));
    }
    clip(request.collection, request.fallback).map(|bytes| (request.fallback, bytes))
}
