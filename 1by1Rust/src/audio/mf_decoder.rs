//! Windows Media Foundation fallback decoder (built into Windows, no external DLLs).
//!
//! Used when Symphonia cannot open a file: WMA/ASF, Opus in Ogg/WebM, HE-AAC or unusual
//! MP4 atoms, AC-3, badly muxed files, etc. The OS codecs decode the file to 32-bit float
//! PCM (or 16-bit PCM), which is then fed into the normal playback pipeline (read-ahead
//! buffer -> speed/pitch -> EQ -> volume), so seeking, duration and progress work exactly
//! as for Symphonia-decoded files.
//!
//! COM apartment rule: Media Foundation objects are created, used and released on one
//! thread. The reader is therefore opened lazily on the thread that first reads samples
//! (the read-ahead producer thread during playback), never on the UI thread that opens the
//! track. The format (channels, sample rate, duration) is probed once at open time on a
//! short-lived MTA worker thread whose objects are released before it exits.

use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, SampleRate};
use std::collections::VecDeque;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};

const HNS_PER_SEC: f64 = 10_000_000.0;
/// Give up on a stream that keeps returning empty reads without ever signalling EOS.
const MAX_EMPTY_READS: u32 = 512;

fn mf_startup() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok() })
}

/// Initializes COM as MTA on the current thread (balanced on drop when we initialized it).
struct ComInit {
    uninit: bool,
}

impl ComInit {
    fn new() -> Self {
        // S_OK / S_FALSE: usable and balanced by CoUninitialize.
        // RPC_E_CHANGED_MODE: the thread is STA; synchronous MF reads still work there.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self { uninit: hr.is_ok() }
    }
}

impl Drop for ComInit {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PcmKind {
    F32,
    I16,
}

struct Reader {
    _com: ComInit,
    reader: IMFSourceReader,
    stream: u32,
    kind: PcmKind,
}

impl Reader {
    fn open(path: &Path) -> Result<(Self, u32, u32, Option<Duration>), String> {
        if !mf_startup() {
            return Err("Media Foundation is not available".into());
        }
        let com = ComInit::new();
        unsafe {
            let url = windows::core::HSTRING::from(path.as_os_str());
            let reader = MFCreateSourceReaderFromURL(&url, None)
                .map_err(|e| format!("Media Foundation cannot open this file ({e})"))?;
            let all = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let _ = reader.SetStreamSelection(all, false);
            reader
                .SetStreamSelection(stream, true)
                .map_err(|e| format!("Media Foundation found no audio stream ({e})"))?;

            // Ask for float PCM; fall back to 16-bit PCM if the decoder refuses float.
            let set = |subtype: &windows::core::GUID| -> windows::core::Result<()> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                reader.SetCurrentMediaType(stream, None, &t)
            };
            if set(&MFAudioFormat_Float).is_err() {
                set(&MFAudioFormat_PCM)
                    .map_err(|e| format!("Media Foundation cannot decode this audio ({e})"))?;
            }

            let current = reader.GetCurrentMediaType(stream).map_err(|e| e.to_string())?;
            let channels = current.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
            let rate = current.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
            let bits = current.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(0);
            let subtype = current.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default();
            let kind = if subtype == MFAudioFormat_Float {
                PcmKind::F32
            } else if subtype == MFAudioFormat_PCM && bits == 16 {
                PcmKind::I16
            } else {
                return Err(format!("Media Foundation returned an unsupported PCM format ({bits}-bit)"));
            };
            if channels == 0 || rate == 0 || channels > u16::MAX as u32 {
                return Err("Media Foundation returned an invalid audio format".into());
            }
            let duration = duration_of(&reader);
            Ok((Self { _com: com, reader, stream, kind }, channels, rate, duration))
        }
    }

