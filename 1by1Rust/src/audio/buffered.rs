//! Read-ahead buffer that moves decoding and speed/pitch off the real-time audio callback.
//!
//! A dedicated producer thread pulls processed samples from the inner source and writes them
//! into a lock-free single-producer/single-consumer ring. The audio callback only copies
//! samples out of the ring, so a slow decode, a disk stall or an expensive DSP step does not
//! starve the output device directly: it only drains the read-ahead.
//!
//! The ring holds up to BUFFER_MS of audio. The previous 150 ms read-ahead ran dry whenever
//! the producer thread was stalled for longer than that (Windows scheduling of a normal
//! priority thread, antivirus file scanning, slow or busy disks), and the callback then
//! played silence: choppy sound while overall CPU usage stayed low. A read-ahead of about
//! two seconds absorbs such stalls.
//!
//! The producer waits with park/unpark, never with a short thread::sleep (on Windows a
//! sleep of 1-5 ms lasts a full ~15.6 ms timer tick unless some program raises the timer
//! resolution), and it runs at raised priority. Seeks are handed to the producer without
//! ever blocking the audio callback.

use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, SampleRate};
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

/// How much processed audio the producer keeps ahead of playback.
const BUFFER_MS: u64 = 2000;
/// Audio that must be buffered before playback (re)starts after start, seek or underrun.
const PREFILL_MS: u64 = 150;
/// Longest the constructor waits for the initial prefill.
const PREFILL_TIMEOUT_MS: u64 = 400;
/// Largest chunk the producer pulls before checking for commands again.
const CHUNK: usize = 4096;
/// Longest the producer parks while the ring is full (it is unparked earlier when the ring
/// drains, on seek and on drop).
const FULL_PARK: Duration = Duration::from_millis(20);
/// Longest the producer parks after the end of the stream (waiting for a seek or stop).
const EOF_PARK: Duration = Duration::from_millis(100);

struct Ring {
    data: Box<[UnsafeCell<f32>]>,
    /// Power-of-two mask (capacity - 1) so slot lookup is a single bitwise AND instead of integer division.
    mask: usize,
    /// Monotonic counters; the slot is index & mask.
    write: AtomicUsize,
    read: AtomicUsize,
}

// SAFETY: each slot is written only by the producer while it is outside [read, write) and read
// only by the consumer while it is inside, and the Release/Acquire ordering on the counters
// makes the writes visible before the consumer observes them.
unsafe impl Sync for Ring {}

impl Ring {
    fn new(capacity: usize) -> Self {
        let capacity = capacity.max(2).next_power_of_two();
        let data = (0..capacity).map(|_| UnsafeCell::new(0.0)).collect::<Vec<_>>().into_boxed_slice();
        Self { data, mask: capacity - 1, write: AtomicUsize::new(0), read: AtomicUsize::new(0) }
    }

    fn capacity(&self) -> usize {
        self.data.len()
    }

