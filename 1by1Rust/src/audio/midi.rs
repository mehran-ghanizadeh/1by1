//! SoundFont MIDI playback: .mid / .midi / .kar / .rmi rendered by rustysynth (pure Rust)
//! into a streaming rodio Source. Mirrors MidiFileLoader.cs / MidiWaveStream.cs / SoundFontLibrary.cs.

use rodio::source::{SeekError, Source};
use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};
use std::fs::File;
use std::io::Cursor;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const SAMPLE_RATE: u32 = 44_100;
/// Extra time after the last MIDI event so releases and reverb ring out (MidiWaveStream.TailSeconds).
pub const TAIL_SECONDS: f64 = 2.0;
/// MeltySynth/rustysynth default master volume is 0.5; the original raises it to 1.0 so MIDI
/// sits at a level comparable to decoded audio files.
const MIDI_MASTER_VOLUME: f32 = 1.0;
const CHUNK_FRAMES: usize = 1024;
const FAST_FORWARD_FRAMES: usize = 4096;

// ---------------------------------------------------------------- MIDI loading

/// Returns the Standard MIDI File bytes, unwrapping the "data" chunk of a RIFF RMID (.rmi).
pub fn smf_bytes(bytes: Vec<u8>) -> Vec<u8> {
    let is_rmid = bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"RMID";
    if !is_rmid {
        return bytes;
    }
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let start = pos + 8;
        if id == b"data" {
            let end = start.saturating_add(size).min(bytes.len());
            return bytes[start..end].to_vec();
        }
        pos = start.saturating_add(size);
        if size & 1 == 1 {
            pos += 1; // RIFF chunks are word-aligned
        }
    }
    bytes
}

pub fn load_midi_bytes(bytes: Vec<u8>) -> Result<MidiFile, String> {
    let smf = smf_bytes(bytes);
    MidiFile::new(&mut Cursor::new(smf)).map_err(|e| format!("unsupported or corrupt MIDI ({e:?})"))
}

pub fn load_midi_file(path: &Path) -> Result<MidiFile, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err("file is empty (0 bytes)".into());
    }
    load_midi_bytes(bytes)
}

/// MIDI length plus the release tail.
pub fn midi_total_duration(midi: &MidiFile) -> Duration {
    Duration::from_secs_f64(midi.get_length().max(0.0) + TAIL_SECONDS)
}

/// Duration of a MIDI file without a SoundFont or output device.
pub fn probe_midi_duration(path: &Path) -> Option<Duration> {
    load_midi_file(path).ok().map(|m| midi_total_duration(&m))
}

// ---------------------------------------------------------------- SoundFont discovery

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundFontEntry {
    /// File stem, e.g. "weedsgm4_update".
    pub name: String,
    pub path: PathBuf,
}

/// Friendly names used by the original picker for its two bundled fonts.
pub fn display_name(entry: &SoundFontEntry) -> String {
    match entry.name.to_ascii_lowercase().as_str() {
        "weedsgm4_update" => "Weeds GM4".into(),
        "yamaha_xg_sound_set" => "Yamaha XG".into(),
        _ => entry.name.clone(),
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
}

fn appdata_soundfonts() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.map(|b| b.join("1by1").join("SoundFonts"))
}

/// Folders searched for .sf2 files, in priority order:
/// SoundFonts next to the exe, the exe folder itself, SoundFonts in ancestor folders
/// (during development the exe lives in target\debug, below the repo's SoundFonts folder),
/// and %APPDATA%\1by1\SoundFonts.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe) = exe_dir() {
        dirs.push(exe.join("SoundFonts"));
        dirs.push(exe.clone());
        let mut cur = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(d) = cur else { break };
            dirs.push(d.join("SoundFonts"));
            cur = d.parent().map(Path::to_path_buf);
        }
    }
    if let Some(d) = appdata_soundfonts() {
        dirs.push(d);
    }
    dirs
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn is_sf2(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case("sf2")).unwrap_or(false)
}

/// Lists .sf2 files in the given folders (sorted by name within each folder), then adds the
/// configured selection if it is a file elsewhere or a folder containing .sf2 files.
/// Deduplicated by full path.
pub fn discover_in(dirs: &[PathBuf], configured: &str) -> Vec<SoundFontEntry> {
    let mut out: Vec<SoundFontEntry> = Vec::new();
    let mut add = |path: PathBuf| {
        if !out.iter().any(|e| same_path(&e.path, &path)) {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(SoundFontEntry { name, path });
        }
    };
    let scan = |dir: &Path, add: &mut dyn FnMut(PathBuf)| {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_sf2(p)).collect();
        files.sort_by(|a, b| a.to_string_lossy().to_lowercase().cmp(&b.to_string_lossy().to_lowercase()));
        for f in files {
            add(f);
        }
    };
    for d in dirs {
        scan(d, &mut add);
    }
    let configured = configured.trim();
    if !configured.is_empty() && !configured.starts_with('@') {
        let p = PathBuf::from(configured);
        if p.is_dir() {
            scan(&p, &mut add);
        } else if p.is_file() && is_sf2(&p) {
            add(p);
        }
    }
    out
}