    /// Reads the next decoded buffer. Ok(None) = end of stream.
    fn read(&mut self) -> Result<Option<Vec<f32>>, String> {
        let mut empty = 0u32;
        loop {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            unsafe {
                self.reader
                    .ReadSample(self.stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                    .map_err(|e| format!("Media Foundation read failed ({e})"))?;
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err("Media Foundation reported a stream error".into());
            }
            if let Some(sample) = sample {
                let data = unsafe { sample_to_f32(&sample, self.kind) }?;
                if !data.is_empty() {
                    return Ok(Some(data));
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
            empty += 1;
            if empty > MAX_EMPTY_READS {
                return Ok(None);
            }
        }
    }

    fn seek(&mut self, pos: Duration) -> Result<(), String> {
        unsafe {
            let mut var = PROPVARIANT::default();
            {
                let inner = &mut *var.Anonymous.Anonymous;
                inner.vt = VT_I8;
                inner.Anonymous.hVal = (pos.as_secs_f64() * HNS_PER_SEC) as i64;
            }
            let r = self.reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &var);
            let _ = PropVariantClear(&mut var);
            r.map_err(|e| format!("Media Foundation seek failed ({e})"))
        }
    }
}

unsafe fn duration_of(reader: &IMFSourceReader) -> Option<Duration> {
    unsafe {
        let mut var = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()?;
        let inner = &*var.Anonymous.Anonymous;
        let hns = if inner.vt == VT_UI8 {
            Some(inner.Anonymous.uhVal)
        } else if inner.vt == VT_I8 {
            Some(inner.Anonymous.hVal.max(0) as u64)
        } else {
            None
        };
        let _ = PropVariantClear(&mut var);
        hns.filter(|h| *h > 0).map(|h| Duration::from_nanos(h.saturating_mul(100)))
    }
}

unsafe fn sample_to_f32(sample: &IMFSample, kind: PcmKind) -> Result<Vec<f32>, String> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().map_err(|e| e.to_string())?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(|e| e.to_string())?;
        let bytes = if ptr.is_null() { &[][..] } else { std::slice::from_raw_parts(ptr, len as usize) };
        let out = match kind {
            PcmKind::F32 => bytes
                .chunks_exact(4)
                .map(|b| {
                    let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    if v.is_finite() { v } else { 0.0 }
                })
                .collect(),
            PcmKind::I16 => bytes
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                .collect(),
        };
        let _ = buffer.Unlock();
        Ok(out)
    }
}

/// A rodio source fed by a Media Foundation source reader.
pub struct MfSource {
    path: PathBuf,
    reader: Option<Reader>,
    channels: ChannelCount,
    rate: SampleRate,
    duration: Option<Duration>,
    buf: VecDeque<f32>,
    ended: bool,
    failed_open: bool,
}

// The reader is created lazily on the thread that reads samples and is only used there.
// MF source readers are free-threaded for synchronous use, so moving the source is fine.
unsafe impl Send for MfSource {}

impl MfSource {
    /// Probes the file with Media Foundation. Fails if MF cannot open or decode it.
    pub fn open(path: &Path) -> Result<Self, String> {
        let p = path.to_path_buf();
        // Probe on a dedicated MTA thread so no MF object ever lives on the caller's apartment.
        let (channels, rate, duration) = std::thread::Builder::new()
            .name("mf-probe".into())
            .spawn(move || {
                let (reader, ch, rate, dur) = Reader::open(&p)?;
                drop(reader);
                Ok::<_, String>((ch, rate, dur))
            })
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "Media Foundation probe crashed".to_string())??;
        Ok(Self {
            path: path.to_path_buf(),
            reader: None,
            channels: NonZero::new(channels as u16).ok_or("no channels")?,
            rate: NonZero::new(rate).ok_or("no sample rate")?,
            duration,
            buf: VecDeque::new(),
            ended: false,
            failed_open: false,
        })
    }

    fn ensure_reader(&mut self) -> bool {
        if self.reader.is_none() && !self.failed_open {
            match Reader::open(&self.path) {
                Ok((r, _, _, _)) => self.reader = Some(r),
                Err(_) => {
                    self.failed_open = true;
                    self.ended = true;
                }
            }
        }
        self.reader.is_some()
    }

    fn fill(&mut self) {
        if self.ended || !self.ensure_reader() {
            return;
        }
        let ch = self.channels.get() as usize;
        loop {
            match self.reader.as_mut().unwrap().read() {
                Ok(Some(mut data)) => {
                    data.truncate(data.len() - data.len() % ch);
                    if data.is_empty() {
                        continue;
                    }
                    self.buf.extend(data);
                    return;
                }
                Ok(None) | Err(_) => {
                    self.ended = true;
                    return;
                }
            }
        }
    }
}

impl Iterator for MfSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.buf.is_empty() {
            self.fill();
        }
        self.buf.pop_front()
    }
}

impl Source for MfSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let target = match self.duration {
            Some(d) if pos > d => d,
            _ => pos,
        };
        let fail = |m: &str| SeekError::Other(std::sync::Arc::new(std::io::Error::other(m.to_string())));
        if !self.ensure_reader() {
            return Err(fail("Media Foundation reader unavailable"));
        }
        if let Err(e) = self.reader.as_mut().unwrap().seek(target) {
            return Err(fail(&e));
        }
        self.buf.clear();
        self.ended = false;
        Ok(())
    }
}
