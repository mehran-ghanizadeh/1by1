//! Audio playback abstraction (mirrors IAudioEngine in the C# player).

pub mod buffered;
pub mod eq;
pub mod midi;
pub(crate) mod mp3_sync;
pub mod speed;
pub mod rodio_engine;
pub mod separation;

use std::path::Path;
use std::time::Duration;

pub use rodio_engine::{RodioEngine, probe_duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

pub trait AudioEngine {
    /// Loads and starts playing a local file, replacing anything currently playing.
    fn play(&mut self, path: &Path) -> Result<(), String>;
    fn pause(&mut self);
    fn resume(&mut self);
    fn toggle_pause(&mut self) {
        match self.status() {
            PlaybackStatus::Playing => self.pause(),
            PlaybackStatus::Paused => self.resume(),
            PlaybackStatus::Stopped => {}
        }
    }
    fn stop(&mut self);
    fn seek(&mut self, position: Duration) -> Result<(), String>;

    /// Output gain, 0.0..=1.0 (already includes mute).
    fn set_volume(&mut self, gain: f32);

    fn position(&self) -> Duration;
    fn duration(&self) -> Option<Duration>;
    fn status(&self) -> PlaybackStatus;

    /// Returns true exactly once when the current track reached its natural end.
    fn take_finished(&mut self) -> bool;

    /// Reads a file's length for the list/status (call off the UI thread).
    #[allow(dead_code)] // kept for symmetry with IAudioEngine; the UI probes via the free function
    fn probe_duration(&self, path: &Path) -> Option<Duration>;

    /// Sets the SoundFont selection used for MIDI playback.
    fn set_soundfont(&mut self, _selection: &str) {}

    /// Turns the equalizer on or off (live, without restarting the track).
    fn set_eq_enabled(&mut self, _enabled: bool) {}
    /// Sets the 10 EQ band gains in dB (live).
    fn set_eq_gains(&mut self, _gains: &[f32; eq::BAND_COUNT]) {}
    /// Sets playback speed (tempo, pitch preserved), 0.2..=5.0 (live).
    fn set_speed(&mut self, _speed: f32) {}
    /// Sets the pitch shift in semitones, -10..=10 (live).
    fn set_pitch(&mut self, _semitones: f32) {}
}

/// An engine that does nothing, used when no audio output device is available.
#[derive(Default)]
pub struct NullEngine;

impl AudioEngine for NullEngine {
    fn play(&mut self, _path: &Path) -> Result<(), String> {
        Err("no audio output device".into())
    }
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn stop(&mut self) {}
    fn seek(&mut self, _position: Duration) -> Result<(), String> {
        Ok(())
    }
    fn set_volume(&mut self, _gain: f32) {}
    fn position(&self) -> Duration {
        Duration::ZERO
    }
    fn duration(&self) -> Option<Duration> {
        None
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::Stopped
    }
    fn take_finished(&mut self) -> bool {
        false
    }
    #[allow(dead_code)] // kept for symmetry with IAudioEngine; the UI probes via the free function
    fn probe_duration(&self, path: &Path) -> Option<Duration> {
        rodio_engine::probe_duration(path)
    }
}
pub mod tags;

#[cfg(target_os = "windows")]
pub(crate) mod mf_decoder;
