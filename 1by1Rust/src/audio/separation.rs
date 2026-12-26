//! High-performance offline Vocal / Instrumental stem separation via Demucs ONNX
//! (htdemucs_ft_vocals.onnx), ported from 1by1Player/Separation/.
//!
//! Performance highlights:
//! - Dynamic ONNX Runtime loading (DirectML GPU EP tried first on Windows with automatic
//!   graceful fallback to optimized multi-core CPU: Level3 graph opt, physical-core intra
//!   threads, inter_threads = 1, CPU memory arena disabled to keep peak RAM lean).
//! - Pre-allocated reusable chunk buffers and zero-copy ORT tensor views (no per-chunk
//!   heap allocations).
//! - N/6 overlap-add with symmetric linear crossfade (~10% fewer inferences than N/4).
//! - Fast-path skips resampling when input is already 44.1 kHz.
//! - Only computes and encodes the user-selected stem(s): Vocals only, Instrumental only, or Both.
//! - Encodes 320 kbps stereo MP3 via dynamic libmp3lame.64.dll (matching C#), with pure-Rust
//!   16-bit PCM WAV fallback if libmp3lame is absent.

use crate::source::is_midi_file;
use rodio::Source;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

pub const MODEL_FILE_NAME: &str = "htdemucs_ft_vocals.onnx";
pub const MODEL_SAMPLE_RATE: u32 = 44_100;
pub const SEGMENT_SAMPLES: usize = 343_980; // 7.8 s @ 44.1 kHz
const VOCALS_ROW: usize = 3;
const MP3_BITRATE_KBPS: i32 = 320;

/// Which stem file(s) the user wants to export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemSelection {
    VocalsOnly,
    InstrumentalOnly,
    Both,
}

impl StemSelection {
    pub fn wants_vocals(self) -> bool {
        matches!(self, StemSelection::VocalsOnly | StemSelection::Both)
    }

    pub fn wants_instrumental(self) -> bool {
        matches!(self, StemSelection::InstrumentalOnly | StemSelection::Both)
    }

    pub fn label(self) -> &'static str {
        match self {
            StemSelection::VocalsOnly => "Vocals only",
            StemSelection::InstrumentalOnly => "Instrumental only",
            StemSelection::Both => "Both (Vocals + Instrumental)",
        }
    }
}

/// Completed export summary.
#[derive(Clone, Debug)]
pub struct SeparationOutcome {
    pub written_paths: Vec<PathBuf>,
    pub provider: &'static str,
    pub elapsed_secs: f32,
    #[allow(dead_code)]
    pub audio_secs: f32,
}

/// Live handle for a running background stem-separation job (polled by the UI).
pub struct SeparationJob {
    pub track_name: String,
    pub selection: StemSelection,
    progress_bps: Arc<AtomicU32>,
    stage: Arc<Mutex<String>>,
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<SeparationOutcome, String>>>>,
}

impl SeparationJob {
    pub fn progress(&self) -> f32 {
        (self.progress_bps.load(Ordering::Relaxed) as f32 / 10_000.0).clamp(0.0, 1.0)
    }

    pub fn stage(&self) -> String {
        self.stage.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn take_result(&self) -> Option<Result<SeparationOutcome, String>> {
        self.result.lock().ok().and_then(|mut g| g.take())
    }
}

// ---------------------------------------------------------------- model & DLL discovery

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("1by1"));
        }
        dirs.push(PathBuf::from(r"D:\release"));
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".config").join("1by1"));
        }
    }
    dirs
}

fn find_in_candidates(file_name: &str) -> Option<PathBuf> {
    for dir in candidate_dirs() {
        let p = dir.join(file_name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Locates htdemucs_ft_vocals.onnx next to the exe, in %APPDATA%\1by1, or in D:\release.
pub fn find_model_path() -> Option<PathBuf> {
    find_in_candidates(MODEL_FILE_NAME)
}

/// True when the Demucs ONNX model is present on disk (gates the context-menu action).
pub fn is_available() -> bool {
    find_model_path().is_some()
}

/// Preferred output file extension ("mp3" when libmp3lame.64.dll is present, else "wav").
pub fn preferred_extension() -> &'static str {
    if find_lame_dll().is_some() { "mp3" } else { "wav" }
}

pub fn find_ort_dll() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        find_in_candidates("onnxruntime.dll")
    }
    #[cfg(not(windows))]
    {
        find_in_candidates("libonnxruntime.so")
    }
}

