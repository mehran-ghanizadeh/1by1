//! VLC-style MP3 frame-sync fallback.
//!
//! Some MP3 files carry stray garbage bytes (e.g. a trailing JPEG EOI byte) between the ID3v2
//! tag and the first real MPEG audio frame. Symphonia refuses such files outright. Like VLC,
//! we scan forward for the first verified MPEG frame header and read the file through an
//! OffsetFile window that starts at that frame. Files are only ever opened read-only.
//!
//! Other MP3s are refused because Symphonia's own ID3v2 parser rejects a tag frame (e.g.
//! symphonia-metadata 0.5.5 reads the ID3v2.3 URL frame WFED as a text frame and fails with
//! "id3v2: invalid text encoding"), even though the audio right after the tag is fine. For
//! those, the fallback starts at the first verified MPEG frame at or after the end of the
//! ID3v2 tag. Tags and cover art are read separately (lofty), so skipping the tag loses nothing.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

/// How far past the end of the ID3v2 tag(s) we look for the first MPEG frame.
const SCAN_LIMIT: usize = 128 * 1024;
/// Extra bytes so the 2nd/3rd frame headers of a candidate near the scan limit can be checked.
const LOOKAHEAD: usize = 8 * 1024;

/// A read-only window [start, start + len) over a File, presented as a stream starting at 0.
/// OffsetFile::full behaves exactly like the underlying file.
pub struct OffsetFile {
    file: File,
    start: u64,
    len: u64,
    /// Current logical position.
    pos: u64,
}

impl OffsetFile {
    /// The whole file.
    pub fn full(mut file: File, len: u64) -> Self {
        let _ = file.seek(SeekFrom::Start(0));
        Self { file, start: 0, len, pos: 0 }
    }

    /// The file from byte start to its end.
    pub fn slice(mut file: File, start: u64, total_len: u64) -> Self {
        let start = start.min(total_len);
        let _ = file.seek(SeekFrom::Start(start));
        Self { file, start, len: total_len - start, pos: 0 }
    }

    #[allow(dead_code)]
    pub fn len(&self) -> u64 {
        self.len
    }
}

impl Read for OffsetFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.len.saturating_sub(self.pos);
        if remaining == 0 || buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(remaining as usize);
        let n = self.file.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for OffsetFile {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target: i128 = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
            SeekFrom::End(d) => self.len as i128 + d as i128,
        };
        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start of stream"));
        }
        // Seeking past the end is allowed (as for File); reads there return EOF.
        let target = target as u64;
        self.file.seek(SeekFrom::Start(self.start + target))?;
        self.pos = target;
        Ok(target)
    }
}

impl symphonia_core::io::MediaSource for OffsetFile {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameHeader {
    version: u8, // 1 = MPEG-1, 2 = MPEG-2, 3 = MPEG-2.5
    layer: u8,   // 1..=3
    sample_rate: u32,
    frame_len: usize,
}

const BITRATES_V1: [[u32; 15]; 3] = [
    [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448], // Layer I
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],    // Layer II
    [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],     // Layer III
];
const BITRATES_V2: [[u32; 15]; 3] = [
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256], // Layer I
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],      // Layer II
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],      // Layer III
];
const SAMPLE_RATES: [[u32; 3]; 3] = [
    [44100, 48000, 32000], // MPEG-1
    [22050, 24000, 16000], // MPEG-2
    [11025, 12000, 8000],  // MPEG-2.5
];

