use std::num::NonZeroU16;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use kingfisher_app::play_sound::port::{PlayRequest, SoundPlayer};
use kingfisher_app::play_sound::{Sound, SoundCollection, Volume};
use rodio::mixer::mixer;

use super::AudioUnavailable;
use super::play_samples::{AudioSink, MixerOutput};
use super::select_sound::{clip, playable};
use super::{DecodedAudio, decode_mp3};
use super::{Mailbox, SoundOutput, cached_audio, handle_request};

fn request(sound: Sound, fallback: Sound, volume: f32) -> PlayRequest {
    request_in(SoundCollection::Standard, sound, fallback, volume)
}

fn request_in(
    collection: SoundCollection,
    sound: Sound,
    fallback: Sound,
    volume: f32,
) -> PlayRequest {
    PlayRequest {
        collection,
        sound,
        fallback,
        volume: Volume::new(volume),
    }
}

fn sample_rate() -> NonZeroU32 {
    NonZeroU32::new(44_100).unwrap()
}

fn channels() -> NonZeroU16 {
    NonZeroU16::new(1).unwrap()
}

#[test]
fn clips_cover_every_collection_and_its_bundled_kinds() {
    for collection in SoundCollection::ALL {
        assert!(clip(collection, Sound::Move).is_some(), "{collection:?}");
        assert!(clip(collection, Sound::Capture).is_some(), "{collection:?}");
    }
    for collection in [
        SoundCollection::Futuristic,
        SoundCollection::Lisp,
        SoundCollection::Nes,
        SoundCollection::Piano,
        SoundCollection::Robot,
        SoundCollection::Sfx,
        SoundCollection::Woodland,
    ] {
        assert!(clip(collection, Sound::Check).is_some(), "{collection:?}");
    }
    assert!(clip(SoundCollection::Standard, Sound::Check).is_none());
    assert!(clip(SoundCollection::Lisp, Sound::Castling).is_some());
    assert!(clip(SoundCollection::Piano, Sound::Castling).is_none());
    for sound in [
        Sound::Promotion,
        Sound::GameStart,
        Sound::GameEnd,
        Sound::LowClock,
    ] {
        assert!(clip(SoundCollection::Standard, sound).is_none(), "{sound:?}");
    }
}

#[test]
fn playable_uses_preferred_clip_when_available() {
    let move_request = request(Sound::Move, Sound::Capture, 0.5);
    let (sound, bytes) = playable(&move_request).unwrap();
    assert_eq!(sound, Sound::Move);
    assert_eq!(bytes, clip(SoundCollection::Standard, Sound::Move).unwrap());
    let capture_request = request(Sound::Capture, Sound::Move, 0.5);
    let (sound, bytes) = playable(&capture_request).unwrap();
    assert_eq!(sound, Sound::Capture);
    assert_eq!(
        bytes,
        clip(SoundCollection::Standard, Sound::Capture).unwrap()
    );
}

#[test]
fn playable_falls_back_to_available_clip() {
    let check_move = request(Sound::Check, Sound::Move, 0.5);
    assert_eq!(
        playable(&check_move).map(|(sound, _)| sound),
        Some(Sound::Move)
    );
    let check_capture = request(Sound::Check, Sound::Capture, 0.5);
    assert_eq!(
        playable(&check_capture).map(|(sound, _)| sound),
        Some(Sound::Capture)
    );
    let standard_check = request_in(SoundCollection::Piano, Sound::Check, Sound::Move, 0.5);
    assert_eq!(
        playable(&standard_check).map(|(sound, _)| sound),
        Some(Sound::Check)
    );
    let unavailable = request_in(
        SoundCollection::Standard,
        Sound::GameEnd,
        Sound::LowClock,
        0.5,
    );
    assert!(playable(&unavailable).is_none());
}

#[test]
fn bundled_mp3_files_decode_to_samples() {
    for collection in SoundCollection::ALL {
        for sound in [
            Sound::Move,
            Sound::Capture,
            Sound::Check,
            Sound::Castling,
        ] {
            let Some(bytes) = clip(collection, sound) else {
                continue;
            };
            let audio = decode_mp3(bytes).unwrap();
            assert!(!audio.samples.is_empty(), "{collection:?} {sound:?}");
            assert!(audio.channels.get() > 0);
            assert!(audio.sample_rate.get() > 0);
        }
    }
}

#[test]
fn invalid_mp3_bytes_do_not_decode() {
    assert!(decode_mp3(b"not an mp3").is_none());
    let mut cache = std::collections::HashMap::new();
    assert!(
        cached_audio(
            &mut cache,
            SoundCollection::Standard,
            Sound::Move,
            b"not an mp3"
        )
        .is_none()
    );
    assert!(cache.is_empty());
}

#[test]
fn worker_request_handler_skips_unavailable_sounds() {
    let (seen_tx, seen_rx) = mpsc::channel();
    let mut sink = FakeSink { seen: seen_tx };
    let mut cache = std::collections::HashMap::new();
    handle_request(
        &mut sink,
        &mut cache,
        &request(Sound::LowClock, Sound::GameEnd, 0.5),
    );
    assert!(seen_rx.try_recv().is_err());
    assert!(cache.is_empty());
    handle_request(
        &mut sink,
        &mut cache,
        &request(Sound::Capture, Sound::Move, 0.5),
    );
    let (sound, volume, _) = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(sound, Sound::Capture);
    assert_eq!(volume, 0.5);
    assert_eq!(cache.len(), 1);
}

