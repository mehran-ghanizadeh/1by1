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
    // Symphonia 0.5 panics (subtract with overflow) instead of failing on some malformed MP3s,
    // e.g. a Xing header with 0 frames written by Lavf, whose encoder delay is 529 samples:
    // num_frames - delay - padding underflows. Turn such a panic into a normal decoder error so
    // the fallbacks (and Media Foundation) still get their chance and the app keeps running.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| builder.build())) {
        Ok(r) => r,
        Err(_) => Err(rodio::decoder::DecoderError::DecodeError("decoder panicked on malformed input")),
    }
}

/// A decoded track: Symphonia (via rodio) normally, Windows Media Foundation as the fallback.
pub(crate) enum TrackSource {
    Symphonia(rodio::Decoder<super::mp3_sync::OffsetFile>),
    #[cfg(target_os = "windows")]
    MediaFoundation(super::mf_decoder::MfSource),
}

impl TrackSource {
    /// Which decoder opened the track (for tests / diagnostics).
    #[cfg(test)]
    pub(crate) fn backend(&self) -> &'static str {
        match self {
            TrackSource::Symphonia(_) => "symphonia",
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(_) => "media-foundation",
        }
    }
}

impl Iterator for TrackSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        match self {
            TrackSource::Symphonia(d) => d.next(),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.next(),
        }
    }
}

impl Source for TrackSource {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            TrackSource::Symphonia(d) => d.current_span_len(),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.current_span_len(),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        match self {
            TrackSource::Symphonia(d) => d.channels(),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.channels(),
        }
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        match self {
            TrackSource::Symphonia(d) => d.sample_rate(),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.sample_rate(),
        }
    }
    fn total_duration(&self) -> Option<Duration> {
        match self {
            TrackSource::Symphonia(d) => d.total_duration(),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.total_duration(),
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        match self {
            TrackSource::Symphonia(d) => d.try_seek(pos),
            #[cfg(target_os = "windows")]
            TrackSource::MediaFoundation(d) => d.try_seek(pos),
        }
    }
}

fn extension_hint(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(|ext| {
        let ext = ext.to_lowercase();
        // .fla is FLAC with a short extension; symphonia only knows "flac".
        if ext == "fla" { "flac".to_string() } else { ext }
    })
}

/// Opens a track with Symphonia only (tolerant, extension-independent). Err = Symphonia failed.
fn open_symphonia(path: &Path, len: u64) -> Result<rodio::Decoder<super::mp3_sync::OffsetFile>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let hint = extension_hint(path);
    let err = match build_decoder(super::mp3_sync::OffsetFile::full(file, len), len, hint.as_deref()) {
        Ok(d) => return Ok(d),
        Err(e) => e,
    };
    // Extension-independent retry: probe again without the filename-extension hint (pure
    // magic-byte sniffing). Symphonia 0.5 ignores hints today, but this keeps mismatched
    // extensions (e.g. an M4A named .mp3) working whatever the prober does.
    if hint.is_some() {
        if let Ok(f) = File::open(path) {
            if let Ok(d) = build_decoder(super::mp3_sync::OffsetFile::full(f, len), len, None) {
                return Ok(d);
            }
        }
    }
    // VLC-style fallback: MP3s with stray bytes between the ID3v2 tag and the first MPEG frame,
    // and MP3s whose ID3v2 tag Symphonia's own parser rejects (retry from the first MPEG frame
    // at or right after the end of the tag; tags are read separately with lofty). Tried for any
    // extension, since MP3s are often saved as .mp2, .m4a, .wav, etc.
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
    // Leading junk before a container header (e.g. an MP4/M4A or Ogg that starts with stray
    // bytes, or a UTF BOM / download garbage): find a known container signature and retry there.
    if let Some(off) = find_container_signature(path, len) {
        if let Ok(f) = File::open(path) {
            if let Ok(d) = build_decoder(super::mp3_sync::OffsetFile::slice(f, off, len), len - off, None) {
                return Ok(d);
            }
        }
    }
    Err(format!("unsupported or corrupt audio ({err})"))
}

/// Looks for a container magic a little way into the file (not at byte 0, which the normal
/// probe already tried): "ftyp" at offset+4 (MP4/M4A), "OggS", "fLaC", "RIFF", "FORM".
fn find_container_signature(path: &Path, len: u64) -> Option<u64> {
    use std::io::Read;
    let mut f = File::open(path).ok()?;
    let n = len.min(1024 * 1024) as usize;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).ok()?;
    let sigs: [(&[u8], usize); 5] = [(b"ftyp", 4), (b"OggS", 0), (b"fLaC", 0), (b"RIFF", 0), (b"FORM", 0)];
    let mut best: Option<u64> = None;
    for (sig, back) in sigs {
        if buf.len() < sig.len() {
            continue;
        }
        for i in 1..=buf.len() - sig.len() {
            if &buf[i..i + sig.len()] == sig && i >= back {
                let start = (i - back) as u64;
                if start > 0 && best.is_none_or(|b| start < b) {
                    best = Some(start);
                }
                break;
            }
        }
    }
    best
}

