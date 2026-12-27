use crate::audio::tags::{self, TrackInfo};
use crate::ui::cassette::CoverThumb;
use std::sync::atomic::{AtomicU64, Ordering};
use gpui::Image;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Loaded tags for one file, with the cover decoded into a GPUI image.
pub(crate) struct LoadedTags {
    pub path: PathBuf,
    pub info: TrackInfo,
    pub cover: Option<Arc<Image>>,
    pub cover_thumb: Option<Arc<CoverThumb>>,
}

/// The Track Details dialog.
pub(crate) struct DetailsDialog {
    pub path: PathBuf,
    pub loaded: Option<LoadedTags>,
}

pub(crate) fn cover_image(bytes: &[u8]) -> Option<Arc<Image>> {
    let format = match tags::cover_format(bytes)? {
        tags::CoverFormat::Png => gpui::ImageFormat::Png,
        tags::CoverFormat::Jpeg => gpui::ImageFormat::Jpeg,
        tags::CoverFormat::Gif => gpui::ImageFormat::Gif,
        tags::CoverFormat::Webp => gpui::ImageFormat::Webp,
        tags::CoverFormat::Bmp => gpui::ImageFormat::Bmp,
    };
    Some(Arc::new(Image::from_bytes(format, bytes.to_vec())))
}

static NEXT_COVER_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn decode_cover_thumb(bytes: &[u8]) -> Option<Arc<CoverThumb>> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.thumbnail(48, 48).to_rgba8();
    let (width, height) = small.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(Arc::new(CoverThumb {
        id: NEXT_COVER_ID.fetch_add(1, Ordering::Relaxed),
        width,
        height,
        rgba: small.into_raw(),
    }))
}

pub(crate) fn load_tags(path: &Path) -> LoadedTags {
    let info = tags::read_track_info(path);
    let cover = info.cover.as_deref().and_then(cover_image);
    let cover_thumb = info.cover.as_deref().and_then(decode_cover_thumb);
    LoadedTags { path: path.to_path_buf(), info, cover, cover_thumb }
}

