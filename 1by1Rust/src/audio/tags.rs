//! Embedded tags, cover art and technical properties of audio files (Track Details).
//!
//! Tags and pictures come from `lofty` (ID3v1/ID3v2, Vorbis comments, MP4 atoms, RIFF INFO,
//! FLAC pictures, …). WMA/ASF is not handled by lofty, so a small read-only ASF header parser
//! covers it. Everything here is meant to run off the UI thread.

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// Cover art larger than this is ignored (protects against absurd embedded images).
const MAX_COVER_BYTES: usize = 24 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<String>,
    pub track: Option<String>,
    pub genre: Option<String>,
    pub comment: Option<String>,
    /// Human readable container/codec, e.g. "MP3", "FLAC", "WMA".
    pub format: String,
    pub duration: Option<Duration>,
    /// Overall bitrate in kbit/s.
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub file_size: u64,
    /// Embedded front cover (or the first picture), as stored in the file (PNG/JPEG/…).
    pub cover: Option<Vec<u8>>,
}

impl TrackInfo {
    /// True when at least one textual tag is present.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn has_tags(&self) -> bool {
        [&self.title, &self.artist, &self.album, &self.album_artist, &self.year, &self.track, &self.genre, &self.comment]
            .iter()
            .any(|v| v.is_some())
    }

    /// "Artist — Album" (either part may be missing), or None when neither is tagged.
    pub fn subtitle(&self) -> Option<String> {
        match (&self.artist, &self.album) {
            (Some(a), Some(b)) => Some(format!("{a} — {b}")),
            (Some(a), None) => Some(a.clone()),
            (None, Some(b)) => Some(b.clone()),
            (None, None) => None,
        }
    }
}

fn clean(s: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn clean_owned(s: Option<&str>) -> Option<String> {
    s.map(|s| s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string()).filter(|s| !s.is_empty())
}

fn extension_upper(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default()
}

/// Reads tags, cover art and properties. Never fails: unreadable/unsupported files still
/// return the file size and extension so the details dialog can show something useful.
pub fn read_track_info(path: &Path) -> TrackInfo {
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut info = TrackInfo { format: extension_upper(path), file_size, ..Default::default() };

    if crate::source::is_midi_file(path) {
        info.format = "MIDI".into();
        info.duration = crate::audio::midi::probe_midi_duration(path);
        return info;
    }

    if is_asf(path) {
        info.format = "WMA".into();
        read_asf(path, &mut info);
        fill_bitrate_from_size(&mut info);
        return info;
    }

    let tagged = Probe::open(path).map_err(|e| e.to_string()).and_then(|p| p.guess_file_type().map_err(|e| e.to_string())).and_then(|p| p.read().map_err(|e| e.to_string()));
    let Ok(tagged) = tagged else {
        return info;
    };
    info.format = format_name(tagged.file_type(), path);
    let props = tagged.properties();
    let d = props.duration();
    if !d.is_zero() {
        info.duration = Some(d);
    }
    info.bitrate_kbps = props.audio_bitrate().or(props.overall_bitrate()).filter(|b| *b > 0);
    info.sample_rate = props.sample_rate().filter(|s| *s > 0);
    info.channels = props.channels().filter(|c| *c > 0);

    // Prefer the format's primary tag, then fall back to any other tag in the file.
    let mut ordered: Vec<&Tag> = Vec::new();
    if let Some(t) = tagged.primary_tag() {
        ordered.push(t);
    }
    for t in tagged.tags() {
        if !ordered.iter().any(|o| std::ptr::eq(*o, t)) {
            ordered.push(t);
        }
    }
    let pick = |f: &dyn Fn(&Tag) -> Option<String>| ordered.iter().find_map(|t| f(t));
    info.title = pick(&|t| clean(t.title()));
    info.artist = pick(&|t| clean(t.artist()));
    info.album = pick(&|t| clean(t.album()));
    info.album_artist = pick(&|t| clean_owned(t.get_string(ItemKey::AlbumArtist)));
    info.genre = pick(&|t| clean(t.genre()));
    info.comment = pick(&|t| clean(t.comment()));
    info.year = pick(&|t| t.date().map(|d| d.year.to_string()).filter(|y| y != "0"));
    if info.year.is_none() {
        info.year = pick(&|t| clean_owned(t.get_string(ItemKey::Year)).or_else(|| clean_owned(t.get_string(ItemKey::RecordingDate))));
    }
    info.track = pick(&|t| {
        t.track().map(|n| match t.track_total() {
            Some(total) if total > 0 => format!("{n}/{total}"),
            _ => n.to_string(),
        })
    });

    let mut fallback: Option<&[u8]> = None;
    'outer: for t in &ordered {
        for p in t.pictures() {
            if p.data().is_empty() || p.data().len() > MAX_COVER_BYTES {
                continue;
            }
            if p.pic_type() == PictureType::CoverFront {
                info.cover = Some(p.data().to_vec());
                break 'outer;
            }
            if fallback.is_none() {
                fallback = Some(p.data());
            }
        }
    }
    if info.cover.is_none() {
        info.cover = fallback.map(|b| b.to_vec());
    }
    fill_bitrate_from_size(&mut info);
    info
}

