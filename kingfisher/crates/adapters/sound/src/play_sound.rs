//! Audio output on a dedicated worker thread with newest-sound-wins delivery.

mod play_samples;
mod select_sound;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use kingfisher_app::play_sound::{Sound, SoundCollection};
use kingfisher_app::play_sound::port::{PlayRequest, SoundPlayer};

use play_samples::{AudioSink, MixerOutput};
use rodio::DeviceSinkBuilder;
use rodio::source::Source;
use rodio::{ChannelCount, Decoder, SampleRate};
use select_sound::playable;
use std::io::Cursor;

/// The default output device could not be opened; playback stays silent.
#[derive(Debug)]
pub(super) struct AudioUnavailable;

/// Opens the default audio device; failure is reported only to the worker.
fn open_output() -> Result<Box<dyn AudioSink>, AudioUnavailable> {
    let device = DeviceSinkBuilder::open_default_sink().map_err(|_| AudioUnavailable)?;
    Ok(MixerOutput::boxed(device.mixer().clone(), Some(device)))
}

/// Decoded PCM samples ready for a rodio source.
#[derive(Debug)]
pub(super) struct DecodedAudio {
    pub(super) samples: std::sync::Arc<[f32]>,
    pub(super) channels: ChannelCount,
    pub(super) sample_rate: SampleRate,
}

/// Decodes a complete MP3 byte slice without opening an audio device.
pub(super) fn decode_mp3(bytes: &'static [u8]) -> Option<DecodedAudio> {
    let decoder = Decoder::new_mp3(Cursor::new(bytes)).ok()?;
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    let samples: std::sync::Arc<[f32]> = decoder.collect::<Vec<_>>().into();
    (!samples.is_empty()).then_some(DecodedAudio {
        samples,
        channels,
        sample_rate,
    })
}

fn recover_poison<T>(poisoned: PoisonError<T>) -> T {
    poisoned.into_inner()
}

struct MailboxState {
    latest: Option<PlayRequest>,
    closed: bool,
}

/// Latest-request mailbox; a newer request replaces an older pending one.
struct Mailbox {
    state: Mutex<MailboxState>,
    ready: Condvar,
}

impl Mailbox {
    fn new() -> Self {
        Self {
            state: Mutex::new(MailboxState {
                latest: None,
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    fn publish(&self, request: PlayRequest) {
        let mut state = self.state.lock().unwrap_or_else(recover_poison);
        state.latest = Some(request);
        self.ready.notify_one();
    }

    fn wait(&self) -> Option<PlayRequest> {
        let mut state = self.state.lock().unwrap_or_else(recover_poison);
        loop {
            if let Some(request) = state.latest.take() {
                return Some(request);
            }
            if state.closed {
                return None;
            }
            state = self.ready.wait(state).unwrap_or_else(recover_poison);
        }
    }

    fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(recover_poison);
        state.closed = true;
        self.ready.notify_all();
    }

    #[cfg(test)]
    fn is_closed(&self) -> bool {
        self.state.lock().unwrap_or_else(recover_poison).closed
    }
}

/// Threaded sound player; playback never blocks the caller or reports device errors.
pub struct SoundOutput {
    mailbox: Arc<Mailbox>,
}

impl SoundOutput {
    /// Starts the audio worker with the default audio device.
    pub fn new() -> Self {
        Self::spawn(open_output)
    }

    fn spawn(
        opener: impl FnOnce() -> Result<Box<dyn AudioSink>, AudioUnavailable> + Send + 'static,
    ) -> Self {
        let mailbox = Arc::new(Mailbox::new());
        let worker_mailbox = Arc::clone(&mailbox);
        let _worker = std::thread::Builder::new()
            .name("kingfisher-sound".to_owned())
            .spawn(move || run_worker(&worker_mailbox, opener))
            .ok();
        Self { mailbox }
    }
}

impl Default for SoundOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SoundOutput {
    fn drop(&mut self) {
        self.mailbox.close();
    }
}

impl SoundPlayer for SoundOutput {
    fn play(&self, request: PlayRequest) {
        self.mailbox.publish(request);
    }
}

fn run_worker(
    mailbox: &Mailbox,
    opener: impl FnOnce() -> Result<Box<dyn AudioSink>, AudioUnavailable>,
) {
    let Ok(mut sink) = opener() else {
        return;
    };
    let mut cache: HashMap<(SoundCollection, Sound), Arc<DecodedAudio>> = HashMap::new();
    while let Some(request) = mailbox.wait() {
        handle_request(sink.as_mut(), &mut cache, &request);
    }
}

fn handle_request(
    sink: &mut dyn AudioSink,
    cache: &mut HashMap<(SoundCollection, Sound), Arc<DecodedAudio>>,
    request: &PlayRequest,
) {
    if let Some((sound, audio)) = resolve_audio(cache, request) {
        sink.play(sound, audio, request.volume.value());
    }
}

fn resolve_audio(
    cache: &mut HashMap<(SoundCollection, Sound), Arc<DecodedAudio>>,
    request: &PlayRequest,
) -> Option<(Sound, Arc<DecodedAudio>)> {
    let (sound, bytes) = playable(request)?;
    Some((
        sound,
        cached_audio(cache, request.collection, sound, bytes)?,
    ))
}

fn cached_audio(
    cache: &mut HashMap<(SoundCollection, Sound), Arc<DecodedAudio>>,
    collection: SoundCollection,
    sound: Sound,
    bytes: &'static [u8],
) -> Option<Arc<DecodedAudio>> {
    if let Some(audio) = cache.get(&(collection, sound)) {
        return Some(Arc::clone(audio));
    }
    let audio = Arc::new(decode_mp3(bytes)?);
    cache.insert((collection, sound), Arc::clone(&audio));
    Some(audio)
}