pub(crate) fn open_decoder(path: &Path) -> Result<TrackSource, String> {
    let len = std::fs::metadata(path).map(|m| m.len()).map_err(|e| e.to_string())?;
    if len == 0 {
        return Err("file is empty (0 bytes)".into());
    }
    let sym_err = match open_symphonia(path, len) {
        Ok(d) => return Ok(TrackSource::Symphonia(d)),
        Err(e) => e,
    };
    #[cfg(target_os = "windows")]
    {
        match super::mf_decoder::MfSource::open(path) {
            Ok(mf) => return Ok(TrackSource::MediaFoundation(mf)),
            Err(mf_err) => return Err(format!("{sym_err}; {mf_err}")),
        }
    }
    #[cfg(not(target_os = "windows"))]
    Err(sym_err)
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

#[cfg(test)]
mod fallback_tests {
    use super::*;
    use rodio::Source;

    fn temp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("onebyone-br52-{}-{}", std::process::id(), name));
        p
    }

    /// 16-bit PCM WAV, stereo 44.1 kHz, a 440 Hz tone.
    fn wav_bytes(seconds: f32) -> Vec<u8> {
        let rate = 44_100u32;
        let frames = (rate as f32 * seconds) as u32;
        let data_len = frames * 4;
        let mut v = Vec::new();
        v.extend(b"RIFF");
        v.extend((36 + data_len).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(2u16.to_le_bytes());
        v.extend(rate.to_le_bytes());
        v.extend((rate * 4).to_le_bytes());
        v.extend(4u16.to_le_bytes());
        v.extend(16u16.to_le_bytes());
        v.extend(b"data");
        v.extend(data_len.to_le_bytes());
        for i in 0..frames {
            let s = ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 12000.0) as i16;
            v.extend(s.to_le_bytes());
            v.extend(s.to_le_bytes());
        }
        v
    }

    fn decode_some(src: &mut TrackSource, n: usize) -> (usize, f32) {
        let head: Vec<f32> = src.by_ref().take(n).collect();
        let peak = head.iter().fold(0f32, |m, s| m.max(s.abs()));
        (head.len(), peak)
    }

    #[test]
    fn wav_data_named_mp3_still_probes_and_decodes() {
        let p = temp_path("wav-as.mp3");
        std::fs::write(&p, wav_bytes(1.0)).unwrap();
        let mut d = open_decoder(&p).expect("mismatched extension opens");
        assert_eq!(d.backend(), "symphonia");
        assert_eq!(d.channels().get(), 2);
        assert_eq!(d.sample_rate().get(), 44_100);
        let (n, peak) = decode_some(&mut d, 44_100);
        assert!(n > 40_000, "decoded {n} samples");
        assert!(peak > 0.2, "peak {peak}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn mp3_with_junk_before_frames_opens_under_any_extension() {
        // Reuse the synthetic MP3 frames from the mp3_sync tests' layout: ID3v2 + stray bytes + frames.
        let bare = temp_path("plain.mp3");
        let frames = crate::audio::mp3_sync::test_mp3_frames(60);
        std::fs::write(&bare, &frames).unwrap();
        let mut lead = crate::audio::mp3_sync::test_id3v2(64);
        lead.extend([0xFF, 0xD9, 0x00]); // stray JPEG EOI + NUL between tag and first frame
        lead.extend(&frames);
        for name in ["junk.mp3", "junk.m4a", "junk.wav"] {
            let p = temp_path(name);
            std::fs::write(&p, &lead).unwrap();
            let mut d = open_decoder(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
            let (n, _) = decode_some(&mut d, 4_000);
            assert!(n > 1_000, "{name}: decoded {n}");
            let _ = std::fs::remove_file(&p);
        }
        let _ = std::fs::remove_file(&bare);
    }

    #[test]
    fn container_with_leading_garbage_is_found_by_signature() {
        let mut data = b"\x00\x00garbage-download-prefix".to_vec();
        data.extend(wav_bytes(0.5));
        let p = temp_path("prefixed.m4a");
        std::fs::write(&p, &data).unwrap();
        let mut d = open_decoder(&p).expect("prefixed WAV opens");
        let (n, peak) = decode_some(&mut d, 20_000);
        assert!(n > 10_000 && peak > 0.2, "decoded {n}, peak {peak}");
        let _ = std::fs::remove_file(&p);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn media_foundation_opens_decodes_and_seeks() {
        let p = temp_path("mf.wav");
        std::fs::write(&p, wav_bytes(2.0)).unwrap();
        let mut mf = super::super::mf_decoder::MfSource::open(&p).expect("MF opens WAV");
        assert_eq!(mf.channels().get(), 2);
        assert_eq!(mf.sample_rate().get(), 44_100);
        let dur = mf.total_duration().expect("MF duration");
        assert!((dur.as_secs_f32() - 2.0).abs() < 0.1, "duration {dur:?}");
        let head: Vec<f32> = mf.by_ref().take(44_100).collect();
        let peak = head.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(head.len() > 40_000 && peak > 0.2, "decoded {}, peak {peak}", head.len());
        mf.try_seek(Duration::from_millis(1500)).expect("MF seek");
        let rest = mf.by_ref().count();
        let secs = rest as f32 / (44_100.0 * 2.0);
        assert!((secs - 0.5).abs() < 0.15, "after seek to 1.5 s of 2 s, {secs} s remained");
        drop(mf);
        let _ = std::fs::remove_file(&p);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn unreadable_file_fails_cleanly_through_both_decoders() {
        let p = temp_path("garbage.m4a");
        std::fs::write(&p, vec![0x5Au8; 20_000]).unwrap();
        let err = open_decoder(&p).err().expect("garbage must fail");
        assert!(err.contains("Media Foundation"), "error mentions fallback: {err}");
        let _ = std::fs::remove_file(&p);
        assert!(open_decoder(&temp_path("missing.mp3")).is_err());
    }

    /// Read-only survey of the user's own WMA/M4A files (skipped when absent).
    #[test]
    fn real_wma_and_m4a_files_open_and_decode() {
        let roots = ["E:\\Music"];
        let mut files = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() && depth < 4 {
                    walk(&p, out, depth + 1);
                } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
                    if ["wma", "m4a", "aac", "opus"].contains(&ext.to_lowercase().as_str()) {
                        out.push(p);
                    }
                }
            }
        }
        for r in roots {
            walk(Path::new(r), &mut files, 0);
        }
        for p in files {
            match open_decoder(&p) {
                Ok(mut d) => {
                    let backend = d.backend();
                    let dur = d.total_duration();
                    let (n, peak) = decode_some(&mut d, 48_000 * 20);
                    let seek = d.try_seek(Duration::from_secs(5)).is_ok();
                    println!("{}: {backend}, decoded {n}, peak {peak:.3}, dur {dur:?}, seek {seek}", p.display());
                }
                Err(e) => println!("{}: FAILED {e}", p.display()),
            }
        }
    }
}


