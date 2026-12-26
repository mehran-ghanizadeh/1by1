//! Playback speed (tempo, pitch preserved) and pitch shift (tempo preserved), like the
//! original SoundTouch stage: speed 0.2x..5x, pitch -10..+10 semitones.
//!
//! Pipeline: inner source -> streaming linear resampler (pitch) -> WSOLA time-stretch (tempo).
//! Raising the pitch by a ratio r resamples by r (shorter, higher); the stretcher then runs at
//! tempo = speed / r so the net duration follows the speed only. At speed 1.0 and 0 st the
//! stage is a bit-exact pass-through.
//!
//! Settings come from a shared SpeedPitchParams so slider changes apply live. The stage also
//! tracks the position in the *track* (not in output time), because rodio's own position
//! counter only sees the samples this stage emits.

use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, SampleRate};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

pub const SPEED_MIN: f32 = 0.2;
pub const SPEED_MAX: f32 = 5.0;
pub const PITCH_MIN: f32 = -10.0;
pub const PITCH_MAX: f32 = 10.0;

pub fn clamp_speed(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v.clamp(SPEED_MIN, SPEED_MAX) } else { 1.0 }
}

pub fn clamp_pitch(v: f32) -> f32 {
    if v.is_finite() { v.clamp(PITCH_MIN, PITCH_MAX).round() } else { 0.0 }
}

/// Live speed/pitch settings plus the track position reported back by the audio thread.
#[derive(Debug)]
pub struct SpeedPitchParams {
    speed: AtomicU32,
    pitch: AtomicU32,
    position_us: AtomicU64,
}

impl Default for SpeedPitchParams {
    fn default() -> Self {
        Self {
            speed: AtomicU32::new(1.0f32.to_bits()),
            pitch: AtomicU32::new(0.0f32.to_bits()),
            position_us: AtomicU64::new(0),
        }
    }
}

