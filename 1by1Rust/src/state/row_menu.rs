//! Browser row context-menu policy and file actions, ported from
//! 1by1.Sources.Ahaang/BrowserRowMenu.cs and DesktopFileOperations.cs.

use crate::platform;
use crate::source::{BrowserEntry, EntryKind};
use std::path::{Path, PathBuf};

/// Which row-menu actions apply to one browser row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowMenu {
    pub open_containing_folder: bool,
    pub separate_stems: bool,
    pub rename: bool,
    pub delete: bool,
    /// Track details (tags, cover art, technical info).
    pub info: bool,
}

impl RowMenu {
    /// False when the row gets no menu at all.
    pub fn any(&self) -> bool {
        self.open_containing_folder || self.separate_stems || self.rename || self.delete || self.info
    }
}

fn is_online(path: &Path) -> bool {
    path.to_string_lossy().starts_with("ahaang://")
}

/// Only local audio rows get a menu: "[..]" (ParentUp), drives and folders get nothing.
pub fn menu_for(entry: &BrowserEntry) -> RowMenu {
    if entry.kind != EntryKind::AudioFile || is_online(&entry.path) {
        return RowMenu::default();
    }
    RowMenu {
        open_containing_folder: cfg!(windows),
        separate_stems: crate::audio::separation::is_available(),
        rename: true,
        delete: true,
        info: true,
    }
}

const INVALID_NAME_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// Does the typed name already carry its own extension? Only a short, all-alphanumeric,
/// letter-bearing trailer counts, so ".mp3" / ".flac" are honoured while ". Nobody" (space),
/// "Vol.2" (no letter) and "Mr.X" (too short) keep the original extension appended.
fn looks_like_extension(name: &str) -> bool {
    let Some(dot) = name.rfind('.') else { return false };
    if dot == 0 {
        return false;
    }
    let tail: Vec<char> = name[dot + 1..].chars().collect();
    if tail.len() < 2 || tail.len() > 5 {
        return false;
    }
    let mut has_letter = false;
    for c in tail {
        if !c.is_ascii_alphanumeric() {
            return false;
        }
        has_letter |= c.is_ascii_alphabetic();
    }
    has_letter
}

/// The destination path for renaming the current file to the typed name (always in the same
/// folder), or an error message the user can act on. Purely textual.
pub fn rename_target_path(current: &Path, typed: &str) -> Result<PathBuf, String> {
    if current.as_os_str().is_empty() {
        return Err("there is no file to rename".into());
    }
    let mut name = typed.trim().to_string();
    if name.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}' || INVALID_NAME_CHARS.contains(&c)) {
        return Err("a name cannot contain  /  \\  :  *  ?  \"  <  >  |".into());
    }
    // Windows silently drops a trailing dot or space.
    name = name.trim_end_matches(['.', ' ']).to_string();
    if name.is_empty() {
        return Err("type a name".into());
    }
    let final_name = if looks_like_extension(&name) {
        name
    } else {
        match current.extension() {
            Some(ext) => format!("{name}.{}", ext.to_string_lossy()),
            None => name,
        }
    };
    let current_name = current.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Ordinal on purpose: a case-only change is a real rename on Windows.
    if final_name == current_name {
        return Err("that is already its name".into());
    }
    let Some(dir) = current.parent().filter(|d| !d.as_os_str().is_empty()) else {
        return Err("cannot work out the containing folder".into());
    };
    Ok(dir.join(final_name))
}