pub fn discover(configured: &str) -> Vec<SoundFontEntry> {
    discover_in(&search_dirs(), configured)
}

/// Resolves the stored selection to a SoundFont file.
/// "" or "@weedsgm4_update.sf2" (the original default token) prefers Weeds GM4; "@Yamaha..." prefers
/// Yamaha XG; a path is used if it exists; otherwise the first discovered font. None if nothing exists.
pub fn resolve_selection(selection: &str, fonts: &[SoundFontEntry]) -> Option<PathBuf> {
    let sel = selection.trim();
    let by_stem = |stem: &str| {
        fonts.iter().find(|f| f.name.eq_ignore_ascii_case(stem)).map(|f| f.path.clone())
    };
    if !sel.is_empty() && !sel.starts_with('@') {
        let p = PathBuf::from(sel);
        if p.is_file() {
            return Some(p);
        }
        // stale path: fall through to the default
    }
    if let Some(token) = sel.strip_prefix('@') {
        let stem = Path::new(token).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(p) = by_stem(&stem) {
            return Some(p);
        }
    }
    by_stem("weedsgm4_update").or_else(|| fonts.first().map(|f| f.path.clone()))
}

pub fn missing_soundfont_message() -> String {
    let appdata = appdata_soundfonts().map(|p| p.display().to_string()).unwrap_or_else(|| "%APPDATA%\\1by1\\SoundFonts".into());
    format!("no SoundFont found — put a .sf2 file in the SoundFonts folder next to 1by1.exe or in {appdata}, or choose one in Options")
}

// ---------------------------------------------------------------- SoundFont cache

fn cache() -> &'static Mutex<Option<(PathBuf, Arc<SoundFont>)>> {
    static CACHE: OnceLock<Mutex<Option<(PathBuf, Arc<SoundFont>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Loads a SoundFont, keeping the most recently used one cached (parsing is slow and fonts are large).
pub fn load_soundfont(path: &Path) -> Result<Arc<SoundFont>, String> {
    if let Ok(guard) = cache().lock() {
        if let Some((p, sf)) = guard.as_ref() {
            if same_path(p, path) {
                return Ok(sf.clone());
            }
        }
    }
    let mut file = File::open(path).map_err(|e| format!("cannot open SoundFont {}: {e}", path.display()))?;
    let sf = Arc::new(SoundFont::new(&mut file).map_err(|e| format!("invalid SoundFont {} ({e:?})", path.display()))?);
    if let Ok(mut guard) = cache().lock() {
        *guard = Some((path.to_path_buf(), sf.clone()));
    }
    Ok(sf)
}

// ---------------------------------------------------------------- streaming source

/// Streams a MIDI file rendered through a SoundFont as interleaved stereo f32 at 44.1 kHz.
pub struct MidiSource {
    sound_font: Arc<SoundFont>,
    midi: Arc<MidiFile>,
    sequencer: MidiFileSequencer,
    left: Vec<f32>,
    right: Vec<f32>,
    /// Index of the next sample in the interleaved chunk.
    chunk_pos: usize,
    chunk_len: usize,
    /// Frames emitted so far.
    frame: u64,
    total_frames: u64,
}

impl MidiSource {
    pub fn new(sound_font: Arc<SoundFont>, midi: MidiFile) -> Result<Self, String> {
        let midi = Arc::new(midi);
        let sequencer = build_sequencer(sound_font.clone(), midi.clone(), 0)?;
        let total_frames = (midi_total_duration(&midi).as_secs_f64() * SAMPLE_RATE as f64).round() as u64;
        Ok(Self {
            sound_font,
            midi,
            sequencer,
            left: vec![0.0; CHUNK_FRAMES],
            right: vec![0.0; CHUNK_FRAMES],
            chunk_pos: 0,
            chunk_len: 0,
            frame: 0,
            total_frames,
        })
    }

    pub fn from_file(sound_font: Arc<SoundFont>, path: &Path) -> Result<Self, String> {
        Self::new(sound_font, load_midi_file(path)?)
    }

    fn fill_chunk(&mut self) {
        let remaining = self.total_frames.saturating_sub(self.frame) as usize;
        let frames = remaining.min(CHUNK_FRAMES);
        if frames == 0 {
            self.chunk_len = 0;
            return;
        }
        self.sequencer.render(&mut self.left[..frames], &mut self.right[..frames]);
        self.chunk_pos = 0;
        self.chunk_len = frames * 2;
    }
}

fn build_sequencer(sf: Arc<SoundFont>, midi: Arc<MidiFile>, skip_frames: u64) -> Result<MidiFileSequencer, String> {
    let settings = SynthesizerSettings::new(SAMPLE_RATE as i32);
    let mut synth = Synthesizer::new(&sf, &settings).map_err(|e| format!("synthesizer error ({e:?})"))?;
    synth.set_master_volume(MIDI_MASTER_VOLUME);
    let mut seq = MidiFileSequencer::new(synth);
    seq.play(&midi, false);
    // rustysynth has no seek: replay from the start and render-and-discard up to the target.
    let mut left = vec![0.0; FAST_FORWARD_FRAMES];
    let mut right = vec![0.0; FAST_FORWARD_FRAMES];
    let mut remaining = skip_frames;
    while remaining > 0 {
        let n = remaining.min(FAST_FORWARD_FRAMES as u64) as usize;
        seq.render(&mut left[..n], &mut right[..n]);
        remaining -= n as u64;
    }
    Ok(seq)
}

impl Iterator for MidiSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.chunk_pos >= self.chunk_len {
            self.fill_chunk();
            if self.chunk_len == 0 {
                return None;
            }
        }
        let i = self.chunk_pos;
        let v = if i % 2 == 0 { self.left[i / 2] } else { self.right[i / 2] };
        self.chunk_pos += 1;
        if i % 2 == 1 {
            self.frame += 1;
        }
        Some(v)
    }
}