impl SpeedPitchParams {
    pub fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Relaxed))
    }
    pub fn set_speed(&self, v: f32) {
        self.speed.store(clamp_speed(v).to_bits(), Ordering::Relaxed);
    }
    pub fn pitch(&self) -> f32 {
        f32::from_bits(self.pitch.load(Ordering::Relaxed))
    }
    pub fn set_pitch(&self, v: f32) {
        self.pitch.store(clamp_pitch(v).to_bits(), Ordering::Relaxed);
    }
    /// Position in the current track, as heard.
    pub fn position(&self) -> Duration {
        Duration::from_micros(self.position_us.load(Ordering::Relaxed))
    }
    pub fn set_position(&self, pos: Duration) {
        self.position_us.store(pos.as_micros() as u64, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- resampler (pitch)

/// Streaming linear-interpolation resampler over interleaved frames. Reading input r times
/// faster raises the pitch by r.
struct Resampler {
    channels: usize,
    buf: Vec<f32>,
    /// Absolute frame index of buf[0].
    base: u64,
    /// Absolute input frame position of the next output frame (fractional).
    pos: f64,
    ended: bool,
}

impl Resampler {
    fn new(channels: usize) -> Self {
        Self { channels, buf: Vec::new(), base: 0, pos: 0.0, ended: false }
    }

    fn reset(&mut self) {
        self.buf.clear();
        self.base = 0;
        self.pos = 0.0;
        self.ended = false;
    }

    fn frames_end(&self) -> u64 {
        self.base + (self.buf.len() / self.channels) as u64
    }

    fn push_frame(&mut self, frame: &[f32]) {
        self.buf.extend_from_slice(frame);
    }

    /// Produces one resampled frame if possible.
    fn pop_frame(&mut self, ratio: f64, out: &mut Vec<f32>) -> bool {
        let i = self.pos.floor();
        let idx = i as u64;
        let frac = (self.pos - i) as f32;
        let avail = self.frames_end();
        if idx < self.base {
            self.pos = self.base as f64;
            return false;
        }
        let have = if frac == 0.0 { idx < avail } else { idx + 1 < avail };
        if !have {
            if !(self.ended && idx < avail) {
                return false;
            }
        }
        let off = (idx - self.base) as usize * self.channels;
        for c in 0..self.channels {
            let a = self.buf[off + c];
            let v = if frac == 0.0 || off + self.channels + c >= self.buf.len() {
                a
            } else {
                a + (self.buf[off + self.channels + c] - a) * frac
            };
            out.push(v);
        }
        self.pos += ratio;
        let keep_from = (self.pos.floor() as u64).min(self.frames_end());
        if keep_from > self.base + 4096 {
            let drop = (keep_from - self.base) as usize * self.channels;
            self.buf.drain(..drop);
            self.base = keep_from;
        }
        true
    }
}

// ---------------------------------------------------------------- WSOLA (tempo)

/// Streaming WSOLA time-stretch: overlap-add Hann-windowed frames at a different spacing,
/// picking the offset whose overlap best continues the previous frame.
struct Wsola {
    channels: usize,
    hop: usize,
    frame: usize,
    search: usize,
    window: Vec<f32>,
    tempo: f32,
    input: Vec<f32>,
    origin: u64,
    primed: bool,
    draining: bool,
    ideal: f64,
    last_src: u64,
    accum: Vec<f32>,
    tail_flushed: bool,
}

impl Wsola {
    fn new(sample_rate: u32, channels: usize) -> Self {
        let hop = ((sample_rate as f32 * 0.020).round() as usize).max(1);
        let search = ((sample_rate as f32 * 0.010).round() as usize).max(1);
        let frame = hop * 2;
        let window = (0..frame)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / frame as f32).cos())
            .collect();
        Self {
            channels,
            hop,
            frame,
            search,
            window,
            tempo: 1.0,
            input: Vec::new(),
            origin: 0,
            primed: false,
            draining: false,
            ideal: 0.0,
            last_src: 0,
            accum: vec![0.0; hop * channels],
            tail_flushed: false,
        }
    }

    fn reset(&mut self) {
        self.input.clear();
        self.origin = 0;
        self.primed = false;
        self.draining = false;
        self.ideal = 0.0;
        self.last_src = 0;
        self.accum.fill(0.0);
        self.tail_flushed = false;
    }

    fn avail_end(&self) -> u64 {
        self.origin + (self.input.len() / self.channels) as u64
    }

    fn analysis_hop(&self) -> f64 {
        self.hop as f64 * self.tempo as f64
    }

    fn at(&self, frame: u64) -> usize {
        (frame - self.origin) as usize * self.channels
    }

    /// Produces one hop of interleaved output into out. Returns samples written; 0 means
    /// "need more input", or finished when draining.
    fn step(&mut self, out: &mut Vec<f32>) -> usize {
        let ch = self.channels;
        let hop = self.hop;
        let frame = self.frame;
        let avail_end = self.avail_end();
        let start_len = out.len();

        if !self.primed {
            if self.origin + frame as u64 > avail_end {
                if self.draining && !self.input.is_empty() {
                    out.extend_from_slice(&self.input);
                    self.input.clear();
                    self.tail_flushed = true;
                    return out.len() - start_len;
                }
                return 0;
            }
            let s = self.at(self.origin);
            for i in 0..hop {
                for c in 0..ch {
                    out.push(self.input[s + i * ch + c] * self.window[i]);
                }
            }
            for i in 0..hop {
                for c in 0..ch {
                    self.accum[i * ch + c] = self.input[s + (hop + i) * ch + c] * self.window[hop + i];
                }
            }
            self.last_src = self.origin;
            self.ideal = self.origin as f64 + self.analysis_hop();
            self.primed = true;
            return hop * ch;
        }

        let base = self.ideal.round() as i64;
        let cmin = self.origin as i64;
        let cmax = avail_end as i64 - frame as i64;
        let target = self.last_src + hop as u64;
        let needed_end = (base + self.search as i64 + frame as i64).max((target + hop as u64) as i64);
        if !self.draining && needed_end > avail_end as i64 {
            return 0;
        }
        if cmax < cmin || target + hop as u64 > avail_end {
            return 0;
        }
        let lo = (base - self.search as i64).max(cmin);
        let hi = (base + self.search as i64).min(cmax);
        if hi < lo {
            return 0;
        }

        let t = self.at(target);
        let target_energy = self.input[t..t + hop * ch].iter().map(|x| x * x).sum::<f32>().sqrt();
        let mut best = lo as u64;
        let mut best_score = f32::NEG_INFINITY;
        for cand in lo..=hi {
            let cs = self.at(cand as u64);
            let mut dot = 0.0f32;
            let mut energy = 0.0f32;
            for i in 0..hop * ch {
                let a = self.input[cs + i];
                dot += a * self.input[t + i];
                energy += a * a;
            }
            let score = dot / (energy.sqrt() * target_energy + 1e-9);
            if score > best_score {
                best_score = score;
                best = cand as u64;
            }
        }

        let s = self.at(best);
        for i in 0..hop {
            for c in 0..ch {
                out.push(self.accum[i * ch + c] + self.input[s + i * ch + c] * self.window[i]);
            }
        }
        for i in 0..hop {
            for c in 0..ch {
                self.accum[i * ch + c] = self.input[s + (hop + i) * ch + c] * self.window[hop + i];
            }
        }
        self.last_src = best;
        self.ideal += self.analysis_hop();
        self.compact();
        hop * ch
    }

    /// Emit the remaining overlap tail at end of stream (once).
    fn flush_tail(&mut self, out: &mut Vec<f32>) {
        if self.primed && !self.tail_flushed {
            out.extend_from_slice(&self.accum);
        }
        self.tail_flushed = true;
    }

    fn compact(&mut self) {
        let next_lo = (self.ideal.round() as i64 - self.search as i64).max(0) as u64;
        let keep_from = self.last_src.min(next_lo).min(self.avail_end());
        if keep_from > self.origin + (1 << 15) {
            let drop = (keep_from - self.origin) as usize * self.channels;
            self.input.drain(..drop);
            self.origin = keep_from;
        }
    }
}

