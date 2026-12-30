//! Rodio mixer sink and thread-owned audio device handling.

use std::sync::Arc;

use rodio::MixerDeviceSink;
use rodio::buffer::SamplesBuffer;
use rodio::mixer::Mixer;
use rodio::source::Source;

use super::DecodedAudio;
use kingfisher_app::play_sound::Sound;

/// Destination that renders one decoded clip without blocking the caller.
pub(super) trait AudioSink: Send {
    fn play(&mut self, sound: Sound, clip: Arc<DecodedAudio>, volume: f32);
}

/// Mixer-backed sink; optionally owns the device keeping the mixer alive.
pub(super) struct MixerOutput {
    mixer: Mixer,
    _device: Option<MixerDeviceSink>,
}

impl MixerOutput {
    pub(super) fn boxed(mixer: Mixer, device: Option<MixerDeviceSink>) -> Box<dyn AudioSink> {
        Box::new(Self {
            mixer,
            _device: device,
        })
    }

    #[cfg(test)]
    pub(super) fn new(mixer: Mixer) -> Self {
        Self {
            mixer,
            _device: None,
        }
    }
}

impl AudioSink for MixerOutput {
    fn play(&mut self, _sound: Sound, clip: Arc<DecodedAudio>, volume: f32) {
        let source = SamplesBuffer::new(clip.channels, clip.sample_rate, clip.samples.to_vec())
            .amplify(volume);
        self.mixer.add(source);
    }
}