fn parse_frame_header(b: &[u8]) -> Option<FrameHeader> {
    if b.len() < 4 || b[0] != 0xFF || (b[1] & 0xE0) != 0xE0 {
        return None;
    }
    let version = match (b[1] >> 3) & 0x03 {
        0b00 => 3,
        0b10 => 2,
        0b11 => 1,
        _ => return None,
    };
    let layer = match (b[1] >> 1) & 0x03 {
        0b11 => 1,
        0b10 => 2,
        0b01 => 3,
        _ => return None,
    };
    let bitrate_idx = ((b[2] >> 4) & 0x0F) as usize;
    if bitrate_idx == 0 || bitrate_idx == 15 {
        return None; // free-format / invalid
    }
    let sr_idx = ((b[2] >> 2) & 0x03) as usize;
    if sr_idx == 3 {
        return None;
    }
    let v = (version - 1) as usize;
    let bitrate = (if version == 1 { BITRATES_V1 } else { BITRATES_V2 })[(layer - 1) as usize][bitrate_idx] * 1000;
    let sample_rate = SAMPLE_RATES[v][sr_idx];
    let padding = ((b[2] >> 1) & 0x01) as usize;
    let frame_len = match layer {
        1 => (12 * bitrate as usize / sample_rate as usize + padding) * 4,
        _ => {
            let coef = if version == 1 { 144 } else { 72 };
            coef * bitrate as usize / sample_rate as usize + padding
        }
    };
    if frame_len < 4 {
        return None;
    }
    Some(FrameHeader { version, layer, sample_rate, frame_len })
}

fn same_stream(a: &FrameHeader, b: &FrameHeader) -> bool {
    a.version == b.version && a.layer == b.layer && a.sample_rate == b.sample_rate
}

/// True if pos starts a chain of consecutive MPEG frames of the same stream (up to 3 checked).
fn is_verified_frame(buf: &[u8], pos: usize) -> bool {
    let Some(h1) = buf.get(pos..).and_then(parse_frame_header) else { return false };
    let p2 = pos + h1.frame_len;
    if p2 >= buf.len() {
        // Nothing follows (tiny file / end of scan window): accept a lone valid header.
        return true;
    }
    let Some(h2) = buf.get(p2..).and_then(parse_frame_header) else { return false };
    if !same_stream(&h1, &h2) {
        return false;
    }
    let p3 = p2 + h2.frame_len;
    if p3 + 4 > buf.len() {
        return true;
    }
    match buf.get(p3..).and_then(parse_frame_header) {
        Some(h3) => same_stream(&h1, &h3),
        // A trailing ID3v1 tag right after two frames is fine.
        None => buf.get(p3..p3 + 3) == Some(b"TAG"),
    }
}

fn synchsafe(b: &[u8]) -> u64 {
    ((b[0] as u64 & 0x7F) << 21) | ((b[1] as u64 & 0x7F) << 14) | ((b[2] as u64 & 0x7F) << 7) | (b[3] as u64 & 0x7F)
}

/// Byte offset just past any stacked ID3v2 tags at the start of the file.
fn skip_id3v2(file: &mut File, total_len: u64) -> io::Result<u64> {
    let mut off = 0u64;
    let mut hdr = [0u8; 10];
    loop {
        if off + 10 > total_len {
            return Ok(off);
        }
        file.seek(SeekFrom::Start(off))?;
        file.read_exact(&mut hdr)?;
        if &hdr[..3] != b"ID3" || hdr[3] == 0xFF || hdr[4] == 0xFF {
            return Ok(off);
        }
        let footer = if hdr[5] & 0x10 != 0 { 10 } else { 0 };
        let next = off + 10 + synchsafe(&hdr[6..10]) + footer;
        if next <= off || next > total_len {
            return Ok(off);
        }
        off = next;
    }
}