pub fn find_lame_dll() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        find_in_candidates("libmp3lame.64.dll")
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Computes the output stem path(s) in the same folder as input.
/// Uses .mp3 when mp3 is true, otherwise .wav.
pub fn stem_output_paths(input: &Path, selection: StemSelection, mp3: bool) -> (Option<PathBuf>, Option<PathBuf>) {
    let dir = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "track".into());
    let ext = if mp3 { "mp3" } else { "wav" };
    let vocals = selection.wants_vocals().then(|| dir.join(format!("{stem}_vocals.{ext}")));
    let inst = selection.wants_instrumental().then(|| dir.join(format!("{stem}_instrumentals.{ext}")));
    (vocals, inst)
}

// ---------------------------------------------------------------- StemModel trait & ORT backend

pub trait StemModel {
    fn segment_samples(&self) -> usize;
    fn provider_name(&self) -> &'static str;
    /// Runs vocal extraction on a planar-stereo slice of length 2 * segment_samples
    /// ([L0..Ln, R0..Rn]) and writes the vocals stem into out_l and out_r (each length n).
    fn run_vocals_into(&mut self, input_planar: &[f32], out_l: &mut [f32], out_r: &mut [f32]) -> Result<(), String>;
}

static ORT_ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn ort_environment() -> Result<&'static ort::environment::Environment, String> {
    match ORT_ENV.get_or_init(|| {
        let builder = if let Some(dll) = find_ort_dll() {
            ort::init_from(&dll).map_err(|e| format!("Failed to load {}: {e}", dll.display()))?
        } else {
            ort::init_from("onnxruntime.dll")
                .map_err(|e| format!("onnxruntime.dll not found next to 1by1.exe or on PATH: {e}"))?
        };
        builder.build().map_err(|e| format!("Failed to initialize ONNX Runtime: {e}"))
    }) {
        Ok(env) => Ok(env),
        Err(e) => Err(e.clone()),
    }
}

pub struct OnnxStemModel {
    session: ort::session::Session,
    segment_samples: usize,
    provider: &'static str,
}

impl OnnxStemModel {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        use ort::ep::ExecutionProvider;
        let env = ort_environment()?;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);

        let build_session = |try_dml: bool| -> Result<ort::session::Session, ort::Error> {
            let mut b = ort::session::Session::builder(env)?
                .with_optimization_level(ort::session::builder::GraphOptimizationLevel::All)?
                .with_intra_threads(threads)?
                .with_inter_threads(1)?
                .with_memory_pattern(true)?;

            // Disable CPU memory arena to keep peak working set lean (~1 GB instead of ~5.6 GB
            // with htdemucs transformer activations), matching C# OnnxStemModel.cs.
            let cpu_ep = ort::ep::CPU::default().with_arena_allocator(false).build();
            if try_dml {
                let dml_ep = ort::ep::DirectML::default().build();
                b = b.with_execution_providers([dml_ep, cpu_ep])?;
            } else {
                b = b.with_execution_providers([cpu_ep])?;
            }
            b.commit_from_file(model_path)
        };

        let dml_available = ort::ep::DirectML::is_available().unwrap_or(false);
        let (session, provider) = if dml_available {
            match build_session(true) {
                Ok(s) => (s, "DirectML"),
                Err(_) => (
                    build_session(false).map_err(|e| format!("Failed to load Demucs model: {e}"))?,
                    "CPU",
                ),
            }
        } else {
            (
                build_session(false).map_err(|e| format!("Failed to load Demucs model: {e}"))?,
                "CPU",
            )
        };

        Ok(Self { session, segment_samples: SEGMENT_SAMPLES, provider })
    }
}

impl StemModel for OnnxStemModel {
    fn segment_samples(&self) -> usize {
        self.segment_samples
    }