fn fill_bitrate_from_size(info: &mut TrackInfo) {
    if info.bitrate_kbps.is_none() {
        if let Some(d) = info.duration {
            let secs = d.as_secs_f64();
            if secs > 0.0 && info.file_size > 0 {
                info.bitrate_kbps = Some((info.file_size as f64 * 8.0 / secs / 1000.0).round() as u32);
            }
        }
    }
}

fn format_name(ty: lofty::file::FileType, path: &Path) -> String {
    use lofty::file::FileType;
    let ext = extension_upper(path);
    match ty {
        FileType::Mpeg => {
            if ext == "MP1" || ext == "MP2" { ext } else { "MP3".into() }
        }
        FileType::Mp4 => "M4A".into(),
        FileType::Aac => "AAC".into(),
        FileType::Flac => "FLAC".into(),
        FileType::Vorbis => "OGG".into(),
        FileType::Opus => "OPUS".into(),
        FileType::Wav => "WAV".into(),
        FileType::Aiff => "AIFF".into(),
        other => {
            if ext.is_empty() { format!("{other:?}").to_uppercase() } else { ext }
        }
    }
}

// ---------------------------------------------------------------- WMA / ASF

const ASF_HEADER_GUID: [u8; 16] = [
    0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const ASF_FILE_PROPERTIES: [u8; 16] = [
    0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_CONTENT_DESCRIPTION: [u8; 16] = [
    0x33, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const ASF_EXTENDED_CONTENT: [u8; 16] = [
    0x40, 0xA4, 0xD0, 0xD2, 0x07, 0xE3, 0xD2, 0x11, 0x97, 0xF0, 0x00, 0xA0, 0xC9, 0x5E, 0xA8, 0x50,
];
const ASF_STREAM_PROPERTIES: [u8; 16] = [
    0x91, 0x07, 0xDC, 0xB7, 0xB7, 0xA9, 0xCF, 0x11, 0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_AUDIO_MEDIA: [u8; 16] = [
    0x40, 0x9E, 0x69, 0xF8, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];
const ASF_HEADER_EXTENSION: [u8; 16] = [
    0xB5, 0x03, 0xBF, 0x5F, 0x2E, 0xA9, 0xCF, 0x11, 0x8E, 0xE3, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_METADATA_LIBRARY: [u8; 16] = [
    0x94, 0x1C, 0x23, 0x44, 0x98, 0x94, 0xD1, 0x49, 0xA1, 0x41, 0x1D, 0x13, 0x4E, 0x45, 0x70, 0x54,
];

fn is_asf(path: &Path) -> bool {
    let mut magic = [0u8; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && magic == ASF_HEADER_GUID
}

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u64le(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

fn utf16(b: &[u8]) -> Option<String> {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    clean_owned(Some(&String::from_utf16_lossy(&units)))
}

/// Decodes an ASF descriptor value. `kind`: 0 UTF-16 string, 1 byte array, 2 bool, 3 DWORD, 4 QWORD, 5 WORD.
fn asf_value(kind: u16, data: &[u8]) -> Option<String> {
    match kind {
        0 => utf16(data),
        2 | 3 if data.len() >= 4 => Some(u32le(data, 0).to_string()),
        4 if data.len() >= 8 => Some(u64le(data, 0).to_string()),
        5 if data.len() >= 2 => Some(u16le(data, 0).to_string()),
        _ => None,
    }
}

/// WM/Picture: type (1) + data length (4) + MIME (UTF-16, NUL) + description (UTF-16, NUL) + data.
fn asf_picture(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    if data.len() < 5 {
        return None;
    }
    let kind = data[0];
    let len = u32le(data, 1) as usize;
    let mut p = 5;
    let skip_str = |p: &mut usize| {
        while *p + 1 < data.len() {
            let u = u16le(data, *p);
            *p += 2;
            if u == 0 {
                return;
            }
        }
        *p = data.len();
    };
    skip_str(&mut p);
    skip_str(&mut p);
    let end = (p + len).min(data.len());
    if p >= end {
        return None;
    }
    Some((kind, data[p..end].to_vec()))
}

fn apply_asf_attr(info: &mut TrackInfo, name: &str, kind: u16, data: &[u8], cover_front: &mut bool) {
    let key = name.to_ascii_lowercase();
    let set = |slot: &mut Option<String>, v: Option<String>| {
        if slot.is_none() {
            *slot = v;
        }
    };
    match key.as_str() {
        "wm/albumtitle" => set(&mut info.album, asf_value(kind, data)),
        "wm/albumartist" => set(&mut info.album_artist, asf_value(kind, data)),
        "wm/genre" => set(&mut info.genre, asf_value(kind, data)),
        "wm/year" => set(&mut info.year, asf_value(kind, data)),
        "wm/tracknumber" | "wm/track" => set(&mut info.track, asf_value(kind, data)),
        "title" => set(&mut info.title, asf_value(kind, data)),
        "author" => set(&mut info.artist, asf_value(kind, data)),
        "description" => set(&mut info.comment, asf_value(kind, data)),
        "wm/picture" if kind == 1 && !*cover_front => {
            if let Some((pic_kind, bytes)) = asf_picture(data) {
                if !bytes.is_empty() && bytes.len() <= MAX_COVER_BYTES && (pic_kind == 3 || info.cover.is_none()) {
                    *cover_front = pic_kind == 3;
                    info.cover = Some(bytes);
                }
            }
        }
        _ => {}
    }
}

fn read_asf(path: &Path, info: &mut TrackInfo) {
    let Ok(mut f) = std::fs::File::open(path) else { return };
    let mut head = [0u8; 30];
    if f.read_exact(&mut head).is_err() {
        return;
    }
    let header_size = u64le(&head, 16) as usize;
    if header_size < 30 || header_size > 64 * 1024 * 1024 {
        return;
    }
    let mut body = vec![0u8; header_size - 30];
    if f.seek(SeekFrom::Start(30)).is_err() || f.read_exact(&mut body).is_err() {
        return;
    }
    let mut cover_front = false;
    parse_asf_objects(&body, info, &mut cover_front);
}

fn parse_asf_objects(mut b: &[u8], info: &mut TrackInfo, cover_front: &mut bool) {
    while b.len() >= 24 {
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&b[..16]);
        let size = u64le(b, 16) as usize;
        if size < 24 || size > b.len() {
            return;
        }
        let obj = &b[24..size];
        if guid == ASF_FILE_PROPERTIES && obj.len() >= 80 {
            // play duration (100 ns units) minus preroll
            let play = u64le(obj, 40);
            let preroll = u64le(obj, 56);
            let ms = (play / 10_000).saturating_sub(preroll);
            if ms > 0 {
                info.duration = Some(Duration::from_millis(ms));
            }
            let max_bitrate = u32le(obj, 76);
            if max_bitrate > 0 {
                info.bitrate_kbps = Some((max_bitrate as f64 / 1000.0).round() as u32);
            }
        } else if guid == ASF_CONTENT_DESCRIPTION && obj.len() >= 10 {
            let lens: Vec<usize> = (0..5).map(|i| u16le(obj, i * 2) as usize).collect();
            let mut p = 10;
            let mut fields = Vec::new();
            for l in lens {
                let end = (p + l).min(obj.len());
                fields.push(if p < end { utf16(&obj[p..end]) } else { None });
                p += l;
            }
            if info.title.is_none() {
                info.title = fields[0].clone();
            }
            if info.artist.is_none() {
                info.artist = fields[1].clone();
            }
            if info.comment.is_none() {
                info.comment = fields[3].clone();
            }
        } else if guid == ASF_EXTENDED_CONTENT && obj.len() >= 2 {
            let count = u16le(obj, 0) as usize;
            let mut p = 2;
            for _ in 0..count {
                if p + 2 > obj.len() {
                    break;
                }
                let name_len = u16le(obj, p) as usize;
                p += 2;
                if p + name_len + 4 > obj.len() {
                    break;
                }
                let name = utf16(&obj[p..p + name_len]).unwrap_or_default();
                p += name_len;
                let kind = u16le(obj, p);
                let vlen = u16le(obj, p + 2) as usize;
                p += 4;
                if p + vlen > obj.len() {
                    break;
                }
                apply_asf_attr(info, &name, kind, &obj[p..p + vlen], cover_front);
                p += vlen;
            }
        } else if guid == ASF_METADATA_LIBRARY && obj.len() >= 2 {
            let count = u16le(obj, 0) as usize;
            let mut p = 2;
            for _ in 0..count {
                if p + 12 > obj.len() {
                    break;
                }
                let name_len = u16le(obj, p + 4) as usize;
                let kind = u16le(obj, p + 6);
                let vlen = u32le(obj, p + 8) as usize;
                p += 12;
                if p + name_len + vlen > obj.len() {
                    break;
                }
                let name = utf16(&obj[p..p + name_len]).unwrap_or_default();
                p += name_len;
                apply_asf_attr(info, &name, kind, &obj[p..p + vlen], cover_front);
                p += vlen;
            }
        } else if guid == ASF_STREAM_PROPERTIES && obj.len() >= 54 {
            let mut stream_type = [0u8; 16];
            stream_type.copy_from_slice(&obj[..16]);
            let type_len = u32le(obj, 40) as usize;
            if stream_type == ASF_AUDIO_MEDIA && type_len >= 16 && obj.len() >= 70 {
                let w = &obj[54..];
                let channels = u16le(w, 2);
                let rate = u32le(w, 4);
                if channels > 0 {
                    info.channels = Some(channels.min(255) as u8);
                }
                if rate > 0 {
                    info.sample_rate = Some(rate);
                }
            }
        } else if guid == ASF_HEADER_EXTENSION && obj.len() >= 22 {
            let data_len = u32le(obj, 18) as usize;
            let end = (22 + data_len).min(obj.len());
            if end > 22 {
                parse_asf_objects(&obj[22..end], info, cover_front);
            }
        }
        b = &b[size..];
    }
}

/// Image format of encoded cover bytes, from the magic bytes.
pub fn cover_format(bytes: &[u8]) -> Option<CoverFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(CoverFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(CoverFormat::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(CoverFormat::Gif)
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(CoverFormat::Webp)
    } else if bytes.starts_with(b"BM") {
        Some(CoverFormat::Bmp)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
}

/// "3.5 MB" / "812 KB" / "120 bytes".
pub fn fmt_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KB * KB * KB {
        format!("{:.2} GB", b / (KB * KB * KB))
    } else if b >= KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} bytes")
    }
}

/// "Stereo" / "Mono" / "6 channels".
pub fn fmt_channels(c: u8) -> String {
    match c {
        1 => "Mono".into(),
        2 => "Stereo".into(),
        n => format!("{n} channels"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("1by1-tags-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn syncsafe(n: usize) -> [u8; 4] {
        [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
    }

    fn id3v2_frame(id: &str, body: &[u8]) -> Vec<u8> {
        let mut v = id.as_bytes().to_vec();
        v.extend_from_slice(&(body.len() as u32).to_be_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(body);
        v
    }

    fn text_frame(id: &str, text: &str) -> Vec<u8> {
        let mut body = vec![3u8]; // UTF-8
        body.extend_from_slice(text.as_bytes());
        id3v2_frame(id, &body)
    }

    /// Minimal MPEG-1 Layer III frames: 128 kbps, 44100 Hz, stereo (417 bytes each).
    fn mp3_frames(count: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for _ in 0..count {
            let mut frame = vec![0u8; 417];
            frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            v.extend(frame);
        }
        v
    }

    const PNG_1X1: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1,
        8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0A, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0x00, 0x01,
        0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60,
        0x82,
    ];

    fn tagged_mp3(with_cover: bool) -> Vec<u8> {
        let mut frames = Vec::new();
        frames.extend(text_frame("TIT2", "Test Title"));
        frames.extend(text_frame("TPE1", "Test Artist"));
        frames.extend(text_frame("TALB", "Test Album"));
        frames.extend(text_frame("TPE2", "Album Artist"));
        frames.extend(text_frame("TYER", "2001"));
        frames.extend(text_frame("TRCK", "3/12"));
        frames.extend(text_frame("TCON", "Rock"));
        let mut comm = vec![3u8];
        comm.extend_from_slice(b"eng");
        comm.push(0);
        comm.extend_from_slice(b"A comment");
        frames.extend(id3v2_frame("COMM", &comm));
        if with_cover {
            let mut apic = vec![0u8];
            apic.extend_from_slice(b"image/png\0");
            apic.push(3); // front cover
            apic.push(0); // empty description
            apic.extend_from_slice(PNG_1X1);
            frames.extend(id3v2_frame("APIC", &apic));
        }
        let mut v = b"ID3".to_vec();
        v.extend_from_slice(&[3, 0, 0]);
        v.extend_from_slice(&syncsafe(frames.len()));
        v.extend(frames);
        v.extend(mp3_frames(40));
        v
    }

    #[test]
    fn mp3_id3v2_tags_and_cover_are_read() {
        let d = temp_dir("mp3");
        let p = d.join("song.mp3");
        std::fs::write(&p, tagged_mp3(true)).unwrap();
        let info = read_track_info(&p);
        assert_eq!(info.title.as_deref(), Some("Test Title"));
        assert_eq!(info.artist.as_deref(), Some("Test Artist"));
        assert_eq!(info.album.as_deref(), Some("Test Album"));
        assert_eq!(info.album_artist.as_deref(), Some("Album Artist"));
        assert_eq!(info.year.as_deref(), Some("2001"));
        assert_eq!(info.track.as_deref(), Some("3/12"));
        assert_eq!(info.genre.as_deref(), Some("Rock"));
        assert_eq!(info.comment.as_deref(), Some("A comment"));
        assert_eq!(info.format, "MP3");
        assert_eq!(info.sample_rate, Some(44100));
        assert_eq!(info.channels, Some(2));
        assert!(info.bitrate_kbps.unwrap_or(0) > 0);
        assert!(info.duration.is_some_and(|d| !d.is_zero()));
        assert_eq!(info.cover.as_deref(), Some(PNG_1X1));
        assert_eq!(cover_format(info.cover.as_ref().unwrap()), Some(CoverFormat::Png));
        assert_eq!(info.subtitle().as_deref(), Some("Test Artist — Test Album"));
        assert!(info.has_tags());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn mp3_without_tags_falls_back_cleanly() {
        let d = temp_dir("plain");
        let p = d.join("plain.mp3");
        std::fs::write(&p, mp3_frames(40)).unwrap();
        let info = read_track_info(&p);
        assert!(!info.has_tags(), "{info:?}");
        assert_eq!(info.subtitle(), None);
        assert!(info.cover.is_none());
        assert_eq!(info.format, "MP3");
        assert_eq!(info.file_size, 40 * 417);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn mp3_tags_without_cover_have_no_art() {
        let d = temp_dir("nocover");
        let p = d.join("song.mp3");
        std::fs::write(&p, tagged_mp3(false)).unwrap();
        let info = read_track_info(&p);
        assert_eq!(info.title.as_deref(), Some("Test Title"));
        assert!(info.cover.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn wav_with_info() -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&44100u32.to_le_bytes());
        fmt.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        fmt.extend_from_slice(&4u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let data = vec![0u8; 44100 * 4]; // 1 second
        let mut list = b"INFO".to_vec();
        for (id, text) in [("INAM", "Wav Title"), ("IART", "Wav Artist"), ("IPRD", "Wav Album")] {
            let mut t = text.as_bytes().to_vec();
            t.push(0);
            if t.len() % 2 == 1 {
                t.push(0);
            }
            list.extend_from_slice(id.as_bytes());
            list.extend_from_slice(&(text.len() as u32 + 1).to_le_bytes());
            list.extend(t);
        }
        let mut body = b"WAVE".to_vec();
        for (id, chunk) in [("fmt ", fmt), ("LIST", list), ("data", data)] {
            body.extend_from_slice(id.as_bytes());
            body.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            body.extend(chunk);
        }
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend(body);
        v
    }

    #[test]
    fn wav_info_tags_and_properties_are_read() {
        let d = temp_dir("wav");
        let p = d.join("a.wav");
        std::fs::write(&p, wav_with_info()).unwrap();
        let info = read_track_info(&p);
        assert_eq!(info.title.as_deref(), Some("Wav Title"));
        assert_eq!(info.artist.as_deref(), Some("Wav Artist"));
        assert_eq!(info.format, "WAV");
        assert_eq!(info.sample_rate, Some(44100));
        assert_eq!(info.channels, Some(2));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn asf_obj(guid: &[u8; 16], body: &[u8]) -> Vec<u8> {
        let mut v = guid.to_vec();
        v.extend_from_slice(&((body.len() + 24) as u64).to_le_bytes());
        v.extend_from_slice(body);
        v
    }

    fn utf16_bytes(s: &str) -> Vec<u8> {
        let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        v.extend_from_slice(&[0, 0]);
        v
    }

    #[test]
    fn wma_asf_tags_picture_and_properties_are_read() {
        let title = utf16_bytes("WMA Title");
        let author = utf16_bytes("WMA Artist");
        let mut cd = Vec::new();
        for l in [title.len(), author.len(), 0, 0, 0] {
            cd.extend_from_slice(&(l as u16).to_le_bytes());
        }
        cd.extend(title);
        cd.extend(author);

        let mut ext = 0u16.to_le_bytes().to_vec();
        let mut count = 0u16;
        {
            let mut push_attr = |name: &str, kind: u16, data: Vec<u8>| {
                let n = utf16_bytes(name);
                ext.extend_from_slice(&(n.len() as u16).to_le_bytes());
                ext.extend(n);
                ext.extend_from_slice(&kind.to_le_bytes());
                ext.extend_from_slice(&(data.len() as u16).to_le_bytes());
                ext.extend(data);
                count += 1;
            };
            push_attr("WM/AlbumTitle", 0, utf16_bytes("WMA Album"));
            push_attr("WM/Genre", 0, utf16_bytes("Jazz"));
            let mut pic = vec![3u8];
            pic.extend_from_slice(&(PNG_1X1.len() as u32).to_le_bytes());
            pic.extend(utf16_bytes("image/png"));
            pic.extend(utf16_bytes(""));
            pic.extend_from_slice(PNG_1X1);
            push_attr("WM/Picture", 1, pic);
        }
        ext[..2].copy_from_slice(&count.to_le_bytes());

        let mut fp = vec![0u8; 80];
        fp[40..48].copy_from_slice(&(30_000_000u64 * 10).to_le_bytes()); // 30 s in 100 ns units
        fp[76..80].copy_from_slice(&192_000u32.to_le_bytes());

        let mut sp = vec![0u8; 54];
        sp[..16].copy_from_slice(&ASF_AUDIO_MEDIA);
        sp[40..44].copy_from_slice(&16u32.to_le_bytes());
        sp.extend_from_slice(&0x0161u16.to_le_bytes());
        sp.extend_from_slice(&2u16.to_le_bytes());
        sp.extend_from_slice(&48000u32.to_le_bytes());
        sp.extend_from_slice(&[0u8; 8]);

        let mut objs = Vec::new();
        for o in [
            asf_obj(&ASF_FILE_PROPERTIES, &fp),
            asf_obj(&ASF_CONTENT_DESCRIPTION, &cd),
            asf_obj(&ASF_EXTENDED_CONTENT, &ext),
            asf_obj(&ASF_STREAM_PROPERTIES, &sp),
        ] {
            objs.extend(o);
        }
        let mut file = ASF_HEADER_GUID.to_vec();
        file.extend_from_slice(&((objs.len() + 30) as u64).to_le_bytes());
        file.extend_from_slice(&4u32.to_le_bytes());
        file.extend_from_slice(&[1, 2]);
        file.extend(objs);

        let d = temp_dir("wma");
        let p = d.join("a.wma");
        std::fs::write(&p, file).unwrap();
        let info = read_track_info(&p);
        assert_eq!(info.format, "WMA");
        assert_eq!(info.title.as_deref(), Some("WMA Title"));
        assert_eq!(info.artist.as_deref(), Some("WMA Artist"));
        assert_eq!(info.album.as_deref(), Some("WMA Album"));
        assert_eq!(info.genre.as_deref(), Some("Jazz"));
        assert_eq!(info.cover.as_deref(), Some(PNG_1X1));
        assert_eq!(info.duration, Some(Duration::from_secs(30)));
        assert_eq!(info.bitrate_kbps, Some(192));
        assert_eq!(info.sample_rate, Some(48000));
        assert_eq!(info.channels, Some(2));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_or_garbage_file_does_not_fail() {
        let d = temp_dir("missing");
        let info = read_track_info(&d.join("nope.flac"));
        assert!(!info.has_tags());
        assert_eq!(info.file_size, 0);
        let p = d.join("junk.ogg");
        std::fs::write(&p, b"not really ogg").unwrap();
        let info = read_track_info(&p);
        assert!(!info.has_tags() && info.cover.is_none());
        assert_eq!(info.format, "OGG");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn size_and_channel_formatting() {
        assert_eq!(fmt_size(500), "500 bytes");
        assert_eq!(fmt_size(2048), "2 KB");
        assert_eq!(fmt_size(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
        assert_eq!(fmt_channels(1), "Mono");
        assert_eq!(fmt_channels(2), "Stereo");
        assert_eq!(fmt_channels(6), "6 channels");
    }
}