    fn len(&self) -> usize {
        self.write.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// Producer side.
    fn push(&self, sample: f32) -> bool {
        let w = self.write.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        if w.wrapping_sub(r) >= self.capacity() {
            return false;
        }
        // SAFETY: slot is free (see Sync impl).
        unsafe { *self.data[w & self.mask].get() = sample };
        self.write.store(w.wrapping_add(1), Ordering::Release);
        true
    }

    /// Consumer side.
    fn pop(&self) -> Option<f32> {
        let r = self.read.load(Ordering::Relaxed);
        let w = self.write.load(Ordering::Acquire);
        if r == w {
            return None;
        }
        // SAFETY: slot holds a published sample (see Sync impl).
        let v = unsafe { *self.data[r & self.mask].get() };
        self.read.store(r.wrapping_add(1), Ordering::Release);
        Some(v)
    }

    /// Producer side: drops everything buffered. Only called while the consumer is holding
    /// back (waiting for that seek to finish), so it cannot race with pop().
    fn clear_for_seek(&self) {
        let w = self.write.load(Ordering::Relaxed);
        self.read.store(w, Ordering::Release);
    }
}

struct Shared {
    ring: Ring,
    stop: AtomicBool,
    /// Inner source reached its end and the producer has pushed everything.
    eof: AtomicBool,
    /// True while the producer thread is parked, so the real-time audio callback only calls
    /// Thread::unpark() when the producer actually needs waking (never 88,200 times/sec).
    producer_parked: AtomicBool,
    channels: AtomicU32,
    sample_rate: AtomicU32,
    /// Seek handshake: request id, target in microseconds, completed id, error flag.
    seek_request: AtomicU64,
    seek_target_us: AtomicU64,
    seek_done: AtomicU64,
    seek_failed: AtomicBool,
    total_us: AtomicU64,
    has_total: AtomicBool,
}

/// Raises the producer thread to HIGHEST priority so busy normal-priority apps or UI work
/// cannot starve audio decoding under moderate/high CPU load.
#[cfg(windows)]
fn raise_producer_priority() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_HIGHEST: i32 = 2;
    // SAFETY: plain Win32 calls on the calling thread's pseudo handle; failure is harmless.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

#[cfg(not(windows))]
fn raise_producer_priority() {}

/// Elevates the real-time cpal/WASAPI audio callback thread once per OS thread using Windows
/// MMCSS ("Pro Audio") + THREAD_PRIORITY_TIME_CRITICAL so CPU spikes in other apps or UI
/// rendering cannot preempt the audio output callback.
#[cfg(windows)]
fn ensure_audio_callback_priority() {
    use std::cell::Cell;
    thread_local! {
        static BOOSTED: Cell<bool> = const { Cell::new(false) };
    }
    BOOSTED.with(|flag| {
        if flag.get() {
            return;
        }
        flag.set(true);
        #[link(name = "avrt")]
        unsafe extern "system" {
            fn AvSetMmThreadCharacteristicsW(task_name: *const u16, task_index: *mut u32) -> isize;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;
        const PRO_AUDIO: [u16; 10] = [
            b'P' as u16, b'r' as u16, b'o' as u16, b' ' as u16,
            b'A' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, 0,
        ];
        let mut task_index: u32 = 0;
        // SAFETY: valid NUL-terminated UTF-16 string and valid out pointer; called at most once
        // per OS audio thread so the MMCSS registration lives for the thread's lifetime.
        unsafe {
            let _ = AvSetMmThreadCharacteristicsW(PRO_AUDIO.as_ptr(), &mut task_index);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
    });
}

#[cfg(not(windows))]
fn ensure_audio_callback_priority() {}

/// Source wrapper that reads ahead on a background thread.
pub struct BufferedSource<S: Source<Item = f32> + Send + 'static> {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
    producer: Option<Thread>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    prefill: usize,
    /// Channel index of the next sample the device expects.
    out_phase: usize,
    /// Channel index of the next sample to be taken from the ring.
    stream_phase: usize,
    /// Id of the seek the producer has not reported finished yet.
    awaiting_seek: Option<u64>,
    /// Output silence until the ring holds a prefill again (after a seek or an underrun).
    priming: bool,
    underruns: u64,
    /// True while the samples handed out are inserted silence (seek, priming or underrun
    /// gap), not audio from the track. Read by the speed/pitch stage placed after this one.
    gap: Arc<AtomicBool>,
    /// Counts consumed samples to throttle producer wake checks to once every 256 samples.
    wake_check_counter: u8,
    /// Ensures audio callback thread priority boost is checked once per BufferedSource.
    callback_boosted: bool,
    _marker: std::marker::PhantomData<S>,
}

impl<S: Source<Item = f32> + Send + 'static> BufferedSource<S> {
    pub fn new(mut inner: S) -> Self {
        let channels = inner.channels();
        let sample_rate = inner.sample_rate();
        let per_sec = sample_rate.get() as u64 * channels.get() as u64;
        let capacity = ((per_sec * BUFFER_MS / 1000) as usize).max(1024);
        let prefill = ((per_sec * PREFILL_MS / 1000) as usize).clamp(1, capacity / 2);
        let total = inner.total_duration();
        let shared = Arc::new(Shared {
            ring: Ring::new(capacity),
            stop: AtomicBool::new(false),
            eof: AtomicBool::new(false),
            producer_parked: AtomicBool::new(false),
            channels: AtomicU32::new(channels.get() as u32),
            sample_rate: AtomicU32::new(sample_rate.get()),
            seek_request: AtomicU64::new(0),
            seek_target_us: AtomicU64::new(0),
            seek_done: AtomicU64::new(0),
            seek_failed: AtomicBool::new(false),
            total_us: AtomicU64::new(total.map(|d| d.as_micros() as u64).unwrap_or(0)),
            has_total: AtomicBool::new(total.is_some()),
        });
        let producer = shared.clone();
        let handle = std::thread::Builder::new()
            .name("1by1-audio-producer".into())
            .spawn(move || produce(&mut inner, &producer))
            .ok();
        let producer_thread = handle.as_ref().map(|h| h.thread().clone());
        let spawned = handle.is_some();
        let this = Self {
            shared,
            handle,
            producer: producer_thread,
            channels,
            sample_rate,
            prefill,
            out_phase: 0,
            stream_phase: 0,
            awaiting_seek: None,
            priming: false,
            underruns: 0,
            gap: Arc::new(AtomicBool::new(false)),
            wake_check_counter: 0,
            callback_boosted: false,
            _marker: std::marker::PhantomData,
        };
        if !spawned {
            // Could not spawn: nothing will ever be produced, report the end.
            this.shared.eof.store(true, Ordering::Release);
            return this;
        }
        // Pre-fill before playback starts so the first callback already has audio.
        let deadline = Instant::now() + Duration::from_millis(PREFILL_TIMEOUT_MS);
        while this.shared.ring.len() < this.prefill
            && !this.shared.eof.load(Ordering::Acquire)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        this
    }

    /// Shared flag telling whether the last sample returned was inserted silence.
    pub fn gap_flag(&self) -> Arc<AtomicBool> {
        self.gap.clone()
    }

    fn wake_producer(&self) {
        if let Some(t) = &self.producer {
            t.unpark();
        }
    }

    fn frame(&self) -> usize {
        (self.shared.channels.load(Ordering::Acquire) as usize).max(1)
    }

    /// Emits one silent sample, keeping track of the output channel phase.
    fn silence(&mut self) -> Option<f32> {
        self.gap.store(true, Ordering::Relaxed);
        self.out_phase = (self.out_phase + 1) % self.frame();
        Some(0.0)
    }

    #[cfg(test)]
    pub fn underruns(&self) -> u64 {
        self.underruns
    }

    #[cfg(test)]
    fn buffered_len(&self) -> usize {
        self.shared.ring.len()
    }

    /// Waits until no seek is outstanding and the ring holds a prefill (or the stream ended).
    #[cfg(test)]
    fn wait_ready(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let seek_done = match self.awaiting_seek {
                Some(id) => self.shared.seek_done.load(Ordering::Acquire) >= id,
                None => true,
            };
            if seek_done
                && (self.shared.ring.len() >= self.prefill || self.shared.eof.load(Ordering::Acquire))
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn produce<S: Source<Item = f32>>(inner: &mut S, sh: &Shared) {
    raise_producer_priority();
    let mut seen_seek = 0u64;
    let mut ended = false;
    loop {
        if sh.stop.load(Ordering::Acquire) {
            return;
        }
        let req = sh.seek_request.load(Ordering::Acquire);
        if req != seen_seek {
            let target = Duration::from_micros(sh.seek_target_us.load(Ordering::Acquire));
            let result = inner.try_seek(target);
            seen_seek = req;
            if sh.seek_request.load(Ordering::Acquire) == req {
                // The consumer stopped reading the ring when it requested this seek and
                // resumes only after observing seek_done >= req, so clearing is exclusive.
                sh.ring.clear_for_seek();
                ended = false;
                sh.eof.store(false, Ordering::Release);
                sh.seek_failed.store(result.is_err(), Ordering::Release);
                let total = inner.total_duration();
                sh.has_total.store(total.is_some(), Ordering::Release);
                sh.total_us.store(total.map(|d| d.as_micros() as u64).unwrap_or(0), Ordering::Release);
                sh.seek_done.store(req, Ordering::Release);
            }
            continue;
        }
        if ended {
            sh.producer_parked.store(true, Ordering::Release);
            if !sh.stop.load(Ordering::Acquire) && sh.seek_request.load(Ordering::Acquire) == seen_seek {
                std::thread::park_timeout(EOF_PARK);
            }
            sh.producer_parked.store(false, Ordering::Release);
            continue;
        }
        if sh.ring.len() + CHUNK > sh.ring.capacity() {
            sh.producer_parked.store(true, Ordering::Release);
            if !sh.stop.load(Ordering::Acquire)
                && sh.seek_request.load(Ordering::Acquire) == seen_seek
                && sh.ring.len() + CHUNK > sh.ring.capacity()
            {
                std::thread::park_timeout(FULL_PARK);
            }
            sh.producer_parked.store(false, Ordering::Release);
            continue;
        }
        sh.channels.store(inner.channels().get() as u32, Ordering::Release);
        sh.sample_rate.store(inner.sample_rate().get(), Ordering::Release);
        let mut pushed = 0;
        while pushed < CHUNK {
            if sh.stop.load(Ordering::Relaxed) {
                return;
            }
            if sh.seek_request.load(Ordering::Relaxed) != seen_seek {
                break;
            }
            match inner.next() {
                Some(s) => {
                    if !sh.ring.push(s) {
                        break;
                    }
                    pushed += 1;
                }
                None => {
                    ended = true;
                    sh.eof.store(true, Ordering::Release);
                    break;
                }
            }
        }
    }
}

impl<S: Source<Item = f32> + Send + 'static> Drop for BufferedSource<S> {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.wake_producer();
        if let Some(h) = self.handle.take() {
            // Dropping a finished source happens on the audio thread. The producer may be
            // stuck in a slow file read, so never wait for it here; it sees the stop flag and exits.
            drop(h);
        }
    }
}

impl<S: Source<Item = f32> + Send + 'static> Iterator for BufferedSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if !self.callback_boosted {
            self.callback_boosted = true;
            ensure_audio_callback_priority();
        }
        if let Some(id) = self.awaiting_seek {
            if self.shared.seek_done.load(Ordering::Acquire) < id {
                // Seek still in progress: the producer may be clearing the ring.
                return self.silence();
            }
            self.awaiting_seek = None;
            // After a seek the inner stream starts on a frame boundary again.
            self.stream_phase = 0;
            self.priming = true;
        }

        if self.priming {
            let ready = self.shared.ring.len() >= self.prefill || self.shared.eof.load(Ordering::Acquire);
            if !ready {
                if self.shared.producer_parked.load(Ordering::Acquire) {
                    self.wake_producer();
                }
                return self.silence();
            }
            self.priming = false;
        }

        let frame = self.frame();
        if self.out_phase != self.stream_phase && self.shared.ring.len() > 0 {
            // Silence inserted earlier (seek / underrun) was not a whole number of frames:
            // pad so left/right (or any channel) stay on the channels the device expects.
            return self.silence();
        }

        if let Some(v) = self.shared.ring.pop() {
            self.gap.store(false, Ordering::Relaxed);
            self.stream_phase = (self.stream_phase + 1) % frame;
            self.out_phase = (self.out_phase + 1) % frame;
            self.wake_check_counter = self.wake_check_counter.wrapping_add(1);
            if self.wake_check_counter == 0
                && self.shared.producer_parked.load(Ordering::Acquire)
                && self.shared.ring.len() < self.shared.ring.capacity() * 3 / 4
            {
                self.wake_producer();
            }
            return Some(v);
        }
        if self.shared.eof.load(Ordering::Acquire) && self.shared.ring.len() == 0 {
            return None;
        }
        // Underrun: output silence rather than ending the track, then rebuild a cushion
        // before resuming, so a slow producer causes one gap instead of rapid crackle.
        self.underruns += 1;
        self.priming = true;
        self.wake_producer();
        self.silence()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, None)
    }
}