fn scan_from(file: &mut File, from: u64, total_len: u64) -> io::Result<Option<u64>> {
    if from >= total_len {
        return Ok(None);
    }
    let want = ((total_len - from) as usize).min(SCAN_LIMIT + LOOKAHEAD);
    let mut buf = vec![0u8; want];
    file.seek(SeekFrom::Start(from))?;
    let mut got = 0;
    while got < want {
        let n = file.read(&mut buf[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    buf.truncate(got);
    let scan_end = buf.len().min(SCAN_LIMIT);
    for pos in 0..scan_end {
        if buf[pos] == 0xFF && is_verified_frame(&buf, pos) {
            return Ok(Some(from + pos as u64));
        }
    }
    Ok(None)
}

/// First verified MPEG frame at or after the end of the ID3v2 tag(s). If none is found there
/// and the file has an ID3v2 tag, the whole file is scanned (a frame inside the tag is ignored).
fn first_frame_after_id3v2(file: &mut File, total_len: u64) -> Option<(u64, u64)> {
    let audio_start = skip_id3v2(file, total_len).ok()?;
    let mut found = scan_from(file, audio_start, total_len).ok()?;
    if found.is_none() && audio_start != 0 {
        found = scan_from(file, 0, total_len).ok()?;
    }
    let _ = file.seek(SeekFrom::Start(0));
    found.filter(|&p| p >= audio_start).map(|p| (audio_start, p))
}

/// Finds the first verified MPEG audio frame. Returns Some(offset) only when the frame
/// lies past the end of the ID3v2 tag(s) (i.e. when skipping stray garbage actually helps). Read-only.
#[cfg(test)]
pub fn find_mp3_sync_offset(file: &mut File, total_len: u64) -> Option<u64> {
    first_frame_after_id3v2(file, total_len).and_then(|(audio_start, p)| (p > audio_start).then_some(p))
}

/// Offset to retry an MP3 that Symphonia refused to open: the first verified MPEG frame at or
/// after the end of the ID3v2 tag(s). Unlike find_mp3_sync_offset, a frame exactly at the end of
/// an ID3v2 tag is returned too, so the tag itself (which Symphonia failed to parse) is skipped.
/// Returns None when there is nothing to skip (no ID3v2 tag and audio already starts at byte 0)
/// or no verified frame was found. Read-only.
pub fn find_mp3_fallback_offset(file: &mut File, total_len: u64) -> Option<u64> {
    first_frame_after_id3v2(file, total_len)
        .and_then(|(audio_start, p)| (p > audio_start || audio_start > 0).then_some(p))
}

/// True if path has an .mp3 extension (case-insensitive).
#[allow(dead_code)]
pub fn is_mp3_path(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// One 48 kHz 320 kbps MPEG-1 Layer III frame (FF FB E4 80, 960 bytes).
    fn frame() -> Vec<u8> {
        let mut f = vec![0u8; 960];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0xE4, 0x80]);
        f
    }

    fn id3(size: usize) -> Vec<u8> {
        let mut t = b"ID3\x03\x00\x00".to_vec();
        t.extend_from_slice(&[
            ((size >> 21) & 0x7F) as u8,
            ((size >> 14) & 0x7F) as u8,
            ((size >> 7) & 0x7F) as u8,
            (size & 0x7F) as u8,
        ]);
        t.extend(std::iter::repeat(0u8).take(size));
        t
    }

    fn temp_file(name: &str, data: &[u8]) -> (PathBuf, File) {
        let p = std::env::temp_dir().join(format!("1by1-mp3sync-{}-{name}", std::process::id()));
        std::fs::write(&p, data).unwrap();
        let f = File::open(&p).unwrap();
        (p, f)
    }

    #[test]
    fn finds_frame_after_id3_and_stray_jpeg_byte() {
        let mut data = id3(300);
        data.push(0xD9);
        for _ in 0..4 {
            data.extend(frame());
        }
        let (p, mut f) = temp_file("stray", &data);
        assert_eq!(find_mp3_sync_offset(&mut f, data.len() as u64), Some(311));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn skips_false_sync_inside_garbage() {
        let mut data = id3(64);
        // Garbage containing a lone FF FB E4 80 that is not followed by a real frame.
        data.extend_from_slice(&[0x00, 0xFF, 0xFB, 0xE4, 0x80, 0x12, 0x34, 0xD9]);
        for _ in 0..4 {
            data.extend(frame());
        }
        let (p, mut f) = temp_file("false", &data);
        assert_eq!(find_mp3_sync_offset(&mut f, data.len() as u64), Some(74 + 8));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn clean_mp3_reports_no_offset() {
        let mut data = id3(20);
        for _ in 0..3 {
            data.extend(frame());
        }
        let (p, mut f) = temp_file("clean", &data);
        assert_eq!(find_mp3_sync_offset(&mut f, data.len() as u64), None);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn offset_file_reads_and_seeks_within_window() {
        let data: Vec<u8> = (0..=255u8).collect();
        let (p, f) = temp_file("offset", &data);
        let mut o = OffsetFile::slice(f, 10, 256);
        assert_eq!(o.len(), 246);
        let mut b = [0u8; 3];
        o.read_exact(&mut b).unwrap();
        assert_eq!(b, [10, 11, 12]);
        assert_eq!(o.seek(SeekFrom::Start(5)).unwrap(), 5);
        o.read_exact(&mut b).unwrap();
        assert_eq!(b, [15, 16, 17]);
        assert_eq!(o.seek(SeekFrom::Current(-2)).unwrap(), 6);
        assert_eq!(o.seek(SeekFrom::End(-1)).unwrap(), 245);
        let mut one = [0u8; 4];
        assert_eq!(o.read(&mut one).unwrap(), 1);
        assert_eq!(one[0], 255);
        assert_eq!(o.read(&mut one).unwrap(), 0);
        assert!(o.seek(SeekFrom::Current(-1000)).is_err());
        assert!(o.seek(SeekFrom::Start(0)).is_ok());

        let f2 = File::open(&p).unwrap();
        let mut full = OffsetFile::full(f2, 256);
        full.read_exact(&mut b).unwrap();
        assert_eq!(b, [0, 1, 2]);
        assert_eq!(full.seek(SeekFrom::End(-2)).unwrap(), 254);
        let _ = std::fs::remove_file(p);
    }


    /// ID3v2.3 tag holding one WFED URL frame "[ Listen2Music.ir ]" (no text-encoding byte).
    fn id3_with_wfed() -> Vec<u8> {
        let url = b"[ Listen2Music.ir ]";
        let mut frame = b"WFED".to_vec();
        frame.extend_from_slice(&(url.len() as u32).to_be_bytes());
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(url);
        let size = frame.len();
        let mut t = b"ID3\x03\x00\x00".to_vec();
        t.extend_from_slice(&[
            ((size >> 21) & 0x7F) as u8,
            ((size >> 14) & 0x7F) as u8,
            ((size >> 7) & 0x7F) as u8,
            (size & 0x7F) as u8,
        ]);
        t.extend(frame);
        t
    }

    #[test]
    fn fallback_offset_includes_frame_exactly_at_id3_end() {
        let mut data = id3_with_wfed();
        let id3_end = data.len() as u64;
        for _ in 0..4 {
            data.extend(frame());
        }
        let (p, mut f) = temp_file("wfed-at-end", &data);
        assert_eq!(find_mp3_sync_offset(&mut f, data.len() as u64), None);
        assert_eq!(find_mp3_fallback_offset(&mut f, data.len() as u64), Some(id3_end));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn fallback_offset_still_skips_stray_bytes_and_ignores_untagged_clean_files() {
        let mut stray = id3(300);
        stray.push(0xD9);
        for _ in 0..4 {
            stray.extend(frame());
        }
        let (p, mut f) = temp_file("fb-stray", &stray);
        assert_eq!(find_mp3_fallback_offset(&mut f, stray.len() as u64), Some(311));
        let _ = std::fs::remove_file(p);

        // No ID3v2 tag: nothing to skip when audio starts at byte 0.
        let mut bare = Vec::new();
        for _ in 0..4 {
            bare.extend(frame());
        }
        let (p, mut f) = temp_file("fb-bare", &bare);
        assert_eq!(find_mp3_fallback_offset(&mut f, bare.len() as u64), None);
        let _ = std::fs::remove_file(p);

        // No ID3v2 tag but leading garbage: skip to the first frame.
        let mut lead = vec![0x00, 0x11, 0x22];
        for _ in 0..4 {
            lead.extend(frame());
        }
        let (p, mut f) = temp_file("fb-lead", &lead);
        assert_eq!(find_mp3_fallback_offset(&mut f, lead.len() as u64), Some(3));
        let _ = std::fs::remove_file(p);
    }

    /// Opens the full stream with Symphonia exactly like the first attempt in open_decoder.
    fn raw_symphonia_open(path: &std::path::Path) -> Result<(), String> {
        let f = File::open(path).unwrap();
        let len = f.metadata().unwrap().len();
        rodio::decoder::DecoderBuilder::new()
            .with_data(OffsetFile::full(f, len))
            .with_byte_len(len)
            .with_seekable(true)
            .with_hint("mp3")
            .build()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn decode_check(path: &std::path::Path) -> (usize, f32, Option<std::time::Duration>) {
        use rodio::Source;
        let mut dec = crate::audio::rodio_engine::open_decoder(path).expect("open_decoder via fallback");
        let dur = dec.total_duration();
        let head: Vec<f32> = dec.by_ref().take(44100 * 2).collect();
        let peak = head.iter().fold(0f32, |m, s| m.max(s.abs()));
        (head.len(), peak, dur)
    }

    /// Synthetic MP3: ID3v2.3 WFED tag immediately followed by real MPEG frames copied
    /// (read-only) from the user's file when present, otherwise from a generated silent stream.
    #[test]
    fn wfed_id3v2_tag_is_skipped_and_audio_decodes() {
        use rodio::Source;
        let real = std::path::Path::new("E:\\Music\\Dariush\\07 Shab Khon  .mp3");
        let audio: Vec<u8> = if real.exists() {
            let bytes = std::fs::read(real).unwrap();
            let mut f = File::open(real).unwrap();
            let end = skip_id3v2(&mut f, bytes.len() as u64).unwrap() as usize;
            bytes[end..].to_vec()
        } else {
            // Fallback: header-only frames are not decodable, so use many zero frames anyway
            // and only require that the decoder opens.
            let mut v = Vec::new();
            for _ in 0..40 {
                v.extend(frame());
            }
            v
        };
        let mut data = id3_with_wfed();
        let id3_end = data.len() as u64;
        data.extend_from_slice(&audio);
        let (p, f) = temp_file("wfed-synth.mp3", &data);
        drop(f);

        let raw = raw_symphonia_open(&p);
        println!("raw symphonia on synthetic WFED file: {raw:?}");
        assert!(raw.is_err(), "raw Symphonia should reject the WFED tag");
        assert!(raw.unwrap_err().contains("id3v2"), "expected an ID3v2 parser error");

        let mut f = File::open(&p).unwrap();
        assert_eq!(find_mp3_fallback_offset(&mut f, data.len() as u64), Some(id3_end));
        let mut dec = crate::audio::rodio_engine::open_decoder(&p).expect("fallback opens synthetic WFED mp3");
        let samples: Vec<f32> = dec.by_ref().take(44100 * 2).collect();
        let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
        println!("synthetic: {} samples, peak {:.4}, duration {:?}", samples.len(), peak, dec.total_duration());
        if real.exists() {
            assert!(samples.len() > 44100, "decoded too little audio");
            assert!(peak > 0.01, "decoded audio is silent");
            // Duration must match the same audio without the tag (exact seeking/duration preserved).
            let bare = std::env::temp_dir().join(format!("1by1-mp3sync-{}-wfed-bare.mp3", std::process::id()));
            std::fs::write(&bare, &audio).unwrap();
            let bare_dur = crate::audio::rodio_engine::open_decoder(&bare).ok().and_then(|d| d.total_duration());
            println!("duration with tag skipped = {:?}, bare audio = {:?}", dec.total_duration(), bare_dur);
            if let (Some(a), Some(b)) = (dec.total_duration(), bare_dur) {
                assert!(a.abs_diff(b) < std::time::Duration::from_millis(100));
            }
            let _ = std::fs::remove_file(&bare);
        } else {
            assert!(!samples.is_empty());
        }
        drop(dec);
        let _ = std::fs::remove_file(&p);
    }

    /// Read-only check on the user's real files that carry the WFED frame (never modified).
    #[test]
    fn real_dariush_wfed_files_open_and_decode() {
        use rodio::Source;
        let names = [
            "07 Shab Khon  .mp3",
            "04 Shabtab.mp3",
            "07 Divar.mp3",
            "09 Marge Shab.mp3",
            "11_zendooni.mp3",
        ];
        let mut checked = 0;
        for name in names {
            let path = std::path::Path::new("E:\\Music\\Dariush").join(name);
            if !path.exists() {
                println!("skip (missing): {}", path.display());
                continue;
            }
            let before = std::fs::metadata(&path).unwrap();
            let raw = raw_symphonia_open(&path);
            println!("{name}: raw symphonia = {raw:?}");
            let (n, peak, dur) = decode_check(&path);
            let probed = crate::audio::rodio_engine::probe_duration(&path);
            println!("{name}: decoded {n} samples, peak {peak:.4}, duration {dur:?}, probe {probed:?}");
            let mut dec = crate::audio::rodio_engine::open_decoder(&path).unwrap();
            dec.try_seek(std::time::Duration::from_secs(60)).expect("seek 60s");
            let mid: Vec<f32> = dec.by_ref().take(44100).collect();
            let mid_peak = mid.iter().fold(0f32, |m, s| m.max(s.abs()));
            println!("{name}: after seek 60s: {} samples, peak {:.4}", mid.len(), mid_peak);
            let after = std::fs::metadata(&path).unwrap();
            assert_eq!(before.len(), after.len());
            assert_eq!(before.modified().unwrap(), after.modified().unwrap());
            assert!(n > 44100 && peak > 0.01, "{name}: no audio decoded");
            assert!(mid.len() > 1000 && mid_peak > 0.001, "{name}: seek produced no audio");
            assert!(probed.is_some(), "{name}: duration probe failed");
            checked += 1;
        }
        println!("checked {checked} real files");
    }

    /// Read-only end-to-end check: duration, decode, seek and separation decode on the real file.
    #[test]
    #[ignore]
    fn real_jazireh_file_plays_seeks_and_decodes() {
        use rodio::Source;
        let path = std::path::Path::new("E:\\Music\\Jazireh_Siavash.mp3");
        let before = std::fs::metadata(path).unwrap();
        let d = crate::audio::rodio_engine::probe_duration(path);
        println!("probe_duration = {:?}", d);
        let mut dec = crate::audio::rodio_engine::open_decoder(path).expect("open_decoder");
        println!("decoder total_duration = {:?} sr={} ch={}", dec.total_duration(), dec.sample_rate(), dec.channels());
        let head: Vec<f32> = dec.by_ref().take(44100 * 2).collect();
        let peak = head.iter().fold(0f32, |m, s| m.max(s.abs()));
        let nonzero = head.iter().filter(|s| **s != 0.0).count();
        println!("first 1s: {} samples, {} non-zero, peak {:.4}", head.len(), nonzero, peak);
        dec.try_seek(std::time::Duration::from_secs(200)).expect("seek 200s");
        let mid: Vec<f32> = dec.by_ref().take(44100).collect();
        let mid_peak = mid.iter().fold(0f32, |m, s| m.max(s.abs()));
        println!("after seek 200s: {} samples, peak {:.4}", mid.len(), mid_peak);
        let (samples, sr, ch) = crate::audio::separation::decode_audio_to_f32(path, "").expect("separation decode");
        println!("separation decode: {} samples sr={} ch={} => {:.2}s", samples.len(), sr, ch, samples.len() as f32 / (sr as f32 * ch as f32));
        let after = std::fs::metadata(path).unwrap();
        assert_eq!(before.len(), after.len());
        assert_eq!(before.modified().unwrap(), after.modified().unwrap());
        assert!(nonzero > 1000 && peak > 0.01);
        assert!(mid_peak > 0.01);
    }

    /// Read-only check on the user's real file (never modified).
    #[test]
    #[ignore]
    fn real_jazireh_file_sync_offset() {
        let path = std::path::Path::new("E:\\Music\\Jazireh_Siavash.mp3");
        let mut f = File::open(path).unwrap();
        let len = f.metadata().unwrap().len();
        println!("sync offset = {:?}", find_mp3_sync_offset(&mut f, len));
    }
}

/// Synthetic MPEG-1 Layer III frames (silence) for decoder tests.
#[cfg(test)]
pub(crate) fn test_mp3_frames(count: usize) -> Vec<u8> {
    let mut v = Vec::new();
    for _ in 0..count {
        let mut f = vec![0u8; 960];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0xE4, 0x80]);
        v.extend(f);
    }
    v
}

/// Synthetic empty ID3v2.3 tag of the given body size, for decoder tests.
#[cfg(test)]
pub(crate) fn test_id3v2(size: usize) -> Vec<u8> {
    let mut t = b"ID3\x03\x00\x00".to_vec();
    t.extend_from_slice(&[
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]);
    t.extend(std::iter::repeat(0u8).take(size));
    t
}