    fn provider_name(&self) -> &'static str {
        self.provider
    }

    fn run_vocals_into(&mut self, input_planar: &[f32], out_l: &mut [f32], out_r: &mut [f32]) -> Result<(), String> {
        let n = self.segment_samples;
        debug_assert_eq!(input_planar.len(), 2 * n);
        debug_assert_eq!(out_l.len(), n);
        debug_assert_eq!(out_r.len(), n);

        let input_tensor = ort::value::TensorRef::from_array_view(([1usize, 2, n], input_planar))
            .map_err(|e| format!("Failed to create input tensor: {e}"))?;
        let outputs = self
            .session
            .run(ort::inputs!["mix" => input_tensor])
            .map_err(|e| format!("ONNX inference failed: {e}"))?;
        let (_shape, stems) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Failed to extract stems tensor: {e}"))?;

        let vocal_base = VOCALS_ROW * 2 * n;
        if stems.len() < vocal_base + 2 * n {
            return Err(format!("Unexpected stems tensor length: {}", stems.len()));
        }
        out_l.copy_from_slice(&stems[vocal_base..vocal_base + n]);
        out_r.copy_from_slice(&stems[vocal_base + n..vocal_base + 2 * n]);
        Ok(())
    }
}

// ---------------------------------------------------------------- SegmentedVocalExtractor & resampling

/// Linear per-channel resampler (skipped completely when input is already 44.1 kHz).
pub fn resample_channel(src: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate || src.is_empty() || from_rate == 0 || to_rate == 0 {
        return src.to_vec();
    }
    let out_len = ((src.len() as u64) * (to_rate as u64) / (from_rate as u64)).max(1) as usize;
    let mut dst = Vec::with_capacity(out_len);
    let ratio = (from_rate as f64) / (to_rate as f64);
    let last = src.len() - 1;
    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let idx = (pos as usize).min(last);
        let frac = (pos - idx as f64) as f32;
        let a = src[idx];
        let b = if idx < last { src[idx + 1] } else { a };
        dst.push(a + (b - a) * frac);
    }
    dst
}

/// Chunked overlap-add vocal extractor over planar-stereo 44.1 kHz audio.
/// Uses overlap = N/6, stride = N - overlap, symmetric linear fade-in/out window,
/// and pre-allocated reusable buffers for minimal heap overhead.
pub fn extract_vocals_segmented<M: StemModel>(
    model: &mut M,
    planar_l: &[f32],
    planar_r: &[f32],
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let total = planar_l.len().min(planar_r.len());
    if total == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let n = model.segment_samples();
    let overlap = (n / 6).max(1).min(n / 2);
    let stride = (n - overlap).max(1);
    let n_chunks = ((total + stride - 1) / stride).max(1);

    let mut window = vec![1.0f32; n];
    for i in 0..overlap {
        let f = (i + 1) as f32 / (overlap + 1) as f32;
        window[i] = f;
        window[n - 1 - i] = f;
    }

    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let mut weight = vec![0.0f32; total];

    let mut seg_in = vec![0.0f32; 2 * n];
    let mut voc_l = vec![0.0f32; n];
    let mut voc_r = vec![0.0f32; n];

    for ci in 0..n_chunks {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let start = ci * stride;
        if start >= total {
            break;
        }
        let len = n.min(total - start);

        seg_in[..len].copy_from_slice(&planar_l[start..start + len]);
        if len < n {
            seg_in[len..n].fill(0.0);
        }
        seg_in[n..n + len].copy_from_slice(&planar_r[start..start + len]);
        if len < n {
            seg_in[n + len..2 * n].fill(0.0);
        }

        model.run_vocals_into(&seg_in, &mut voc_l, &mut voc_r)?;

        let ol = &mut out_l[start..start + len];
        let or = &mut out_r[start..start + len];
        let wt = &mut weight[start..start + len];
        for i in 0..len {
            let w = window[i];
            ol[i] += voc_l[i] * w;
            or[i] += voc_r[i] * w;
            wt[i] += w;
        }

        on_progress(ci + 1, n_chunks);
    }

    for i in 0..total {
        let inv = 1.0 / weight[i].max(1e-8);
        out_l[i] *= inv;
        out_r[i] *= inv;
    }
    Ok((out_l, out_r))
}