impl Source for MidiSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        NonZeroU16::new(2).unwrap()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        NonZeroU32::new(SAMPLE_RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(self.total_frames as f64 / SAMPLE_RATE as f64))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let target = ((pos.as_secs_f64() * SAMPLE_RATE as f64).round() as u64).min(self.total_frames);
        let seq = build_sequencer(self.sound_font.clone(), self.midi.clone(), target)
            .map_err(|e| SeekError::Other(Arc::new(std::io::Error::other(e))))?;
        self.sequencer = seq;
        self.frame = target;
        self.chunk_pos = 0;
        self.chunk_len = 0;
        Ok(())
    }
}

/// Builds a minimal format-0 SMF: one note (middle C) held for the given number of ticks at
/// 480 ticks per quarter and the default tempo of 500000 us/quarter.
#[cfg(test)]
pub fn synthetic_midi(note_ticks: u16) -> Vec<u8> {
    let mut track: Vec<u8> = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 60, 100]); // note on
    // variable-length delta
    let mut vlq = Vec::new();
    let mut v = note_ticks as u32;
    vlq.push((v & 0x7f) as u8);
    v >>= 7;
    while v > 0 {
        vlq.push(((v & 0x7f) as u8) | 0x80);
        v >>= 7;
    }
    vlq.reverse();
    track.extend_from_slice(&vlq);
    track.extend_from_slice(&[0x80, 60, 0]); // note off
    track.extend_from_slice(&[0x00, 0xff, 0x2f, 0x00]); // end of track
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&480u16.to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("1by1-midi-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn repo_soundfont() -> Option<PathBuf> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("SoundFonts").join("weedsgm4_update.sf2");
        p.is_file().then_some(p)
    }

    #[test]
    fn midi_duration_probe_includes_release_tail() {
        let d = temp_dir("dur");
        let p = d.join("note.mid");
        std::fs::write(&p, synthetic_midi(480)).unwrap(); // one quarter = 0.5 s
        let dur = probe_midi_duration(&p).expect("duration").as_secs_f64();
        assert!((dur - 2.5).abs() < 0.05, "duration {dur}");
        let bad = d.join("bad.mid");
        std::fs::write(&bad, b"not midi").unwrap();
        assert!(probe_midi_duration(&bad).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rmi_container_is_unwrapped_to_smf() {
        let smf = synthetic_midi(480);
        let mut rmi = Vec::new();
        rmi.extend_from_slice(b"RIFF");
        rmi.extend_from_slice(&0u32.to_le_bytes());
        rmi.extend_from_slice(b"RMID");
        rmi.extend_from_slice(b"data");
        rmi.extend_from_slice(&(smf.len() as u32).to_le_bytes());
        rmi.extend_from_slice(&smf);
        assert_eq!(smf_bytes(rmi), smf);
        assert_eq!(smf_bytes(smf.clone()), smf);
        let midi = load_midi_bytes(smf).unwrap();
        assert!((midi.get_length() - 0.5).abs() < 0.05);
    }

    #[test]
    fn discovery_scans_folders_and_configured_paths() {
        let d = temp_dir("discover");
        let a = d.join("a");
        let b = d.join("b");
        let custom = d.join("custom");
        for x in [&a, &b, &custom] {
            std::fs::create_dir_all(x).unwrap();
        }
        std::fs::write(a.join("Zeta.sf2"), b"x").unwrap();
        std::fs::write(a.join("alpha.SF2"), b"x").unwrap();
        std::fs::write(a.join("readme.txt"), b"x").unwrap();
        std::fs::write(b.join("alpha.sf2"), b"x").unwrap();
        std::fs::write(custom.join("Mine.sf2"), b"x").unwrap();
        let missing = d.join("nope");

        let found = discover_in(&[a.clone(), missing, b.clone()], "");
        let names: Vec<_> = found.iter().map(|f| f.path.clone()).collect();
        assert_eq!(names, vec![a.join("alpha.SF2"), a.join("Zeta.sf2"), b.join("alpha.sf2")]);

        let with_folder = discover_in(&[a.clone()], &custom.display().to_string());
        assert!(with_folder.iter().any(|f| f.name == "Mine"));
        let single = custom.join("Mine.sf2");
        let with_file = discover_in(&[], &single.display().to_string());
        assert_eq!(with_file.len(), 1);

        // selection resolution
        let all = discover_in(&[a.clone(), custom.clone()], "");
        assert_eq!(resolve_selection("", &all), Some(a.join("alpha.SF2")));
        assert_eq!(resolve_selection(&single.display().to_string(), &all), Some(single.clone()));
        assert_eq!(resolve_selection(&d.join("gone.sf2").display().to_string(), &all), Some(a.join("alpha.SF2")));
        assert_eq!(resolve_selection("", &[]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn default_selection_prefers_weeds_gm4_and_honours_bundled_tokens() {
        let fonts = vec![
            SoundFontEntry { name: "Yamaha_XG_Sound_Set".into(), path: PathBuf::from("Yamaha_XG_Sound_Set.sf2") },
            SoundFontEntry { name: "weedsgm4_update".into(), path: PathBuf::from("weedsgm4_update.sf2") },
        ];
        assert_eq!(resolve_selection("", &fonts), Some(PathBuf::from("weedsgm4_update.sf2")));
        assert_eq!(resolve_selection("@Yamaha_XG_Sound_Set.sf2", &fonts), Some(PathBuf::from("Yamaha_XG_Sound_Set.sf2")));
        assert_eq!(display_name(&fonts[1]), "Weeds GM4");
    }

    #[test]
    fn rustysynth_renders_audio_and_seeks() {
        let Some(sf_path) = repo_soundfont() else {
            eprintln!("repo SoundFont not found; skipping render test");
            return;
        };
        let sf = load_soundfont(&sf_path).expect("load soundfont");
        let midi = load_midi_bytes(synthetic_midi(960)).unwrap(); // 1 s note
        let mut src = MidiSource::new(sf, midi).unwrap();
        assert_eq!(src.channels().get(), 2);
        assert_eq!(src.sample_rate().get(), SAMPLE_RATE);
        let total = src.total_duration().unwrap().as_secs_f64();
        assert!((total - 3.0).abs() < 0.05, "total {total}");

        let half_second = SAMPLE_RATE as usize; // samples = 0.5 s stereo
        let first: Vec<f32> = (&mut src).take(half_second).collect();
        let peak = first.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.001, "rendered silence, peak {peak}");
        assert!(first.iter().all(|s| s.is_finite()));

        // seek backwards and forwards
        src.try_seek(Duration::from_millis(100)).unwrap();
        let after: Vec<f32> = (&mut src).take(1000).collect();
        assert_eq!(after.len(), 1000);
        src.try_seek(Duration::from_secs_f64(2.9)).unwrap();
        let rest: Vec<f32> = (&mut src).collect();
        let expected = (0.1 * SAMPLE_RATE as f64) as usize * 2;
        assert!((rest.len() as isize - expected as isize).abs() <= 4, "rest {} expected {expected}", rest.len());
        assert!((&mut src).next().is_none());
    }
}