/// Renames without ever clobbering another file. A case-only rename targets the same file on
/// Windows, so it skips the exists check. Returns the new path.
pub fn rename_file(current: &Path, typed: &str) -> Result<PathBuf, String> {
    let target = rename_target_path(current, typed)?;
    if !current.is_file() {
        return Err("the file is no longer there".into());
    }
    let same_file_ignoring_case =
        current.to_string_lossy().to_lowercase() == target.to_string_lossy().to_lowercase();
    if !same_file_ignoring_case && target.exists() {
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("a file called \"{name}\" is already there"));
    }
    std::fs::rename(current, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Moves a file to the Recycle Bin on Windows.
pub fn delete_file(path: &Path) -> Result<(), String> {
    platform::move_to_recycle_bin(path)
}

pub fn delete_is_recoverable() -> bool {
    platform::DELETE_IS_RECOVERABLE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: EntryKind, name: &str, path: &str) -> BrowserEntry {
        BrowserEntry::new(kind, name, path)
    }

    #[test]
    fn local_audio_row_offers_rename_and_delete() {
        let m = menu_for(&entry(EntryKind::AudioFile, "song.mp3", r"C:\Music\song.mp3"));
        assert!(m.rename && m.delete && m.any());
        assert_eq!(m.open_containing_folder, cfg!(windows));
    }

    #[test]
    fn parent_drive_and_folder_rows_get_no_menu() {
        assert!(!menu_for(&entry(EntryKind::ParentUp, "[..]", r"C:\Music")).any());
        assert!(!menu_for(&entry(EntryKind::Drive, "[C:]", r"C:\")).any());
        assert!(!menu_for(&entry(EntryKind::Directory, "[Album]", r"C:\Music\Album")).any());
        assert!(!menu_for(&entry(EntryKind::Directory, "[Artists]", "ahaang://artists?page=2")).any());
        assert!(!menu_for(&entry(EntryKind::Drive, "[ahaang.com]", "ahaang://")).any());
    }

    #[test]
    fn online_track_gets_no_local_file_actions() {
        assert!(!menu_for(&entry(EntryKind::AudioFile, "Some Track", "ahaang://track/1234")).any());
    }

    #[test]
    fn rename_keeps_extension_unless_one_is_typed() {
        assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "Better Name").unwrap(), PathBuf::from(r"C:\Music\Better Name.mp3"));
        assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "song.flac").unwrap(), PathBuf::from(r"C:\Music\song.flac"));
        for (typed, expected) in [
            ("Mr. Nobody", r"C:\Music\Mr. Nobody.mp3"),
            ("Vol.2", r"C:\Music\Vol.2.mp3"),
            ("Mr.X", r"C:\Music\Mr.X.mp3"),
        ] {
            assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), typed).unwrap(), PathBuf::from(expected));
        }
    }

    #[test]
    fn rename_stays_in_same_folder_and_supports_persian_names() {
        assert_eq!(rename_target_path(Path::new(r"C:\Music\Album\song.mp3"), "other").unwrap(), PathBuf::from(r"C:\Music\Album\other.mp3"));
        assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "آهنگ تازه").unwrap(), PathBuf::from(r"C:\Music\آهنگ تازه.mp3"));
    }

    #[test]
    fn rename_rejects_invalid_empty_and_unchanged_names() {
        for typed in ["a/b", r"a\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "", "   ", ".", ".."] {
            assert!(rename_target_path(Path::new(r"C:\Music\song.mp3"), typed).is_err(), "{typed:?}");
        }
        assert!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "song.mp3").is_err());
    }

    #[test]
    fn rename_allows_case_only_change_and_trims_trailing_dot_or_space() {
        assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "Song").unwrap(), PathBuf::from(r"C:\Music\Song.mp3"));
        assert_eq!(rename_target_path(Path::new(r"C:\Music\song.mp3"), "  Trimmed .  ").unwrap(), PathBuf::from(r"C:\Music\Trimmed.mp3"));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("1by1-rowmenu-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rename_file_renames_and_never_clobbers() {
        let d = temp_dir("rename");
        let a = d.join("a.mp3");
        let b = d.join("b.mp3");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let err = rename_file(&a, "b").unwrap_err();
        assert!(err.contains("already there"), "{err}");
        assert!(a.exists() && std::fs::read(&b).unwrap() == b"b");

        let new = rename_file(&a, "c").unwrap();
        assert_eq!(new, d.join("c.mp3"));
        assert!(!a.exists() && new.exists());

        // case-only rename of the same file is allowed
        let upper = rename_file(&new, "C").unwrap();
        assert_eq!(upper.file_name().unwrap(), "C.mp3");
        assert!(rename_file(&d.join("missing.mp3"), "x").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn delete_file_removes_the_file_and_reports_missing() {
        let d = temp_dir("delete");
        let f = d.join("gone.mp3");
        std::fs::write(&f, b"x").unwrap();
        delete_file(&f).unwrap();
        assert!(!f.exists());
        assert!(delete_file(&f).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
