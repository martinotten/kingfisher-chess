//! Decoding embedded MP3 bytes into shared PCM samples.

use std::io::Cursor;
use std::sync::Arc;

use rodio::source::Source;
use rodio::{ChannelCount, Decoder, SampleRate};

/// Decoded PCM samples ready for a rodio source.
#[derive(Debug)]
pub(super) struct DecodedAudio {
    pub(super) samples: Arc<[f32]>,
    pub(super) channels: ChannelCount,
    pub(super) sample_rate: SampleRate,
}

/// Decodes a complete MP3 byte slice without opening an audio device.
pub(super) fn decode_mp3(bytes: &'static [u8]) -> Option<DecodedAudio> {
    let decoder = Decoder::new_mp3(Cursor::new(bytes)).ok()?;
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    let samples: Arc<[f32]> = decoder.collect::<Vec<_>>().into();
    (!samples.is_empty()).then_some(DecodedAudio {
        samples,
        channels,
        sample_rate,
    })
}