enum FrameRead {
    Frame,
    Gap,
    End,
}

// ---------------------------------------------------------------- Source wrapper

pub struct SpeedPitchSource<S> {
    inner: S,
    params: Arc<SpeedPitchParams>,
    channels: usize,
    sample_rate: u32,
    speed: f32,
    pitch_ratio: f32,
    processing: bool,
    resampler: Resampler,
    wsola: Wsola,
    /// Samples ready to emit, tagged with whether each one starts a frame.
    out: VecDeque<f32>,
    inner_ended: bool,
    flushed: bool,
    /// Track seconds buffered inside the stage but not yet emitted.
    pending_secs: f64,
    /// Track position of the frame currently being emitted.
    position_secs: f64,
    frames_since_report: u32,
    /// Channel index of the next emitted sample.
    channel_index: usize,
    /// Set by an upstream read-ahead buffer while it inserts silence (gaps). Gap frames are
    /// passed through untouched and do not advance the track position.
    gap: Option<Arc<AtomicBool>>,
    /// Whether the frame currently being emitted is gap silence.
    frame_is_gap: bool,
    /// Reused scratch buffers (no allocation per frame on the audio thread).
    frame_buf: Vec<f32>,
    tmp: Vec<f32>,
    scratch: Vec<f32>,
}

impl<S: Source<Item = f32>> SpeedPitchSource<S> {
    pub fn new(inner: S, params: Arc<SpeedPitchParams>) -> Self {
        let channels = inner.channels().get() as usize;
        let sample_rate = inner.sample_rate().get();
        let mut s = Self {
            inner,
            params,
            channels,
            sample_rate,
            speed: 1.0,
            pitch_ratio: 1.0,
            processing: false,
            resampler: Resampler::new(channels),
            wsola: Wsola::new(sample_rate, channels),
            out: VecDeque::new(),
            inner_ended: false,
            flushed: false,
            pending_secs: 0.0,
            position_secs: 0.0,
            frames_since_report: 0,
            channel_index: 0,
            gap: None,
            frame_is_gap: false,
            frame_buf: Vec::with_capacity(8),
            tmp: Vec::with_capacity(8),
            scratch: Vec::new(),
        };
        s.read_params();
        s.params.set_position(Duration::ZERO);
        s
    }

    /// Tells the stage where to read the upstream buffer's gap flag from.
    pub fn with_gap_flag(mut self, gap: Arc<AtomicBool>) -> Self {
        self.gap = Some(gap);
        self
    }