/// Runs vocal separation on an interleaved f32 mix at arbitrary (sample_rate, channels)
/// and returns the isolated vocal at the EXACT same interleaved length, sample rate, and channel count.
pub fn separate_interleaved<M: StemModel>(
    mix: &[f32],
    sample_rate: u32,
    channels: u16,
    model: &mut M,
    cancel: &AtomicBool,
    on_progress: impl FnMut(usize, usize),
) -> Result<Vec<f32>, String> {
    let ch = (channels as usize).max(1);
    let frames = mix.len() / ch;
    if frames == 0 {
        return Ok(Vec::new());
    }

    let mut l = Vec::with_capacity(frames);
    let mut r = Vec::with_capacity(frames);
    if ch == 1 {
        l.extend_from_slice(&mix[..frames]);
        r.extend_from_slice(&mix[..frames]);
    } else {
        for f in 0..frames {
            l.push(mix[f * ch]);
            r.push(mix[f * ch + 1]);
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    let (l44, r44) = if sample_rate == MODEL_SAMPLE_RATE {
        (l, r)
    } else {
        (
            resample_channel(&l, sample_rate, MODEL_SAMPLE_RATE),
            resample_channel(&r, sample_rate, MODEL_SAMPLE_RATE),
        )
    };

    let (vl44, vr44) = extract_vocals_segmented(model, &l44, &r44, cancel, on_progress)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    let (vl, vr) = if sample_rate == MODEL_SAMPLE_RATE {
        (vl44, vr44)
    } else {
        (
            resample_channel(&vl44, MODEL_SAMPLE_RATE, sample_rate),
            resample_channel(&vr44, MODEL_SAMPLE_RATE, sample_rate),
        )
    };

    let mut out = vec![0.0f32; mix.len()];
    if ch == 1 {
        for f in 0..frames {
            let lv = vl.get(f).copied().unwrap_or(0.0);
            let rv = vr.get(f).copied().unwrap_or(0.0);
            out[f] = 0.5 * (lv + rv);
        }
    } else {
        for f in 0..frames {
            out[f * ch] = vl.get(f).copied().unwrap_or(0.0);
            out[f * ch + 1] = vr.get(f).copied().unwrap_or(0.0);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- audio decoding

pub fn decode_audio_to_f32(path: &Path, soundfont: &str) -> Result<(Vec<f32>, u32, u16), String> {
    if is_midi_file(path) {
        let fonts = crate::audio::midi::discover(soundfont);
        let sf_path = crate::audio::midi::resolve_selection(soundfont, &fonts)
            .ok_or_else(crate::audio::midi::missing_soundfont_message)?;
        let sf = crate::audio::midi::load_soundfont(&sf_path)?;
        let src = crate::audio::midi::MidiSource::from_file(sf, path)?;
        let sr = src.sample_rate().get();
        let ch = src.channels().get();
        let samples: Vec<f32> = src.collect();
        return Ok((samples, sr, ch));
    }
    let decoder = crate::audio::rodio_engine::open_decoder(path)
        .map_err(|e| format!("Could not decode {}: {e}", path.display()))?;
    let sr = decoder.sample_rate().get();
    let ch = decoder.channels().get();
    let samples: Vec<f32> = decoder.collect();
    if samples.is_empty() {
        return Err("Decoded audio is empty".into());
    }
    Ok((samples, sr, ch))
}

// ---------------------------------------------------------------- MP3 (libmp3lame) & WAV encoding

#[inline]
fn f32_to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Pure-Rust 16-bit PCM WAV writer (fallback when libmp3lame.64.dll is not present, and used in tests).
pub fn write_wav_pcm16(path: &Path, interleaved: &[f32], sample_rate: u32, channels: u16) -> Result<(), String> {
    let ch = channels.max(1);
    let data_bytes = (interleaved.len() * 2) as u32;
    let byte_rate = sample_rate * (ch as u32) * 2;
    let block_align = ch * 2;
    let file = File::create(path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    let mut w = BufWriter::with_capacity(64 * 1024, file);
    w.write_all(b"RIFF").map_err(|e| e.to_string())?;
    w.write_all(&(36u32.saturating_add(data_bytes)).to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(b"WAVEfmt ").map_err(|e| e.to_string())?;
    w.write_all(&16u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&1u16.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&ch.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&sample_rate.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&byte_rate.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&block_align.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&16u16.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(b"data").map_err(|e| e.to_string())?;
    w.write_all(&data_bytes.to_le_bytes()).map_err(|e| e.to_string())?;
    for &s in interleaved {
        w.write_all(&f32_to_i16(s).to_le_bytes()).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())
}

#[cfg(windows)]
mod lame {
    use super::f32_to_i16;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::path::Path;

    type LameInitFn = unsafe extern "C" fn() -> *mut c_void;
    type LameSetIntFn = unsafe extern "C" fn(*mut c_void, i32) -> i32;
    type LameInitParamsFn = unsafe extern "C" fn(*mut c_void) -> i32;
    type LameEncodeInterleavedFn = unsafe extern "C" fn(*mut c_void, *const i16, i32, *mut u8, i32) -> i32;
    type LameFlushFn = unsafe extern "C" fn(*mut c_void, *mut u8, i32) -> i32;
    type LameCloseFn = unsafe extern "C" fn(*mut c_void) -> i32;

    pub fn encode_mp3(
        dll_path: &Path,
        out_path: &Path,
        interleaved: &[f32],
        sample_rate: u32,
        channels: u16,
        bitrate_kbps: i32,
    ) -> Result<(), String> {
        let lib = unsafe { libloading::Library::new(dll_path) }
            .map_err(|e| format!("Failed to load {}: {e}", dll_path.display()))?;
        unsafe {
            let lame_init: libloading::Symbol<LameInitFn> =
                lib.get(b"lame_init\0").map_err(|e| e.to_string())?;
            let set_ch: libloading::Symbol<LameSetIntFn> =
                lib.get(b"lame_set_num_channels\0").map_err(|e| e.to_string())?;
            let set_sr: libloading::Symbol<LameSetIntFn> =
                lib.get(b"lame_set_in_samplerate\0").map_err(|e| e.to_string())?;
            let set_vbr: libloading::Symbol<LameSetIntFn> =
                lib.get(b"lame_set_VBR\0").map_err(|e| e.to_string())?;
            let set_brate: libloading::Symbol<LameSetIntFn> =
                lib.get(b"lame_set_brate\0").map_err(|e| e.to_string())?;
            let set_qual: libloading::Symbol<LameSetIntFn> =
                lib.get(b"lame_set_quality\0").map_err(|e| e.to_string())?;
            let init_params: libloading::Symbol<LameInitParamsFn> =
                lib.get(b"lame_init_params\0").map_err(|e| e.to_string())?;
            let encode_buf: libloading::Symbol<LameEncodeInterleavedFn> =
                lib.get(b"lame_encode_buffer_interleaved\0").map_err(|e| e.to_string())?;
            let flush: libloading::Symbol<LameFlushFn> =
                lib.get(b"lame_encode_flush\0").map_err(|e| e.to_string())?;
            let close: libloading::Symbol<LameCloseFn> =
                lib.get(b"lame_close\0").map_err(|e| e.to_string())?;

            let g = lame_init();
            if g.is_null() {
                return Err("lame_init returned null".into());
            }
            struct Guard<'a>(*mut c_void, &'a libloading::Symbol<'a, LameCloseFn>);
            impl Drop for Guard<'_> {
                fn drop(&mut self) {
                    unsafe {
                        (self.1)(self.0);
                    }
                }
            }
            let _guard = Guard(g, &close);

            set_ch(g, 2);
            set_sr(g, sample_rate as i32);
            set_vbr(g, 0);
            set_brate(g, bitrate_kbps);
            set_qual(g, 3);
            if init_params(g) < 0 {
                return Err("lame_init_params failed".into());
            }

            let ch = (channels as usize).max(1);
            let total_frames = interleaved.len() / ch;
            const CHUNK: usize = 8192;
            let mut pcm = vec![0i16; CHUNK * 2];
            let mut mp3 = vec![0u8; (CHUNK * 5 / 4) + 7200];

            let file = File::create(out_path).map_err(|e| format!("Could not create {}: {e}", out_path.display()))?;
            let mut w = BufWriter::with_capacity(64 * 1024, file);

            let mut off = 0usize;
            while off < total_frames {
                let fr = CHUNK.min(total_frames - off);
                for f in 0..fr {
                    let si = (off + f) * ch;
                    let lv = interleaved[si];
                    let rv = if ch >= 2 { interleaved[si + 1] } else { lv };
                    pcm[f * 2] = f32_to_i16(lv);
                    pcm[f * 2 + 1] = f32_to_i16(rv);
                }
                let n = encode_buf(g, pcm.as_ptr(), fr as i32, mp3.as_mut_ptr(), mp3.len() as i32);
                if n < 0 {
                    return Err(format!("lame_encode_buffer_interleaved failed ({n})"));
                }
                if n > 0 {
                    w.write_all(&mp3[..n as usize]).map_err(|e| e.to_string())?;
                }
                off += fr;
            }
            let fl = flush(g, mp3.as_mut_ptr(), mp3.len() as i32);
            if fl > 0 {
                w.write_all(&mp3[..fl as usize]).map_err(|e| e.to_string())?;
            }
            w.flush().map_err(|e| e.to_string())
        }
    }
}

fn write_stem(
    path: &Path,
    interleaved: &[f32],
    sample_rate: u32,
    channels: u16,
    lame_dll: Option<&Path>,
) -> Result<(), String> {
    #[cfg(windows)]
    if let Some(dll) = lame_dll {
        return lame::encode_mp3(dll, path, interleaved, sample_rate, channels, MP3_BITRATE_KBPS);
    }
    #[cfg(not(windows))]
    let _ = lame_dll;
    write_wav_pcm16(path, interleaved, sample_rate, channels)
}

// ---------------------------------------------------------------- End-to-end background job

/// Spawns offline stem separation on a dedicated background thread so the UI stays responsive
/// and live playback never stutters.
pub fn start_separation_job(input_path: PathBuf, selection: StemSelection, soundfont: String) -> SeparationJob {
    let track_name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Track".into());
    let progress_bps = Arc::new(AtomicU32::new(0));
    let stage = Arc::new(Mutex::new("Decoding audio…".to_string()));
    let cancel = Arc::new(AtomicBool::new(false));
    let result = Arc::new(Mutex::new(None));

    let p_bg = progress_bps.clone();
    let s_bg = stage.clone();
    let c_bg = cancel.clone();
    let r_bg = result.clone();

    std::thread::Builder::new()
        .name("1by1-stem-sep".into())
        .spawn(move || {
            let outcome = run_separation(&input_path, selection, &soundfont, &p_bg, &s_bg, &c_bg);
            if let Ok(mut guard) = r_bg.lock() {
                *guard = Some(outcome);
            }
        })
        .expect("spawn stem separation thread");

    SeparationJob { track_name, selection, progress_bps, stage, cancel, result }
}

pub fn run_separation(
    input_path: &Path,
    selection: StemSelection,
    soundfont: &str,
    progress_bps: &AtomicU32,
    stage: &Mutex<String>,
    cancel: &AtomicBool,
) -> Result<SeparationOutcome, String> {
    let started = Instant::now();
    let set_stage = |msg: String| {
        if let Ok(mut s) = stage.lock() {
            *s = msg;
        }
    };

    let model_path = find_model_path().ok_or_else(|| format!("{MODEL_FILE_NAME} not found"))?;
    let lame_dll = find_lame_dll();
    let use_mp3 = lame_dll.is_some();
    let (vocals_path, inst_path) = stem_output_paths(input_path, selection, use_mp3);

    set_stage("Decoding audio…".into());
    progress_bps.store(200, Ordering::Relaxed);
    let (mix, sample_rate, channels) = decode_audio_to_f32(input_path, soundfont)?;
    let audio_secs = (mix.len() / (channels as usize).max(1)) as f32 / (sample_rate.max(1) as f32);
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    set_stage("Loading Demucs model…".into());
    progress_bps.store(500, Ordering::Relaxed);
    let mut model = OnnxStemModel::load(&model_path)?;
    let provider = model.provider_name();

    set_stage(format!("Separating stems ({provider})…"));
    let vocal = separate_interleaved(&mix, sample_rate, channels, &mut model, cancel, |done, total| {
        let frac = (done as f32) / (total.max(1) as f32);
        let bps = 500 + (frac * 8500.0).round() as u32;
        progress_bps.store(bps.min(9000), Ordering::Relaxed);
        set_stage(format!("Separating stems ({done}/{total})…"));
    })?;
    drop(model);

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    let mut written_paths = Vec::new();
    if let Some(vp) = vocals_path {
        set_stage("Encoding vocals…".into());
        progress_bps.store(9200, Ordering::Relaxed);
        write_stem(&vp, &vocal, sample_rate, channels, lame_dll.as_deref())?;
        written_paths.push(vp);
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    if let Some(ip) = inst_path {
        set_stage("Encoding instrumental…".into());
        progress_bps.store(9600, Ordering::Relaxed);
        let mut instrumental = Vec::with_capacity(mix.len());
        for (&m, &v) in mix.iter().zip(vocal.iter()) {
            instrumental.push((m - v).clamp(-1.0, 1.0));
        }
        write_stem(&ip, &instrumental, sample_rate, channels, lame_dll.as_deref())?;
        written_paths.push(ip);
    }

    progress_bps.store(10_000, Ordering::Relaxed);
    set_stage("Done".into());
    Ok(SeparationOutcome {
        written_paths,
        provider,
        elapsed_secs: started.elapsed().as_secs_f32(),
        audio_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ScaleModel {
        seg: usize,
        gain: f32,
        calls: usize,
    }

    impl StemModel for ScaleModel {
        fn segment_samples(&self) -> usize {
            self.seg
        }
        fn provider_name(&self) -> &'static str {
            "Mock"
        }
        fn run_vocals_into(&mut self, input_planar: &[f32], out_l: &mut [f32], out_r: &mut [f32]) -> Result<(), String> {
            self.calls += 1;
            let n = self.seg;
            for i in 0..n {
                out_l[i] = input_planar[i] * self.gain;
                out_r[i] = input_planar[n + i] * self.gain;
            }
            Ok(())
        }
    }

    #[test]
    fn segmented_overlap_add_reconstructs_exact_signal_across_multiple_chunks() {
        let mut model = ScaleModel { seg: 600, gain: 0.4, calls: 0 };
        let total = 1537;
        let l: Vec<f32> = (0..total).map(|i| ((i as f32) * 0.03).sin()).collect();
        let r: Vec<f32> = (0..total).map(|i| ((i as f32) * 0.05).cos()).collect();
        let cancel = AtomicBool::new(false);
        let mut last_progress = (0, 0);

        let (ol, or) = extract_vocals_segmented(&mut model, &l, &r, &cancel, |d, t| {
            last_progress = (d, t);
        })
        .unwrap();

        assert!(model.calls >= 3);
        assert_eq!(last_progress.0, last_progress.1);
        assert_eq!(ol.len(), total);
        assert_eq!(or.len(), total);
        for i in 0..total {
            assert!((ol[i] - l[i] * 0.4).abs() < 1e-5, "left mismatch at {i}");
            assert!((or[i] - r[i] * 0.4).abs() < 1e-5, "right mismatch at {i}");
        }
    }

    #[test]
    fn segmented_extractor_respects_cancellation_immediately() {
        let mut model = ScaleModel { seg: 600, gain: 0.5, calls: 0 };
        let l = vec![0.5f32; 2000];
        let r = vec![0.5f32; 2000];
        let cancel = AtomicBool::new(true);
        let err = extract_vocals_segmented(&mut model, &l, &r, &cancel, |_, _| {}).unwrap_err();
        assert_eq!(err, "Cancelled");
        assert_eq!(model.calls, 0);
    }

    #[test]
    fn resampler_round_trip_preserves_length_and_low_freq_wave() {
        let sr_in = 48_000u32;
        let len = 4800usize;
        let src: Vec<f32> = (0..len)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * (i as f32) / (sr_in as f32)).sin())
            .collect();
        let up = resample_channel(&src, sr_in, MODEL_SAMPLE_RATE);
        let back = resample_channel(&up, MODEL_SAMPLE_RATE, sr_in);
        assert!((back.len() as isize - len as isize).abs() <= 2);
        for i in 20..(len.min(back.len()) - 20) {
            assert!((back[i] - src[i]).abs() < 0.02, "sample {i}: {} vs {}", back[i], src[i]);
        }
        assert_eq!(resample_channel(&src, 44_100, 44_100), src);
    }

    #[test]
    fn stem_output_paths_respect_selection_and_extension() {
        let input = Path::new(r"E:\Music\My Song.flac");
        let (v, i) = stem_output_paths(input, StemSelection::VocalsOnly, true);
        assert_eq!(v.unwrap(), PathBuf::from(r"E:\Music\My Song_vocals.mp3"));
        assert!(i.is_none());

        let (v, i) = stem_output_paths(input, StemSelection::InstrumentalOnly, false);
        assert!(v.is_none());
        assert_eq!(i.unwrap(), PathBuf::from(r"E:\Music\My Song_instrumentals.wav"));

        let (v, i) = stem_output_paths(input, StemSelection::Both, true);
        assert_eq!(v.unwrap(), PathBuf::from(r"E:\Music\My Song_vocals.mp3"));
        assert_eq!(i.unwrap(), PathBuf::from(r"E:\Music\My Song_instrumentals.mp3"));
    }

    #[test]
    fn separate_interleaved_handles_mono_and_stereo_exact_length() {
        let mut model = ScaleModel { seg: 300, gain: 0.25, calls: 0 };
        let cancel = AtomicBool::new(false);
        let mono: Vec<f32> = (0..750).map(|i| ((i as f32) * 0.02).sin()).collect();
        let out_m = separate_interleaved(&mono, 44_100, 1, &mut model, &cancel, |_, _| {}).unwrap();
        assert_eq!(out_m.len(), mono.len());
        for i in 0..mono.len() {
            assert!((out_m[i] - mono[i] * 0.25).abs() < 1e-5);
        }
        let stereo = vec![0.4f32; 1000];
        let out_s = separate_interleaved(&stereo, 48_000, 2, &mut model, &cancel, |_, _| {}).unwrap();
        assert_eq!(out_s.len(), stereo.len());
    }

    #[test]
    fn wav_writer_creates_valid_decodable_audio() {
        let dir = std::env::temp_dir().join(format!("1by1-wav-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("tone.wav");
        let samples: Vec<f32> = (0..4410 * 2).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        write_wav_pcm16(&p, &samples, 44_100, 2).unwrap();
        let (decoded, sr, ch) = decode_audio_to_f32(&p, "").unwrap();
        assert_eq!(sr, 44_100);
        assert_eq!(ch, 2);
        assert_eq!(decoded.len(), samples.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "real Demucs model benchmark (run explicitly with --ignored --nocapture)"]
    fn benchmark_real_demucs_model_on_short_audio() {
        let Some(model) = find_model_path() else {
            println!("No Demucs model found; skipping benchmark");
            return;
        };
        println!("Found model: {}", model.display());
        println!("Found ORT DLL: {:?}", find_ort_dll());
        println!("Found LAME DLL: {:?}", find_lame_dll());

        let dir = std::env::temp_dir().join(format!("1by1-demucs-bench-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let input = dir.join("bench_10s.wav");
        // Generate 10 seconds of stereo 44.1 kHz synthetic audio (2 Demucs chunks)
        let frames = 44_100 * 10;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = (i as f32) / 44_100.0;
            let s = 0.25 * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
                + 0.15 * (2.0 * std::f32::consts::PI * 880.0 * t).sin();
            samples.push(s);
            samples.push(s * 0.9);
        }
        write_wav_pcm16(&input, &samples, 44_100, 2).unwrap();

        let progress = AtomicU32::new(0);
        let stage = Mutex::new(String::new());
        let cancel = AtomicBool::new(false);

        let outcome = run_separation(&input, StemSelection::Both, "", &progress, &stage, &cancel).unwrap();
        let rtf = outcome.audio_secs / outcome.elapsed_secs.max(0.001);
        println!(
            "BENCHMARK OK: provider={} audio={:.2}s elapsed={:.2}s speed={:.2}x realtime, files={:?}",
            outcome.provider, outcome.audio_secs, outcome.elapsed_secs, rtf, outcome.written_paths
        );
        assert_eq!(outcome.written_paths.len(), 2);
        for p in &outcome.written_paths {
            let meta = std::fs::metadata(p).unwrap();
            assert!(meta.len() > 10_000, "output file too small: {}", p.display());
            // Verify it decodes back cleanly!
            let (dec, sr, ch) = decode_audio_to_f32(p, "").unwrap();
            assert_eq!(sr, 44_100);
            assert_eq!(ch, 2);
            assert!(dec.len() > 44_100 * 8);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