impl<S: Source<Item = f32> + Send + 'static> Source for BufferedSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.shared.channels.load(Ordering::Acquire).max(1) as u16).unwrap_or(self.channels)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.shared.sample_rate.load(Ordering::Acquire).max(1)).unwrap_or(self.sample_rate)
    }

    fn total_duration(&self) -> Option<Duration> {
        if self.shared.has_total.load(Ordering::Acquire) {
            Some(Duration::from_micros(self.shared.total_us.load(Ordering::Acquire)))
        } else {
            None
        }
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        // rodio runs seeks on the real-time audio thread. Never block here: hand the seek to
        // the producer and output silence until it has finished and the ring is prefilled.
        self.shared.seek_target_us.store(pos.as_micros() as u64, Ordering::Release);
        let id = self.shared.seek_request.load(Ordering::Relaxed) + 1;
        self.shared.seek_request.store(id, Ordering::Release);
        self.awaiting_seek = Some(id);
        self.priming = false;
        self.wake_producer();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::eq::{EqParams, EqSource};
    use crate::audio::speed::{SpeedPitchParams, SpeedPitchSource};
    use rodio::buffer::SamplesBuffer;
    use std::num::{NonZeroU16, NonZeroU32};

    const RATE: u32 = 44_100;

    fn tone(seconds: f32) -> Vec<f32> {
        let frames = (RATE as f32 * seconds) as usize;
        let mut v = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / RATE as f32;
            let s = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.5;
            v.push(s);
            v.push(s);
        }
        v
    }

    fn source(seconds: f32) -> SamplesBuffer {
        SamplesBuffer::new(NonZeroU16::new(2).unwrap(), NonZeroU32::new(RATE).unwrap(), tone(seconds))
    }

    /// Stereo source whose left channel is the 1-based frame number and whose right channel is
    /// its negation, so channel swaps and lost/duplicated samples are easy to detect.
    struct Marked {
        frames: usize,
        pos: usize,
        stall_at: Option<(usize, Duration)>,
    }

    impl Marked {
        fn new(frames: usize) -> Self {
            Self { frames, pos: 0, stall_at: None }
        }
    }

    impl Iterator for Marked {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let frame = self.pos / 2;
            if frame >= self.frames {
                return None;
            }
            if self.pos % 2 == 0 {
                if let Some((at, d)) = self.stall_at {
                    if frame == at {
                        self.stall_at = None;
                        std::thread::sleep(d);
                    }
                }
            }
            let n = (frame + 1) as f32;
            let v = if self.pos % 2 == 0 { n } else { -n };
            self.pos += 1;
            Some(v)
        }
    }

    impl Source for Marked {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(2).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(RATE).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(self.frames as f64 / RATE as f64))
        }
        fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
            self.pos = ((pos.as_secs_f64() * RATE as f64).round() as usize * 2).min(self.frames * 2);
            Ok(())
        }
    }

    /// Pulls samples like a sound card: in 10 ms blocks at (about) real-time pace.
    fn consume_realtime(b: &mut BufferedSource<Marked>, max: usize) -> Vec<f32> {
        let block = (RATE as usize / 100) * 2;
        let start = Instant::now();
        let mut out = Vec::new();
        let mut pulled = 0usize;
        while out.len() < max {
            match b.next() {
                Some(v) => out.push(v),
                None => break,
            }
            pulled += 1;
            if pulled % block == 0 {
                let due = Duration::from_secs_f64(pulled as f64 / (RATE as f64 * 2.0));
                let now = start.elapsed();
                if due > now {
                    std::thread::sleep(due - now);
                }
            }
        }
        out
    }

    /// Removes silence inserted by the buffer (the marked signal is never exactly 0).
    fn strip_silence(out: &[f32]) -> Vec<f32> {
        out.iter().copied().filter(|v| *v != 0.0).collect()
    }

    fn expected(frames: usize) -> Vec<f32> {
        Marked::new(frames).collect()
    }

    /// Every sample sits on the channel it belongs to: left > 0, right < 0, |left| == |right|.
    fn assert_channels_aligned(out: &[f32]) {
        for (i, v) in out.iter().enumerate() {
            if i % 2 == 0 {
                assert!(*v >= 0.0, "left channel carries {v} at {i}");
            } else {
                assert!(*v <= 0.0, "right channel carries {v} at {i}");
            }
            if i % 2 == 1 && out[i - 1] != 0.0 {
                assert_eq!(out[i - 1], -v, "frame mismatch at {i}");
            }
        }
    }

    #[test]
    fn dsp_chain_at_175x_plus3_with_eq_is_faster_than_realtime() {
        let tempo = Arc::new(SpeedPitchParams::default());
        tempo.set_speed(1.75);
        tempo.set_pitch(3.0);
        let eq = Arc::new(EqParams::default());
        eq.set_enabled(true);
        eq.set_gains(&[6.0, 4.0, 2.0, 0.0, -2.0, -1.0, 1.0, 3.0, 4.0, 5.0]);
        let chain = EqSource::new(SpeedPitchSource::new(source(1.0 * 1.75), tempo), eq);
        let start = Instant::now();
        let out: Vec<f32> = chain.collect();
        let elapsed = start.elapsed();
        assert!(out.len() > RATE as usize, "expected about a second of output, got {}", out.len());
        assert!(out.iter().all(|s| s.is_finite()));
        println!("DSP 1 s stereo: {:?}", elapsed);
        assert!(elapsed < Duration::from_millis(500), "DSP took {:?}, too slow for real time", elapsed);
    }

    #[test]
    fn buffered_source_passes_all_samples_in_order_and_ends() {
        let data = tone(0.5);
        let mut b = BufferedSource::new(source(0.5));
        let mut out = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if b.buffered_len() == 0 && !b.shared.eof.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            match b.next() {
                Some(v) => out.push(v),
                None => break,
            }
            if out.len() > data.len() + 10 || Instant::now() > deadline {
                break;
            }
        }
        assert_eq!(out.len(), data.len());
        assert_eq!(out, data);
        assert_eq!(b.underruns(), 0);
        assert!(b.next().is_none());
    }

    #[test]
    fn buffered_source_seek_drops_old_audio_and_drop_stops_thread() {
        let data = tone(1.0);
        let mut b = BufferedSource::new(source(1.0));
        assert!(b.buffered_len() > 0, "pre-filled before playback");
        b.try_seek(Duration::from_millis(500)).expect("seek");
        b.wait_ready();
        let first = b.next().unwrap();
        let frame = (RATE as f32 * 0.5) as usize;
        let expect = data[frame * 2];
        assert!((first - expect).abs() < 1e-6, "after seek got {first}, expected {expect}");
        let start = Instant::now();
        drop(b);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn buffered_source_survives_pause_like_gaps_without_losing_samples() {
        let data = tone(0.3);
        let mut b = BufferedSource::new(source(0.3));
        let mut out = Vec::new();
        while out.len() < data.len() {
            if out.len() == 1000 {
                // simulated pause: consumer stops reading for a while, producer fills and waits
                std::thread::sleep(Duration::from_millis(300));
            }
            if b.buffered_len() == 0 && !b.shared.eof.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            match b.next() {
                Some(v) => out.push(v),
                None => break,
            }
        }
        assert_eq!(out, data);
    }

    #[test]
    fn read_ahead_holds_about_two_seconds() {
        let b = BufferedSource::new(Marked::new(RATE as usize * 6));
        std::thread::sleep(Duration::from_millis(600));
        let buffered_secs = b.buffered_len() as f64 / (RATE as f64 * 2.0);
        assert!(buffered_secs > 1.8, "read-ahead only {buffered_secs:.3} s");
    }

    #[test]
    fn producer_stall_longer_than_old_150ms_buffer_causes_no_underrun() {
        let frames = RATE as usize * 4;
        let mut src = Marked::new(frames);
        // Stall the decoder thread for 700 ms after one second: far beyond the old 150 ms.
        src.stall_at = Some((RATE as usize, Duration::from_millis(700)));
        let mut b = BufferedSource::new(src);
        let out = consume_realtime(&mut b, frames * 2);
        assert_eq!(b.underruns(), 0, "producer stall drained the read-ahead");
        assert_eq!(strip_silence(&out), expected(frames));
        assert_channels_aligned(&out);
    }

    #[test]
    fn underrun_gap_keeps_channels_aligned_and_loses_no_samples() {
        let frames = RATE as usize * 5;
        let mut src = Marked::new(frames);
        // Longer than the whole read-ahead: an underrun is unavoidable, but afterwards the
        // stream must continue on the correct channels without losing samples.
        src.stall_at = Some((RATE as usize / 2, Duration::from_millis(2600)));
        let mut b = BufferedSource::new(src);
        let out = consume_realtime(&mut b, frames * 2 + RATE as usize * 8);
        assert!(b.underruns() > 0, "expected the long stall to underrun");
        assert_channels_aligned(&out);
        assert_eq!(strip_silence(&out), expected(frames));
    }

    #[test]
    fn seek_never_blocks_the_caller_and_resumes_at_target() {
        let frames = RATE as usize * 4;
        let mut src = Marked::new(frames);
        // The producer is stuck in a stall when the seek arrives.
        src.stall_at = Some((RATE as usize * 3, Duration::from_millis(300)));
        let mut b = BufferedSource::new(src);
        std::thread::sleep(Duration::from_millis(50));
        let start = Instant::now();
        b.try_seek(Duration::from_secs(1)).expect("seek request");
        let took = start.elapsed();
        assert!(took < Duration::from_millis(20), "seek blocked the audio thread for {took:?}");
        b.wait_ready();
        let mut got = Vec::new();
        while got.len() < 2000 {
            match b.next() {
                Some(v) if v != 0.0 => got.push(v),
                Some(_) => {}
                None => break,
            }
        }
        let want: Vec<f32> = expected(frames).into_iter().skip(RATE as usize * 2).take(2000).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn drop_returns_promptly_while_producer_is_stalled() {
        let mut src = Marked::new(RATE as usize * 10);
        src.stall_at = Some((RATE as usize * 3, Duration::from_millis(1500)));
        let b = BufferedSource::new(src);
        std::thread::sleep(Duration::from_millis(200));
        let start = Instant::now();
        drop(b);
        assert!(start.elapsed() < Duration::from_millis(200), "drop waited for the producer");
    }

    #[test]
    fn ring_uses_power_of_two_capacity_and_wraps_cleanly() {
        let ring = Ring::new(1000);
        assert!(ring.capacity().is_power_of_two());
        assert!(ring.capacity() >= 1000);
        // Push and pop across multiple wrap-arounds.
        let total = ring.capacity() * 3 + 17;
        for i in 0..total {
            assert!(ring.push(i as f32));
            assert_eq!(ring.pop(), Some(i as f32));
        }
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.pop(), None);
    }
}