    fn in_gap(&self) -> bool {
        self.gap.as_ref().is_some_and(|g| g.load(Ordering::Relaxed))
    }

    fn read_params(&mut self) {
        let speed = clamp_speed(self.params.speed());
        let ratio = 2f32.powf(clamp_pitch(self.params.pitch()) / 12.0);
        let want = !(speed == 1.0 && ratio == 1.0);
        if want != self.processing {
            // Mode switch: drop the few tens of ms buffered in the stage and continue.
            self.resampler.reset();
            self.wsola.reset();
            self.out.clear();
            self.pending_secs = 0.0;
            self.channel_index = 0;
        }
        self.speed = speed;
        self.pitch_ratio = ratio;
        self.processing = want;
        self.wsola.tempo = speed / ratio;
    }

    fn sync_format(&mut self) {
        let channels = self.inner.channels().get() as usize;
        let rate = self.inner.sample_rate().get();
        if channels != self.channels || rate != self.sample_rate {
            self.channels = channels;
            self.sample_rate = rate;
            self.resampler = Resampler::new(channels);
            self.wsola = Wsola::new(rate, channels);
            self.wsola.tempo = self.speed / self.pitch_ratio;
            self.out.clear();
            self.channel_index = 0;
            self.pending_secs = 0.0;
        }
    }

    /// Reads one interleaved frame from the inner source.
    /// Reads one interleaved frame from the inner source into frame_buf.
    fn read_inner_frame(&mut self) -> bool {
        self.frame_buf.clear();
        for _ in 0..self.channels {
            match self.inner.next() {
                Some(v) => self.frame_buf.push(v),
                None => return false,
            }
        }
        true
    }

    fn pump_resampler(&mut self) {
        let ratio = self.pitch_ratio as f64;
        loop {
            let mut tmp = std::mem::take(&mut self.tmp);
            tmp.clear();
            let ok = self.resampler.pop_frame(ratio, &mut tmp);
            if ok {
                self.wsola.input.extend_from_slice(&tmp);
            }
            self.tmp = tmp;
            if !ok {
                break;
            }
        }
    }

    /// Fills the output queue with processed samples (or marks the stream finished).
    fn fill(&mut self) {
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        let mut guard = 0;
        let mut hit_gap = false;
        while self.out.is_empty() && !self.flushed {
            guard += 1;
            if guard > 1_000_000 {
                self.flushed = true;
                break;
            }
            if !self.inner_ended {
                match self.read_inner_frame_or_gap() {
                    FrameRead::Gap => {
                        // Upstream gap: stop pulling; the gap frame is passed through below.
                        hit_gap = true;
                        break;
                    }
                    FrameRead::Frame => {
                        let f = std::mem::take(&mut self.frame_buf);
                        self.resampler.push_frame(&f);
                        self.frame_buf = f;
                        self.pending_secs += 1.0 / self.sample_rate as f64;
                    }
                    FrameRead::End => {
                        self.inner_ended = true;
                        self.resampler.ended = true;
                    }
                }
            }
            self.pump_resampler();
            if self.inner_ended {
                self.wsola.draining = true;
            }
            scratch.clear();
            let written = self.wsola.step(&mut scratch);
            if written == 0 && self.inner_ended && self.resampler_drained() {
                self.wsola.flush_tail(&mut scratch);
                self.flushed = true;
            }
            self.out.extend(scratch.iter().copied());
        }
        if hit_gap && self.out.is_empty() {
            self.out.extend(std::iter::repeat(0.0).take(self.channels));
            self.frame_is_gap = true;
        }
        self.scratch = scratch;
    }

    fn read_inner_frame_or_gap(&mut self) -> FrameRead {
        if !self.read_inner_frame() {
            return FrameRead::End;
        }
        if self.in_gap() {
            FrameRead::Gap
        } else {
            FrameRead::Frame
        }
    }

    fn resampler_drained(&self) -> bool {
        let idx = self.resampler.pos.floor() as u64;
        idx >= self.resampler.frames_end()
    }

