//! 10-band graphic equalizer: cascaded RBJ peaking biquads, the same design as the original
//! EqualizerSampleProvider.cs / EqAudioProcessor.cs (31 Hz..16 kHz, Q 0.8, -12..+12 dB).
//!
//! EqSource wraps any rodio source of f32 samples and reads its settings from a shared
//! EqParams, so moving a band slider, picking a preset or toggling the EQ is heard
//! immediately during playback without restarting the track.

use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, SampleRate};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

pub const BAND_COUNT: usize = 10;
pub const BAND_FREQUENCIES: [f32; BAND_COUNT] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABELS: [&str; BAND_COUNT] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
pub const GAIN_MIN_DB: f32 = -12.0;
pub const GAIN_MAX_DB: f32 = 12.0;
/// Peaking filter Q used by the original.
const Q: f32 = 0.8;

pub fn clamp_gain(db: f32) -> f32 {
    if db.is_finite() { db.clamp(GAIN_MIN_DB, GAIN_MAX_DB) } else { 0.0 }
}

/// (name, band gains in dB). "Flat" is first; any other combination is "Custom".
pub const PRESETS: &[(&str, [f32; BAND_COUNT])] = &[
    ("Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass Boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0]),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0]),
    ("Pop", [-1.0, 1.0, 3.0, 4.0, 3.0, 0.0, -1.0, -1.0, 1.0, 2.0]),
    ("Classical", [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, -1.0, 1.0, 2.0]),
    ("Dance", [5.0, 4.0, 2.0, 0.0, 0.0, -2.0, -2.0, 0.0, 3.0, 4.0]),
];
pub const CUSTOM_PRESET: &str = "Custom";

pub fn preset_gains(name: &str) -> Option<[f32; BAND_COUNT]> {
    PRESETS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, g)| *g)
}

/// Name of the preset matching these gains, or "Custom".
pub fn preset_for_gains(gains: &[f32; BAND_COUNT]) -> &'static str {
    PRESETS
        .iter()
        .find(|(_, g)| g.iter().zip(gains).all(|(a, b)| (a - b).abs() < 0.05))
        .map(|(n, _)| *n)
        .unwrap_or(CUSTOM_PRESET)
}

/// Live EQ settings shared between the UI thread and the audio thread.
#[derive(Debug)]
pub struct EqParams {
    enabled: AtomicBool,
    gains: [AtomicU32; BAND_COUNT],
    /// Incremented whenever enabled/gains change, so the audio thread knows to refresh.
    revision: AtomicU32,
}

impl Default for EqParams {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(true),
            gains: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            revision: AtomicU32::new(1),
        }
    }
}

impl EqParams {
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn gains(&self) -> [f32; BAND_COUNT] {
        std::array::from_fn(|i| f32::from_bits(self.gains[i].load(Ordering::Relaxed)))
    }

    pub fn set_gains(&self, gains: &[f32; BAND_COUNT]) {
        for (slot, g) in self.gains.iter().zip(gains) {
            slot.store(clamp_gain(*g).to_bits(), Ordering::Relaxed);
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    fn revision(&self) -> u32 {
        self.revision.load(Ordering::Acquire)
    }
}

/// Normalized transposed-direct-form-II biquad.
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    const IDENTITY: Biquad = Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// RBJ peaking EQ. A 0 dB band, or a band at/above Nyquist, becomes a pass-through.
    fn peaking(freq: f32, sample_rate: f32, gain_db: f32, q: f32) -> Biquad {
        if freq >= sample_rate * 0.5 * 0.95 || gain_db == 0.0 {
            return Biquad::IDENTITY;
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / sample_rate;
        let (sw, cw) = w0.sin_cos();
        let alpha = sw / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cw) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, c: &Biquad, x: f32) -> f32 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        // Flush decaying states to zero: subnormal floats are very slow on some x86 paths.
        if self.z1.abs() < 1.0e-20 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1.0e-20 {
            self.z2 = 0.0;
        }
        y
    }
}

/// Applies the shared EQ settings to an inner source. Filter state is kept per band and
/// channel and survives coefficient changes, so live gain changes don't click.
pub struct EqSource<S> {
    inner: S,
    params: Arc<EqParams>,
    seen_revision: u32,
    active: bool,
    coeffs: [Biquad; BAND_COUNT],
    /// [channel][band]
    states: Vec<[BiquadState; BAND_COUNT]>,
    channels: usize,
    sample_rate: u32,
    channel_index: usize,
}

