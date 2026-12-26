//! Folder browsing abstraction. Future sources (e.g. the ahaang.com online source) implement
//! FolderSource too and can be composed behind one browser, mirroring IFolderSource /
//! CompositeFolderSource in the C# player.

pub mod local;

use std::path::{Path, PathBuf};
use std::time::Duration;

pub use local::LocalFolderSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// the "[..]" row
    ParentUp,
    /// "[C:] Volume"
    Drive,
    /// "[Folder]"
    Directory,
    AudioFile,
}

/// One row in the browser list: a drive, a folder, the parent entry, or a playable file.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserEntry {
    pub kind: EntryKind,
    pub display_name: String,
    /// Navigation target for drives/folders, or the file path for audio entries.
    pub path: PathBuf,
    /// Track length, filled in lazily in the background (audio files only).
    pub duration: Option<Duration>,
}

impl BrowserEntry {
    pub fn new(kind: EntryKind, display_name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self { kind, display_name: display_name.into(), path: path.into(), duration: None }
    }

    pub fn is_audio(&self) -> bool {
        self.kind == EntryKind::AudioFile
    }
}

/// One breadcrumb segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathSegment {
    pub label: String,
    /// None means the root list ("This PC").
    pub path: Option<PathBuf>,
}

pub trait FolderSource: Send + Sync {
    /// Lists path; None lists the roots (drives on Windows).
    fn browse(&self, path: Option<&Path>) -> Result<Vec<BrowserEntry>, String>;

    /// Parent location of path; None means the root list.
    fn parent(&self, path: &Path) -> Option<PathBuf>;

    /// Breadcrumb trail for path (excluding the home segment).
    fn breadcrumb(&self, path: Option<&Path>) -> Vec<PathSegment>;

    /// Resolves an entry to a local file the audio engine can open.
    fn resolve_playable_path(&self, entry: &BrowserEntry) -> Result<PathBuf, String> {
        Ok(entry.path.clone())
    }
}

/// Same set as FileSystemScanner.AudioExtensions in the C# player.
/// MIDI-family extensions are listed (as in the original) but playback needs the SoundFont synth (phase 2).
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "wma", "m4a", "aac", "flac", "fla", "ogg", "opus", "aif", "aiff", "mka", "mid",
    "midi", "kar", "rmi",
];

pub const MIDI_EXTENSIONS: &[&str] = &["mid", "midi", "kar", "rmi"];

pub fn extension_lower(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_audio_file(path: &Path) -> bool {
    let ext = extension_lower(path);
    !ext.is_empty() && AUDIO_EXTENSIONS.contains(&ext.as_str())
}

pub fn is_midi_file(path: &Path) -> bool {
    MIDI_EXTENSIONS.contains(&extension_lower(path).as_str())
}

/// Natural, case-insensitive ordering: digit runs compare by numeric value ("track2" < "track10"),
/// everything else by lower-cased character. Ties fall back to a plain case-sensitive compare so the
/// order is total and deterministic.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => break,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let na = take_digits(&mut ai);
                    let nb = take_digits(&mut bi);
                    let ta = na.trim_start_matches('0');
                    let tb = nb.trim_start_matches('0');
                    let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                } else {
                    let la = ca.to_lowercase().next().unwrap_or(ca);
                    let lb = cb.to_lowercase().next().unwrap_or(cb);
                    let ord = la.cmp(&lb);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
    a.cmp(b)
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied() {
        if c.is_ascii_digit() {
            s.push(c);
            it.next();
        } else {
            break;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_compares_numbers_numerically() {
        let mut v = vec!["track10.mp3", "track2.mp3", "Track1.mp3", "b.mp3", "A.mp3"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["A.mp3", "b.mp3", "Track1.mp3", "track2.mp3", "track10.mp3"]);
    }

    #[test]
    fn natural_order_handles_leading_zeros_and_persian() {
        assert_eq!(natural_cmp("a007", "a7"), std::cmp::Ordering::Less); // equal value: deterministic tiebreak
        assert_eq!(natural_cmp("a07", "a8"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("آهنگ ۲", "آهنگ ۱"), std::cmp::Ordering::Greater);
        let mut v = vec!["song 10", "song 9", "song 100"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["song 9", "song 10", "song 100"]);
    }

    #[test]
    fn audio_extension_detection_is_case_insensitive() {
        assert!(is_audio_file(Path::new("x.MP3")));
        assert!(is_audio_file(Path::new("x.fla")));
        assert!(is_audio_file(Path::new("x.opus")));
        assert!(!is_audio_file(Path::new("x.mp4")));
        assert!(!is_audio_file(Path::new("x.txt")));
        assert!(!is_audio_file(Path::new("noext")));
        assert!(is_midi_file(Path::new("a.KAR")));
        assert!(!is_midi_file(Path::new("a.mp3")));
    }
}