    /// Advances the track clock by one emitted output frame.
    fn frame_emitted(&mut self, processed: bool) {
        let adv = if processed { self.speed as f64 } else { 1.0 } / self.sample_rate as f64;
        if processed {
            self.position_secs += adv.min(self.pending_secs.max(0.0));
            self.pending_secs = (self.pending_secs - adv).max(0.0);
        } else {
            self.position_secs += adv;
        }
        self.frames_since_report += 1;
        if self.frames_since_report >= 256 {
            self.frames_since_report = 0;
            self.params.set_position(Duration::from_secs_f64(self.position_secs.max(0.0)));
        }
    }
}

impl<S: Source<Item = f32>> Iterator for SpeedPitchSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.channel_index == 0 {
            self.frame_is_gap = false;
            if self.out.is_empty() {
                self.read_params();
                self.sync_format();
            }
            if !self.processing && self.out.is_empty() {
                if !self.read_inner_frame() {
                    self.params.set_position(Duration::from_secs_f64(self.position_secs.max(0.0)));
                    return None;
                }
                self.frame_is_gap = self.in_gap();
                let f = std::mem::take(&mut self.frame_buf);
                self.out.extend(f.iter().copied());
                self.frame_buf = f;
            } else if self.processing {
                self.fill();
            }
            if self.out.is_empty() {
                self.params.set_position(Duration::from_secs_f64(self.position_secs.max(0.0)));
                return None;
            }
        }
        let v = self.out.pop_front()?;
        self.channel_index += 1;
        if self.channel_index >= self.channels {
            self.channel_index = 0;
            if !self.frame_is_gap {
                self.frame_emitted(self.processing);
            }
        }
        Some(v)
    }
}

impl<S: Source<Item = f32>> Source for SpeedPitchSource<S> {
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
        self.resampler.reset();
        self.wsola.reset();
        self.wsola.tempo = self.speed / self.pitch_ratio;
        self.out.clear();
        self.inner_ended = false;
        self.flushed = false;
        self.pending_secs = 0.0;
        self.channel_index = 0;
        self.position_secs = pos.as_secs_f64();
        self.params.set_position(pos);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::num::{NonZeroU16, NonZeroU32};

    const RATE: u32 = 44_100;