#[cfg(test)]
mod xing_zero_frames_tests {
    use super::*;

    /// MPEG-1 Layer III, 320 kbps, 44.1 kHz, stereo frame (1044 bytes), silent payload.
    fn frame() -> Vec<u8> {
        let mut f = vec![0u8; 1044];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0xE0, 0x00]);
        f
    }

    /// The first frame carries a Xing header declaring a number of MPEG frames, followed by a
    /// Lavf "LAME" extension whose delay/padding field is 0 (=> 529-sample encoder delay).
    fn mp3_with_xing(frames: u32, count: usize) -> Vec<u8> {
        let mut first = frame();
        let x = 4 + 32; // stereo MPEG-1 side info is 32 bytes
        first[x..x + 4].copy_from_slice(b"Xing");
        first[x + 4..x + 8].copy_from_slice(&0x0Fu32.to_be_bytes());
        first[x + 8..x + 12].copy_from_slice(&frames.to_be_bytes());
        first[x + 12..x + 16].copy_from_slice(&0u32.to_be_bytes());
        let lame = x + 16 + 100 + 4;
        first[lame..lame + 4].copy_from_slice(b"Lavf");
        let mut v = first;
        for _ in 1..count {
            v.extend(frame());
        }
        v
    }

    fn temp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("onebyone-br92-{}-{}", std::process::id(), name));
        p
    }

    /// Regression: a Xing header with 0 frames plus the Lavf encoder delay made Symphonia panic
    /// with "attempt to subtract with overflow" while the track list probed durations at startup,
    /// which aborted the whole app. Opening and probing must not panic, and on Windows the file
    /// is decoded through the Media Foundation fallback.
    #[test]
    fn xing_header_with_zero_frames_does_not_crash_probe_or_open() {
        let p = temp_path("xing-zero.mp3");
        std::fs::write(&p, mp3_with_xing(0, 80)).unwrap();
        let opened = open_decoder(&p);
        let probed = probe_duration(&p);
        #[cfg(target_os = "windows")]
        {
            let mut d = opened.expect("falls back to Media Foundation");
            assert_eq!(d.backend(), "media-foundation");
            use rodio::Source;
            assert!(d.by_ref().take(10_000).count() > 1_000, "fallback decodes audio");
            assert!(probed.is_some(), "duration comes from the fallback");
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (opened, probed);
        }
        let _ = std::fs::remove_file(&p);
    }

    /// A normal Xing frame count still opens through Symphonia (the guard does not over-reject).
    #[test]
    fn xing_header_with_normal_frame_count_still_uses_symphonia() {
        let p = temp_path("xing-normal.mp3");
        std::fs::write(&p, mp3_with_xing(80, 80)).unwrap();
        let d = open_decoder(&p).expect("normal Xing MP3 opens");
        assert_eq!(d.backend(), "symphonia");
        let _ = std::fs::remove_file(&p);
    }
}