impl<S: Source<Item = f32>> EqSource<S> {
    pub fn new(inner: S, params: Arc<EqParams>) -> Self {
        let channels = inner.channels().get() as usize;
        let mut src = Self {
            inner,
            params,
            seen_revision: 0,
            active: false,
            coeffs: [Biquad::IDENTITY; BAND_COUNT],
            states: vec![[BiquadState::default(); BAND_COUNT]; channels],
            channels,
            sample_rate: 0,
            channel_index: 0,
        };
        src.sample_rate = src.inner.sample_rate().get();
        src.refresh(true);
        src
    }

    fn refresh(&mut self, force: bool) {
        let revision = self.params.revision();
        let channels = self.inner.channels().get() as usize;
        let rate = self.inner.sample_rate().get();
        let format_changed = channels != self.channels || rate != self.sample_rate;
        if !force && revision == self.seen_revision && !format_changed {
            return;
        }
        self.seen_revision = revision;
        if channels != self.channels {
            self.channels = channels;
            self.states = vec![[BiquadState::default(); BAND_COUNT]; channels];
            self.channel_index %= channels.max(1);
        }
        self.sample_rate = rate;
        let gains = self.params.gains();
        self.active = self.params.enabled() && gains.iter().any(|g| *g != 0.0);
        for (b, c) in self.coeffs.iter_mut().enumerate() {
            *c = Biquad::peaking(BAND_FREQUENCIES[b], rate as f32, clamp_gain(gains[b]), Q);
        }
    }
}

impl<S: Source<Item = f32>> Iterator for EqSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let x = self.inner.next()?;
        if self.channel_index == 0 {
            self.refresh(false);
        }
        let ch = self.channel_index;
        self.channel_index = (self.channel_index + 1) % self.channels.max(1);
        if !self.active {
            return Some(x);
        }
        let mut y = x;
        if let Some(state) = self.states.get_mut(ch) {
            for b in 0..BAND_COUNT {
                y = state[b].process(&self.coeffs[b], y);
            }
        }
        Some(if y.is_finite() { y } else { 0.0 })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source<Item = f32>> Source for EqSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)?;
        for s in &mut self.states {
            *s = [BiquadState::default(); BAND_COUNT];
        }
        self.channel_index = 0;
        self.refresh(true);
        Ok(())
    }
}