    fn tone(freq: f32, seconds: f32, channels: u16) -> Vec<f32> {
        let frames = (RATE as f32 * seconds) as usize;
        let mut v = Vec::with_capacity(frames * channels as usize);
        for i in 0..frames {
            let s = (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * 0.5;
            for _ in 0..channels {
                v.push(s);
            }
        }
        v
    }

    fn source(samples: Vec<f32>, channels: u16) -> SamplesBuffer {
        SamplesBuffer::new(NonZeroU16::new(channels).unwrap(), NonZeroU32::new(RATE).unwrap(), samples)
    }

    /// Dominant frequency from upward zero crossings of the left channel, skipping edges.
    fn estimate_freq(samples: &[f32], channels: usize) -> f32 {
        let left: Vec<f32> = samples.iter().step_by(channels).copied().collect();
        let skip = left.len() / 10;
        let body = &left[skip..left.len() - skip];
        let mut crossings = 0;
        for w in body.windows(2) {
            if w[0] <= 0.0 && w[1] > 0.0 {
                crossings += 1;
            }
        }
        crossings as f32 * RATE as f32 / body.len() as f32
    }

    fn run(input: Vec<f32>, channels: u16, speed: f32, pitch: f32) -> (Vec<f32>, Arc<SpeedPitchParams>) {
        let p = Arc::new(SpeedPitchParams::default());
        p.set_speed(speed);
        p.set_pitch(pitch);
        let out = SpeedPitchSource::new(source(input, channels), p.clone()).collect();
        (out, p)
    }

    #[test]
    fn unity_speed_and_pitch_is_bit_exact_passthrough() {
        let input = tone(440.0, 1.0, 2);
        let (out, p) = run(input.clone(), 2, 1.0, 0.0);
        assert_eq!(out, input);
        let pos = p.position().as_secs_f64();
        assert!((pos - 1.0).abs() < 0.02, "position {pos}");
    }

    #[test]
    fn speed_changes_duration_but_not_pitch() {
        let input = tone(440.0, 4.0, 2);
        for speed in [0.5f32, 2.0, 0.2, 5.0] {
            let (out, p) = run(input.clone(), 2, speed, 0.0);
            let secs = out.len() as f32 / 2.0 / RATE as f32;
            let expected = 4.0 / speed;
            assert!((secs - expected).abs() < expected * 0.06 + 0.1, "speed {speed}: {secs}s vs {expected}s");
            let f = estimate_freq(&out, 2);
            assert!((f - 440.0).abs() < 15.0, "speed {speed}: freq {f}");
            let pos = p.position().as_secs_f64();
            assert!((pos - 4.0).abs() < 0.15, "speed {speed}: position {pos}");
        }
    }

    #[test]
    fn pitch_changes_frequency_but_not_duration() {
        let input = tone(440.0, 4.0, 2);
        for st in [10.0f32, -10.0, 5.0] {
            let ratio = 2f32.powf(st / 12.0);
            let (out, _) = run(input.clone(), 2, 1.0, st);
            let secs = out.len() as f32 / 2.0 / RATE as f32;
            assert!((secs - 4.0).abs() < 0.25, "pitch {st}: {secs}s");
            let f = estimate_freq(&out, 2);
            let want = 440.0 * ratio;
            assert!((f - want).abs() < want * 0.04, "pitch {st}: freq {f} want {want}");
        }
    }

    #[test]
    fn mono_sources_work_and_stay_finite() {
        let input = tone(330.0, 2.0, 1);
        let (out, _) = run(input, 1, 1.5, 3.0);
        assert!(!out.is_empty());
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn live_speed_change_applies_mid_stream_and_seek_works() {
        let input = tone(440.0, 6.0, 2);
        let p = Arc::new(SpeedPitchParams::default());
        let mut s = SpeedPitchSource::new(source(input.clone(), 2), p.clone());
        let first: Vec<f32> = (&mut s).take(RATE as usize * 2).collect(); // 1 s at 1x
        assert_eq!(first, input[..RATE as usize * 2]);
        p.set_speed(2.0);
        let rest: Vec<f32> = (&mut s).collect();
        let rest_secs = rest.len() as f32 / 2.0 / RATE as f32;
        assert!((rest_secs - 2.5).abs() < 0.3, "rest {rest_secs}s");

        p.set_speed(1.0);
        s.try_seek(Duration::from_secs(3)).expect("seek");
        assert!((p.position().as_secs_f64() - 3.0).abs() < 1e-3);
        let after: Vec<f32> = (&mut s).collect();
        let secs = after.len() as f32 / 2.0 / RATE as f32;
        assert!((secs - 3.0).abs() < 0.05, "after seek {secs}s");
    }

    #[test]
    fn ranges_are_clamped() {
        assert_eq!(clamp_speed(0.1), 0.2);
        assert_eq!(clamp_speed(9.0), 5.0);
        assert_eq!(clamp_speed(f32::NAN), 1.0);
        assert_eq!(clamp_pitch(12.0), 10.0);
        assert_eq!(clamp_pitch(-11.0), -10.0);
        assert_eq!(clamp_pitch(2.4), 2.0);
        let p = SpeedPitchParams::default();
        assert_eq!(p.speed(), 1.0);
        assert_eq!(p.pitch(), 0.0);
    }
}

#[cfg(test)]
mod pipeline_tests {
    use std::time::Instant;
    use super::*;
    use crate::audio::buffered::BufferedSource;
    use rodio::buffer::SamplesBuffer;
    use std::num::{NonZeroU16, NonZeroU32};

    const RATE: u32 = 44_100;

    fn tone(freq: f32, seconds: f32) -> SamplesBuffer {
        let frames = (RATE as f32 * seconds) as usize;
        let mut v = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * 0.5;
            v.push(s);
            v.push(s);
        }
        SamplesBuffer::new(NonZeroU16::new(2).unwrap(), NonZeroU32::new(RATE).unwrap(), v)
    }

    fn chain(seconds: f32, p: &Arc<SpeedPitchParams>) -> SpeedPitchSource<BufferedSource<SamplesBuffer>> {
        let buffered = BufferedSource::new(tone(440.0, seconds));
        let gap = buffered.gap_flag();
        SpeedPitchSource::new(buffered, p.clone()).with_gap_flag(gap)
    }

    fn pull(src: &mut impl Iterator<Item = f32>, frames: usize) -> Vec<f32> {
        src.by_ref().take(frames * 2).collect()
    }

    fn freq(samples: &[f32]) -> f32 {
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        let mut crossings = 0;
        for w in left.windows(2) {
            if w[0] <= 0.0 && w[1] > 0.0 {
                crossings += 1;
            }
        }
        crossings as f32 * RATE as f32 / left.len().max(1) as f32
    }

    #[test]
    fn position_reports_what_is_heard_not_the_read_ahead() {
        let p = Arc::new(SpeedPitchParams::default());
        let mut c = chain(8.0, &p);
        // The buffer holds ~2 s ahead, but nothing has been played yet.
        pull(&mut c, RATE as usize / 2);
        std::thread::sleep(Duration::from_millis(50));
        let pos = p.position().as_secs_f64();
        assert!((pos - 0.5).abs() < 0.05, "position {pos}, expected ~0.5 s");
    }

    #[test]
    fn speed_and_pitch_changes_apply_immediately_after_the_buffer() {
        let p = Arc::new(SpeedPitchParams::default());
        let mut c = chain(10.0, &p);
        pull(&mut c, RATE as usize / 2);
        let before = p.position().as_secs_f64();
        // Let the read-ahead fill completely (2 s of unprocessed audio sits in the buffer).
        std::thread::sleep(Duration::from_millis(300));
        p.set_speed(2.0);
        // 0.5 s of output at 2x must advance the track by ~1 s, starting right away.
        pull(&mut c, RATE as usize / 2);
        let after = p.position().as_secs_f64();
        let advanced = after - before;
        assert!((advanced - 1.0).abs() < 0.12, "track advanced {advanced} s in 0.5 s at 2x");

        p.set_pitch(10.0);
        p.set_speed(1.0);
        // Pitch +10 st (the maximum) raises 440 Hz to ~784 Hz; allow the ~50 ms stretcher latency to pass.
        pull(&mut c, RATE as usize / 5);
        let out = pull(&mut c, RATE as usize / 2);
        let f = freq(&out);
        assert!((f - 783.99).abs() < 30.0, "pitch +10 gave {f} Hz");
    }

    #[test]
    fn seek_after_buffer_lands_at_target_and_position_follows() {
        let p = Arc::new(SpeedPitchParams::default());
        let mut c = chain(10.0, &p);
        pull(&mut c, RATE as usize / 4);
        let start = Instant::now();
        c.try_seek(Duration::from_secs(4)).expect("seek");
        assert!(start.elapsed() < Duration::from_millis(20), "seek blocked the audio thread");
        // Silence while the producer seeks and refills, then audio from 4 s.
        let mut frames = 0;
        let mut heard = false;
        while frames < RATE as usize * 2 {
            let l = c.next().expect("sample");
            let _r = c.next().expect("sample");
            frames += 1;
            if l != 0.0 {
                heard = true;
                break;
            }
        }
        assert!(heard, "no audio after seek");
        pull(&mut c, RATE as usize / 2);
        let pos = p.position().as_secs_f64();
        assert!((pos - 4.5).abs() < 0.08, "position after seek {pos}, expected ~4.5 s");
    }

    #[test]
    fn processed_speed_seek_and_end_are_correct() {
        let p = Arc::new(SpeedPitchParams::default());
        p.set_speed(1.5);
        let mut c = chain(6.0, &p);
        pull(&mut c, RATE as usize / 2); // ~0.75 s of track
        let pos = p.position().as_secs_f64();
        assert!((pos - 0.75).abs() < 0.1, "position at 1.5x {pos}");
        c.try_seek(Duration::from_secs(2)).expect("seek");
        let all: Vec<f32> = c.by_ref().collect();
        assert!(!all.is_empty());
        let pos = p.position().as_secs_f64();
        assert!((pos - 6.0).abs() < 0.15, "end position {pos}");
        // Output length after seeking to 2 s at 1.5x is about 4 / 1.5 s (plus the seek gap silence).
        let secs = all.len() as f64 / 2.0 / RATE as f64;
        assert!(secs > 2.4 && secs < 3.2, "remaining output {secs} s");
    }
}
