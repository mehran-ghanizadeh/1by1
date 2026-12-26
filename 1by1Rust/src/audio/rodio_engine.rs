//! rodio (cpal + symphonia) playback backend.

use super::buffered::BufferedSource;
use super::eq::{EqParams, EqSource};
use super::midi;
use super::speed::{SpeedPitchParams, SpeedPitchSource};
use std::sync::Arc;
use super::{AudioEngine, PlaybackStatus};
use rodio::Source;
use rodio::decoder::DecoderBuilder;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct RodioEngine {
    // The sink must outlive the player.
    _sink: rodio::MixerDeviceSink,
    player: rodio::Player,
    status: PlaybackStatus,
    duration: Option<Duration>,
    gain: f32,
    /// Stored SoundFont selection ("" = default). Resolved when a MIDI file is played.
    soundfont: String,
    /// Path of the current track, so a SoundFont change can restart a playing MIDI file.
    current: Option<PathBuf>,
    /// Live EQ / speed / pitch settings shared with the sources on the audio thread.
    eq: Arc<EqParams>,
    tempo: Arc<SpeedPitchParams>,
}


/// Preferred OS output buffer sizes (in frames) tried in order before falling back to the
/// device default. 4096 frames is ~85 ms at 48 kHz (~93 ms at 44.1 kHz): still snappy for
/// play/pause/seek/EQ while giving ~4-8x more scheduling headroom than WASAPI's ~10 ms default
/// when overall CPU usage spikes.
const PREFERRED_OUTPUT_BUFFER_FRAMES: [u32; 2] = [4096, 2048];

fn open_resilient_sink() -> Result<rodio::MixerDeviceSink, String> {
    for frames in PREFERRED_OUTPUT_BUFFER_FRAMES {
        if let Ok(builder) = rodio::DeviceSinkBuilder::from_default_device() {
            if let Ok(sink) = builder.with_buffer_size(rodio::cpal::BufferSize::Fixed(frames)).open_stream() {
                return Ok(sink);
            }
        }
    }
    rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())
}

impl RodioEngine {
    pub fn new() -> Result<Self, String> {
        let mut sink = open_resilient_sink()?;
        sink.log_on_drop(false);
        let player = rodio::Player::connect_new(sink.mixer());
        Ok(Self {
            _sink: sink,
            player,
            status: PlaybackStatus::Stopped,
            duration: None,
            gain: 1.0,
            soundfont: String::new(),
            current: None,
            eq: Arc::new(EqParams::default()),
            tempo: Arc::new(SpeedPitchParams::default()),
        })
    }

    fn start<S>(&mut self, source: S, duration: Option<Duration>, path: &Path)
    where
        S: Source<Item = f32> + Send + 'static,
    {
        self.player.stop();
        self.player = rodio::Player::connect_new(self._sink.mixer());
        self.player.set_volume(self.gain);
        // reader / MIDI synth -> read-ahead buffer (background thread) -> speed & pitch -> EQ
        // -> volume (player). Decoding stays off the real-time callback, while speed, pitch
        // and EQ run after the buffer so slider changes are heard immediately instead of
        // after the buffered audio (up to ~2 s).
        let buffered = BufferedSource::new(source);
        let gap = buffered.gap_flag();
        let staged = SpeedPitchSource::new(buffered, self.tempo.clone()).with_gap_flag(gap);
        self.player.append(EqSource::new(staged, self.eq.clone()));
        self.player.play();
        self.duration = duration;
        self.status = PlaybackStatus::Playing;
        self.current = Some(path.to_path_buf());
    }

    fn midi_source(&self, path: &Path) -> Result<midi::MidiSource, String> {
        let fonts = midi::discover(&self.soundfont);
        let Some(sf_path) = midi::resolve_selection(&self.soundfont, &fonts) else {
            return Err(midi::missing_soundfont_message());
        };
        let sf = midi::load_soundfont(&sf_path)?;
        midi::MidiSource::from_file(sf, path)
    }
}

impl RodioEngine {
    fn apply_soundfont(&mut self, selection: &str) {
        if self.soundfont == selection {
            return;
        }
        self.soundfont = selection.to_string();
        // Live swap for a MIDI file that is playing or paused: restart it on the new font
        // at the same position (as MidiWaveStream.SwitchSoundFont does in the original).
        let Some(path) = self.current.clone() else { return };
        if self.status == PlaybackStatus::Stopped || !crate::source::is_midi_file(&path) {
            return;
        }
        let pos = self.tempo.position();
        let paused = self.status == PlaybackStatus::Paused;
        if let Ok(src) = self.midi_source(&path) {
            let duration = src.total_duration();
            self.start(src, duration, &path);
            if !pos.is_zero() {
                let _ = self.player.try_seek(pos);
            }
            if paused {
                self.player.pause();
                self.status = PlaybackStatus::Paused;
            }
        }
    }
}