/// Steady-state magnitude response (dB) of the cascade at a frequency, for tests.
#[cfg(test)]
fn response_db(gains: &[f32; BAND_COUNT], sample_rate: f32, freq: f32) -> f32 {
    let w = 2.0 * std::f64::consts::PI * freq as f64 / sample_rate as f64;
    let mut mag = 1.0f64;
    for (b, gain) in gains.iter().enumerate() {
        let c = Biquad::peaking(BAND_FREQUENCIES[b], sample_rate, *gain, Q);
        let eval = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = -(c1 * w.sin() + c2 * (2.0 * w).sin());
            (re * re + im * im).sqrt()
        };
        mag *= eval(c.b0 as f64, c.b1 as f64, c.b2 as f64) / eval(1.0, c.a1 as f64, c.a2 as f64);
    }
    (20.0 * mag.log10()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::num::{NonZeroU16, NonZeroU32};

    const RATE: u32 = 44_100;

    fn sine(freq: f32, seconds: f32, channels: u16) -> Vec<f32> {
        let frames = (RATE as f32 * seconds) as usize;
        let mut v = Vec::with_capacity(frames * channels as usize);
        for i in 0..frames {
            let s = (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * 0.25;
            for _ in 0..channels {
                v.push(s);
            }
        }
        v
    }

    fn source(samples: Vec<f32>, channels: u16) -> SamplesBuffer {
        SamplesBuffer::new(NonZeroU16::new(channels).unwrap(), NonZeroU32::new(RATE).unwrap(), samples)
    }

    /// RMS of the second half (lets filters settle).
    fn rms_tail(samples: &[f32]) -> f32 {
        let tail = &samples[samples.len() / 2..];
        (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
    }

    fn render(input: Vec<f32>, channels: u16, params: Arc<EqParams>) -> Vec<f32> {
        EqSource::new(source(input, channels), params).collect()
    }

    #[test]
    fn flat_eq_is_passthrough() {
        let input = sine(1000.0, 0.5, 2);
        let out = render(input.clone(), 2, Arc::new(EqParams::default()));
        assert_eq!(out.len(), input.len());
        for (a, b) in input.iter().zip(&out) {
            assert!((a - b).abs() < 1e-7, "{a} vs {b}");
        }
        assert!(response_db(&[0.0; BAND_COUNT], RATE as f32, 440.0).abs() < 1e-4);
    }

    #[test]
    fn boost_and_cut_change_level_at_band_centre() {
        let input = sine(1000.0, 1.0, 2);
        let dry = rms_tail(&input);

        let mut boost = [0.0; BAND_COUNT];
        boost[5] = 12.0; // 1 kHz
        let p = Arc::new(EqParams::default());
        p.set_gains(&boost);
        let loud = rms_tail(&render(input.clone(), 2, p));
        let boost_db = 20.0 * (loud / dry).log10();
        assert!((boost_db - 12.0).abs() < 0.6, "boost {boost_db} dB");

        let mut cut = [0.0; BAND_COUNT];
        cut[5] = -12.0;
        let p = Arc::new(EqParams::default());
        p.set_gains(&cut);
        let quiet = rms_tail(&render(input.clone(), 2, p));
        let cut_db = 20.0 * (quiet / dry).log10();
        assert!((cut_db + 12.0).abs() < 0.6, "cut {cut_db} dB");

        // A distant band leaves 1 kHz nearly untouched.
        let mut bass = [0.0; BAND_COUNT];
        bass[0] = 12.0;
        assert!(response_db(&bass, RATE as f32, 1000.0).abs() < 1.0);
        assert!((response_db(&bass, RATE as f32, 31.0) - 12.0).abs() < 0.5);
        // Bands above Nyquist (16 kHz at 22.05 kHz) don't blow up.
        let mut top = [0.0; BAND_COUNT];
        top[9] = 12.0;
        assert!(response_db(&top, 22_050.0, 1000.0).is_finite());
    }

    #[test]
    fn disabled_eq_is_passthrough_even_with_gains() {
        let input = sine(1000.0, 0.5, 1);
        let p = Arc::new(EqParams::default());
        p.set_gains(&[12.0; BAND_COUNT]);
        p.set_enabled(false);
        let out = render(input.clone(), 1, p);
        assert_eq!(out, input);
    }

    #[test]
    fn live_gain_updates_apply_mid_stream() {
        let input = sine(1000.0, 2.0, 2);
        let p = Arc::new(EqParams::default());
        let mut eq = EqSource::new(source(input.clone(), 2), p.clone());
        let half = input.len() / 2;
        let first: Vec<f32> = (&mut eq).take(half).collect();
        assert_eq!(first, input[..half]);

        // Boost while "playing".
        let mut boost = [0.0; BAND_COUNT];
        boost[5] = 12.0;
        p.set_gains(&boost);
        let second: Vec<f32> = (&mut eq).collect();
        let dry_rms = rms_tail(&input[half..]);
        let wet_rms = rms_tail(&second);
        let db = 20.0 * (wet_rms / dry_rms).log10();
        assert!((db - 12.0).abs() < 0.8, "live boost {db} dB");

        // Disable again live: back to dry.
        let mut eq = EqSource::new(source(input.clone(), 2), p.clone());
        let _: Vec<f32> = (&mut eq).take(half).collect();
        p.set_enabled(false);
        let rest: Vec<f32> = (&mut eq).collect();
        assert_eq!(rest, input[half..]);
    }

    #[test]
    fn seek_is_forwarded_and_output_stays_finite() {
        let input = sine(250.0, 1.0, 2);
        let p = Arc::new(EqParams::default());
        p.set_gains(&[6.0; BAND_COUNT]);
        let mut eq = EqSource::new(source(input.clone(), 2), p);
        eq.try_seek(Duration::from_millis(500)).expect("seek");
        let rest: Vec<f32> = (&mut eq).collect();
        let expected = input.len() - RATE as usize / 2 * 2;
        assert!((rest.len() as isize - expected as isize).abs() <= 4, "{} vs {expected}", rest.len());
        assert!(rest.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn presets_are_defined_within_range_and_detected() {
        assert_eq!(PRESETS[0].0, "Flat");
        for (name, gains) in PRESETS {
            assert!(gains.iter().all(|g| (GAIN_MIN_DB..=GAIN_MAX_DB).contains(g)), "{name}");
            assert_eq!(preset_for_gains(gains), *name);
            assert_eq!(preset_gains(name), Some(*gains));
        }
        assert_eq!(preset_gains("bass boost"), preset_gains("Bass Boost"));
        assert!(preset_gains("Nope").is_none());
        let mut custom = [0.0; BAND_COUNT];
        custom[3] = 1.5;
        assert_eq!(preset_for_gains(&custom), CUSTOM_PRESET);
        assert_eq!(clamp_gain(40.0), 12.0);
        assert_eq!(clamp_gain(-40.0), -12.0);
        assert_eq!(clamp_gain(f32::NAN), 0.0);
    }
}