#[test]
fn dropping_an_empty_player_closes_its_mailbox() {
    let output = SoundOutput::spawn(|| Err(AudioUnavailable));
    assert!(!output.mailbox.is_closed());
    drop(output);
}

#[test]
fn mixer_output_plays_samples_with_requested_volume() {
    let (mixer, mut source) = mixer(channels(), sample_rate());
    let clip = Arc::new(DecodedAudio {
        samples: Arc::from([0.5f32, -0.5f32]),
        channels: channels(),
        sample_rate: sample_rate(),
    });
    let _boxed = MixerOutput::boxed(mixer.clone(), None);
    let mut output = MixerOutput::new(mixer);
    output.play(Sound::Move, clip, 0.5);
    let samples: Vec<f32> = source.by_ref().take(2).collect();
    assert_eq!(samples.len(), 2);
    assert!((samples[0] - 0.25).abs() < 1e-4, "{samples:?}");
    assert!((samples[1] + 0.25).abs() < 1e-4, "{samples:?}");
}

#[test]
fn opening_output_never_panics_without_a_device() {
    let output = SoundOutput::new();
    drop(output);
    let output = SoundOutput::default();
    drop(output);
}

struct FakeSink {
    seen: mpsc::Sender<(Sound, f32, usize)>,
}

impl AudioSink for FakeSink {
    fn play(&mut self, sound: Sound, clip: Arc<DecodedAudio>, volume: f32) {
        let pointer = Arc::as_ptr(&clip) as usize;
        self.seen.send((sound, volume, pointer)).unwrap();
    }
}

#[test]
fn missing_device_keeps_player_silent() {
    let output = SoundOutput::spawn(|| Err(AudioUnavailable));
    output.play(request(Sound::Move, Sound::Move, 0.5));
    drop(output);
}

#[test]
fn newest_request_replaces_all_pending_requests() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (seen_tx, seen_rx) = mpsc::channel();
    let output = SoundOutput::spawn(move || {
        gate_rx.recv().unwrap();
        Ok(Box::new(FakeSink { seen: seen_tx }) as Box<dyn AudioSink>)
    });
    output.play(request(Sound::Move, Sound::Move, 0.1));
    output.play(request(Sound::Check, Sound::Move, 0.2));
    output.play(request(Sound::Capture, Sound::Capture, 0.3));
    gate_tx.send(()).unwrap();
    let (sound, volume, _) = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(sound, Sound::Capture);
    assert_eq!(volume, 0.3);
    drop(output);
    assert!(matches!(
        seen_rx.recv_timeout(Duration::from_secs(1)),
        Err(RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn worker_caches_decoded_clips_and_skips_missing_ones() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (seen_tx, seen_rx) = mpsc::channel();
    let output = SoundOutput::spawn(move || {
        gate_rx.recv().unwrap();
        Ok(Box::new(FakeSink { seen: seen_tx }) as Box<dyn AudioSink>)
    });
    output.play(request(Sound::Move, Sound::Move, 0.4));
    gate_tx.send(()).unwrap();
    let first = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    output.play(request(Sound::Check, Sound::Move, 0.6));
    let second = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(second.0, Sound::Move);
    assert_eq!(second.2, first.2);
    assert_eq!(second.1, 0.6);
    output.play(request(Sound::Capture, Sound::Capture, 0.2));
    let third = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(third.0, Sound::Capture);
    assert_ne!(third.2, first.2);
    output.play(request(Sound::GameEnd, Sound::LowClock, 0.2));
    output.play(request(Sound::Move, Sound::Move, 0.8));
    let last = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(last.1, 0.8);
    drop(output);
}

#[test]
fn worker_keeps_collection_clips_apart() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (seen_tx, seen_rx) = mpsc::channel();
    let output = SoundOutput::spawn(move || {
        gate_rx.recv().unwrap();
        Ok(Box::new(FakeSink { seen: seen_tx }) as Box<dyn AudioSink>)
    });
    output.play(request_in(
        SoundCollection::Standard,
        Sound::Move,
        Sound::Move,
        0.5,
    ));
    gate_tx.send(()).unwrap();
    let first = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    output.play(request_in(
        SoundCollection::Piano,
        Sound::Move,
        Sound::Move,
        0.5,
    ));
    let second = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_ne!(first.2, second.2);
    output.play(request_in(
        SoundCollection::Piano,
        Sound::Capture,
        Sound::Capture,
        0.5,
    ));
    output.play(request_in(
        SoundCollection::Piano,
        Sound::Check,
        Sound::Move,
        0.5,
    ));
    let check = seen_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(check.0, Sound::Check);
    drop(output);
}

#[test]
fn mailbox_delivers_latest_and_closes() {
    let mailbox = Mailbox::new();
    mailbox.publish(request(Sound::Move, Sound::Move, 0.5));
    assert!(
        mailbox
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .latest
            .is_some()
    );
    assert!(mailbox.wait().is_some());
    assert!(!mailbox.is_closed());
    mailbox.close();
    assert!(mailbox.is_closed());
}

#[test]
fn mailbox_recovers_from_a_poisoned_lock() {
    let mailbox = Arc::new(Mailbox::new());
    let poisoned = Arc::clone(&mailbox);
    let result = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let _guard = poisoned.state.lock().unwrap();
            panic!("poison the mailbox");
        });
        handle.join()
    });
    assert!(result.is_err());
    mailbox.publish(request(Sound::Move, Sound::Move, 0.5));
    assert!(
        mailbox
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .latest
            .is_some()
    );
    assert!(mailbox.wait().is_some());
    assert!(!mailbox.is_closed());
    mailbox.close();
    assert!(mailbox.is_closed());
}