fn build_decoder(
    src: super::mp3_sync::OffsetFile,
    len: u64,
    hint: Option<&str>,
) -> Result<rodio::Decoder<super::mp3_sync::OffsetFile>, rodio::decoder::DecoderError> {
    let mut builder = DecoderBuilder::new().with_data(src).with_byte_len(len).with_seekable(true);
    if let Some(h) = hint {
        builder = builder.with_hint(h);
    }
    builder.build()
}

pub(crate) fn open_decoder(path: &Path) -> Result<rodio::Decoder<super::mp3_sync::OffsetFile>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        return Err("file is empty (0 bytes)".into());
    }
    let hint = path.extension().and_then(|e| e.to_str()).map(|ext| {
        let ext = ext.to_lowercase();
        // .fla is FLAC with a short extension; symphonia only knows "flac".
        if ext == "fla" { "flac".to_string() } else { ext }
    });
    let err = match build_decoder(super::mp3_sync::OffsetFile::full(file, len), len, hint.as_deref()) {
        Ok(d) => return Ok(d),
        Err(e) => e,
    };
    // VLC-style fallback: MP3s with stray bytes between the ID3v2 tag and the first MPEG frame,
    // and MP3s whose ID3v2 tag Symphonia's own parser rejects (retry from the first MPEG frame
    // at or right after the end of the tag; tags are read separately with lofty).
    if super::mp3_sync::is_mp3_path(path) {
        if let Ok(mut scan) = File::open(path) {
            if let Some(off) = super::mp3_sync::find_mp3_fallback_offset(&mut scan, len) {
                drop(scan);
                if let Ok(f) = File::open(path) {
                    if let Ok(d) = build_decoder(super::mp3_sync::OffsetFile::slice(f, off, len), len - off, Some("mp3")) {
                        return Ok(d);
                    }
                }
            }
        }
    }
    Err(format!("unsupported or corrupt audio ({err})"))
}

/// Reads a file's duration without an output device.
pub fn probe_duration(path: &Path) -> Option<Duration> {
    if crate::source::is_midi_file(path) {
        return midi::probe_midi_duration(path);
    }
    open_decoder(path).ok().and_then(|d| d.total_duration())
}

impl AudioEngine for RodioEngine {
    fn play(&mut self, path: &Path) -> Result<(), String> {
        if crate::source::is_midi_file(path) {
            let source = self.midi_source(path)?;
            let duration = source.total_duration();
            self.start(source, duration, path);
            return Ok(());
        }
        let decoder = open_decoder(path)?;
        let duration = decoder.total_duration();
        self.start(decoder, duration, path);
        Ok(())
    }

    fn pause(&mut self) {
        if self.status == PlaybackStatus::Playing {
            self.player.pause();
            self.status = PlaybackStatus::Paused;
        }
    }

    fn resume(&mut self) {
        if self.status == PlaybackStatus::Paused {
            self.player.play();
            self.status = PlaybackStatus::Playing;
        }
    }

    fn stop(&mut self) {
        self.player.stop();
        self.status = PlaybackStatus::Stopped;
        self.duration = None;
        self.current = None;
    }

    fn seek(&mut self, position: Duration) -> Result<(), String> {
        if self.status == PlaybackStatus::Stopped {
            return Ok(());
        }
        let position = match self.duration {
            Some(d) if position > d => d,
            _ => position,
        };
        self.player.try_seek(position).map_err(|e| e.to_string())
    }

    fn set_volume(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
        self.player.set_volume(self.gain);
    }


    fn duration(&self) -> Option<Duration> {
        self.duration
    }

    fn status(&self) -> PlaybackStatus {
        self.status
    }

    fn take_finished(&mut self) -> bool {
        if self.status != PlaybackStatus::Stopped && self.player.empty() {
            self.status = PlaybackStatus::Stopped;
            self.duration = None;
            return true;
        }
        false
    }

    fn probe_duration(&self, path: &Path) -> Option<Duration> {
        probe_duration(path)
    }

    fn set_soundfont(&mut self, selection: &str) {
        self.apply_soundfont(selection);
    }

    fn set_eq_enabled(&mut self, enabled: bool) {
        self.eq.set_enabled(enabled);
    }

    fn set_eq_gains(&mut self, gains: &[f32; super::eq::BAND_COUNT]) {
        self.eq.set_gains(gains);
    }

    fn set_speed(&mut self, speed: f32) {
        self.tempo.set_speed(speed);
    }

    fn set_pitch(&mut self, semitones: f32) {
        self.tempo.set_pitch(semitones);
    }

    fn position(&self) -> Duration {
        if self.status == PlaybackStatus::Stopped {
            Duration::ZERO
        } else {
            // Track position reported by the speed/pitch stage (rodio's own counter
            // measures output time, which differs from track time when speed != 1).
            self.tempo.position()
        }
    }
}