/// Label/value rows for the details dialog: (section, rows).
pub(crate) fn detail_rows(path: &Path, info: &TrackInfo) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    let mut tags_rows: Vec<(&'static str, String)> = Vec::new();
    let mut push = |label: &'static str, v: &Option<String>| {
        if let Some(v) = v {
            tags_rows.push((label, v.clone()));
        }
    };
    push("Title", &info.title);
    push("Artist", &info.artist);
    push("Album", &info.album);
    push("Album artist", &info.album_artist);
    push("Year", &info.year);
    push("Track #", &info.track);
    push("Genre", &info.genre);
    push("Comment", &info.comment);
    if tags_rows.is_empty() {
        tags_rows.push(("Tags", "No embedded tags".into()));
    }

    let dash = || "—".to_string();
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Bitrate and channels share one row; channels, when known, go in parentheses and the
    // label becomes "Bitrate (Ch)": "Bitrate (Ch)" / "320 kbps (Stereo)", "Bitrate" / "320 kbps",
    // "Bitrate (Ch)" / "(Stereo)". The row is omitted when neither is known.
    let bitrate = info.bitrate_kbps.map(|b| format!("{b} kbps"));
    let channels = info.channels.map(tags::fmt_channels);
    let audio: Option<(&'static str, String)> = match (bitrate, channels) {
        (Some(b), Some(c)) => Some(("Bitrate (Ch)", format!("{b} ({c})"))),
        (Some(b), None) => Some(("Bitrate", b)),
        (None, Some(c)) => Some(("Bitrate (Ch)", format!("({c})"))),
        (None, None) => None,
    };
    // Only the containing folder: the file name has its own row.
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(dash);
    let mut tech: Vec<(&'static str, String)> = vec![
        ("File name", file_name),
        ("Format", if info.format.is_empty() { dash() } else { info.format.clone() }),
        ("Duration", info.duration.filter(|d| !d.is_zero()).map(crate::state::player::fmt_time).unwrap_or_else(dash)),
    ];
    if let Some(audio) = audio {
        tech.push(audio);
    }
    tech.push((
        "Sample rate",
        info.sample_rate
            .map(|s| if s % 1000 == 0 { format!("{} kHz", s / 1000) } else { format!("{:.1} kHz", s as f64 / 1000.0) })
            .unwrap_or_else(dash),
    ));
    tech.push(("File size", tags::fmt_size(info.file_size)));
    tech.push(("Path", folder));
    // The file section has no heading (empty section name); the view draws a thin separator instead.
    vec![("Tags", tags_rows), ("", tech)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn detail_rows_show_present_tags_and_technical_fallback() {
        let info = TrackInfo {
            title: Some("T".into()),
            artist: Some("A".into()),
            format: "MP3".into(),
            bitrate_kbps: Some(320),
            sample_rate: Some(44100),
            channels: Some(2),
            file_size: 2048,
            duration: Some(Duration::from_secs(65)),
            ..Default::default()
        };
        let rows = detail_rows(Path::new("C:/Music/song.mp3"), &info);
        assert_eq!(rows[0].1, vec![("Title", "T".to_string()), ("Artist", "A".to_string())]);
        let tech: Vec<&str> = rows[1].1.iter().map(|(k, _)| *k).collect();
        assert_eq!(rows[1].0, "", "file rows have no FILE heading");
        assert_eq!(tech, vec!["File name", "Format", "Duration", "Bitrate (Ch)", "Sample rate", "File size", "Path"]);
        assert!(rows[1].1.contains(&("Duration", "01:05".to_string())));
        assert!(rows[1].1.contains(&("Bitrate (Ch)", "320 kbps (Stereo)".to_string())));
        assert!(rows[1].1.contains(&("Sample rate", "44.1 kHz".to_string())));
        assert!(rows[1].1.contains(&("File size", "2 KB".to_string())));
        assert!(rows[1].1.contains(&("Path", "C:/Music".to_string())), "{:?}", rows[1].1);

        let empty = detail_rows(Path::new("C:/Music/song.mp3"), &TrackInfo::default());
        assert_eq!(empty[0].1, vec![("Tags", "No embedded tags".to_string())]);
        assert!(!empty[1].1.iter().any(|(k, _)| k.starts_with("Bitrate") || *k == "Channels"));
    }

    #[test]
    fn detail_rows_merge_bitrate_and_channels_and_shorten_path() {
        let only_bitrate = TrackInfo { bitrate_kbps: Some(192), ..Default::default() };
        let rows = detail_rows(Path::new(r"E:\Music\Dariush\Dariush - Ahay Mardome Donya [320].mp3"), &only_bitrate);
        assert!(rows[1].1.contains(&("Bitrate", "192 kbps".to_string())));
        assert!(rows[1].1.contains(&("Path", r"E:\Music\Dariush".to_string())), "{:?}", rows[1].1);

        assert!(rows[1].1.iter().any(|(k, _)| *k == "Bitrate"), "no channels: plain Bitrate label");
        assert!(!rows[1].1.iter().any(|(k, _)| *k == "Bitrate (Ch)"));

        let only_channels = TrackInfo { channels: Some(1), ..Default::default() };
        let rows = detail_rows(Path::new("song.mp3"), &only_channels);
        assert!(rows[1].1.contains(&("Bitrate (Ch)", "(Mono)".to_string())), "{:?}", rows[1].1);
        assert!(!rows[1].1.iter().any(|(k, _)| *k == "Channels"));

        let both = TrackInfo { bitrate_kbps: Some(320), channels: Some(2), ..Default::default() };
        let rows = detail_rows(Path::new("song.mp3"), &both);
        assert!(rows[1].1.contains(&("Bitrate (Ch)", "320 kbps (Stereo)".to_string())), "{:?}", rows[1].1);

        let neither = detail_rows(Path::new("song.mp3"), &TrackInfo::default());
        assert!(!neither[1].1.iter().any(|(k, _)| k.starts_with("Bitrate")));
    }

    #[test]
    fn cover_image_accepts_known_formats_only() {
        assert!(cover_image(&[0x89, b'P', b'N', b'G', 0, 0]).is_some());
        assert!(cover_image(&[0xFF, 0xD8, 0xFF, 0xE0]).is_some());
        assert!(cover_image(b"not an image").is_none());
    }
}
