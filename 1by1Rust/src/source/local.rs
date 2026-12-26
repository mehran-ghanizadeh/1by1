//! Local filesystem browser: drives at the root, "[..]" + folders + audio files below.
//! Mirrors FileSystemScanner in the C# player (with natural sorting).

use super::{BrowserEntry, EntryKind, FolderSource, PathSegment, is_audio_file, natural_cmp};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct LocalFolderSource;

impl LocalFolderSource {
    pub fn new() -> Self {
        Self
    }

    fn drives(&self) -> Vec<BrowserEntry> {
        list_drives()
            .into_iter()
            .map(|(root, label)| {
                let letter = root.trim_end_matches(['\\', '/']);
                let display = match label {
                    Some(l) if !l.trim().is_empty() => format!("[{letter}] {l}"),
                    _ => format!("[{letter}]"),
                };
                BrowserEntry::new(EntryKind::Drive, display, root)
            })
            .collect()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

impl FolderSource for LocalFolderSource {
    fn browse(&self, path: Option<&Path>) -> Result<Vec<BrowserEntry>, String> {
        let Some(path) = path else {
            return Ok(self.drives());
        };

        // up one level; from a drive root the parent is the drive list
        let mut entries = vec![BrowserEntry::new(
            EntryKind::ParentUp,
            "[..]",
            self.parent(path).unwrap_or_default(),
        )];

        let read = match std::fs::read_dir(path) {
            Ok(r) => r,
            // keep "[..]" so the user can back out
            Err(_) => return Ok(entries),
        };

        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for item in read.flatten() {
            let p = item.path();
            let Ok(ft) = item.file_type() else { continue };
            let is_dir = if ft.is_symlink() {
                std::fs::metadata(&p).map(|m| m.is_dir()).unwrap_or(false)
            } else {
                ft.is_dir()
            };
            if is_dir {
                dirs.push(p);
            } else if is_audio_file(&p) {
                files.push(p);
            }
        }

        dirs.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
        files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));

        for d in dirs {
            entries.push(BrowserEntry::new(EntryKind::Directory, format!("[{}]", file_name(&d)), d));
        }
        for f in files {
            let name = file_name(&f);
            entries.push(BrowserEntry::new(EntryKind::AudioFile, name, f));
        }
        Ok(entries)
    }

    fn parent(&self, path: &Path) -> Option<PathBuf> {
        let trimmed = trim_sep(path);
        if is_drive_root(&trimmed) {
            return None;
        }
        match trimmed.parent() {
            Some(p) if !p.as_os_str().is_empty() => Some(normalize_root(p)),
            _ => None,
        }
    }

    fn breadcrumb(&self, path: Option<&Path>) -> Vec<PathSegment> {
        let Some(path) = path else { return Vec::new() };
        let mut chain: Vec<PathBuf> = Vec::new();
        let mut cur = trim_sep(path);
        loop {
            chain.push(cur.clone());
            if is_drive_root(&cur) {
                break;
            }
            match cur.parent() {
                Some(p) if !p.as_os_str().is_empty() && p != cur => cur = normalize_root(p),
                _ => break,
            }
        }
        chain.reverse();
        let mut segments = Vec::new();
        for (i, p) in chain.into_iter().enumerate() {
            let label = if i == 0 && is_drive_root(&p) {
                p.to_string_lossy().trim_end_matches(['\\', '/']).to_string() // "C:" — letter only, like the original
            } else if i == 0 {
                let s = p.to_string_lossy().into_owned();
                if s.is_empty() { "/".into() } else { s }
            } else {
                file_name(&p)
            };
            segments.push(PathSegment { label, path: Some(p) });
        }
        segments
    }
}

fn trim_sep(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    let t = s.trim_end_matches(['\\', '/']);
    if t.is_empty() {
        path.to_path_buf()
    } else if t.len() == 2 && t.ends_with(':') {
        PathBuf::from(format!("{t}\\"))
    } else {
        PathBuf::from(t)
    }
}

/// "C:\" + parent gives "C:" on Windows, which means "current dir on C:"; normalize it to "C:\".
fn normalize_root(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.len() == 2 && s.ends_with(':') {
        PathBuf::from(format!("{s}\\"))
    } else {
        p.to_path_buf()
    }
}

fn is_drive_root(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let t = s.trim_end_matches(['\\', '/']);
    let b = t.as_bytes();
    (b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic()) || s == "/"
}

#[cfg(windows)]
fn list_drives() -> Vec<(String, Option<String>)> {
    // std has no drive enumeration; probe A:..Z: for existing roots (cheap, no Win32 crate needed).
    let mut out = Vec::new();
    for c in b'A'..=b'Z' {
        let root = format!("{}:\\", c as char);
        if Path::new(&root).is_dir() {
            out.push((root.clone(), volume_label(&root)));
        }
    }
    out
}

#[cfg(windows)]
fn volume_label(root: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumeInformationW(
            root_path_name: *const u16,
            volume_name_buffer: *mut u16,
            volume_name_size: u32,
            volume_serial_number: *mut u32,
            maximum_component_length: *mut u32,
            file_system_flags: *mut u32,
            file_system_name_buffer: *mut u16,
            file_system_name_size: u32,
        ) -> i32;
    }
    let wide: Vec<u16> = std::ffi::OsStr::new(root).encode_wide().chain(Some(0)).collect();
    let mut buf = [0u16; 261];
    // SAFETY: buffers are valid for the sizes passed; null is allowed for the optional outputs.
    let ok = unsafe {
        GetVolumeInformationW(
            wide.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

#[cfg(not(windows))]
fn list_drives() -> Vec<(String, Option<String>)> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut v = vec![("/".to_string(), Some("Root".to_string()))];
    if let Some(h) = home {
        v.push((h.to_string_lossy().into_owned(), Some("Home".to_string())));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "1by1-test-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
            ));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn browse_lists_parent_then_dirs_then_audio_naturally_sorted() {
        let t = TempDir::new("browse");
        for d in ["zeta", "Album 10", "album 2"] {
            std::fs::create_dir(t.0.join(d)).unwrap();
        }
        for f in ["track10.mp3", "track2.MP3", "song.flac", "notes.txt", "video.mp4", "tune.mid"] {
            std::fs::write(t.0.join(f), b"x").unwrap();
        }
        let src = LocalFolderSource::new();
        let entries = src.browse(Some(&t.0)).unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.display_name.clone()).collect();
        assert_eq!(
            names,
            vec!["[..]", "[album 2]", "[Album 10]", "[zeta]", "song.flac", "track2.MP3", "track10.mp3", "tune.mid"]
        );
        assert_eq!(entries[0].kind, EntryKind::ParentUp);
        assert!(entries[1..4].iter().all(|e| e.kind == EntryKind::Directory));
        assert!(entries[4..].iter().all(|e| e.is_audio()));
    }

    #[test]
    fn missing_folder_still_offers_parent_row() {
        let src = LocalFolderSource::new();
        let entries = src.browse(Some(Path::new("Z:\\definitely\\missing\\1by1"))).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, EntryKind::ParentUp);
    }

    #[test]
    fn roots_are_listed_and_non_empty() {
        let src = LocalFolderSource::new();
        let roots = src.browse(None).unwrap();
        assert!(!roots.is_empty());
        assert!(roots.iter().all(|r| r.kind == EntryKind::Drive));
    }

    #[cfg(windows)]
    #[test]
    fn parent_navigation_stops_at_drive_list() {
        let src = LocalFolderSource::new();
        assert_eq!(src.parent(Path::new("C:\\Music\\Rock")), Some(PathBuf::from("C:\\Music")));
        assert_eq!(src.parent(Path::new("C:\\Music")), Some(PathBuf::from("C:\\")));
        assert_eq!(src.parent(Path::new("C:\\Music\\")), Some(PathBuf::from("C:\\")));
        assert_eq!(src.parent(Path::new("C:\\")), None);
        assert_eq!(src.parent(Path::new("D:")), None);
    }

    #[cfg(windows)]
    #[test]
    fn breadcrumb_splits_windows_paths() {
        let src = LocalFolderSource::new();
        let crumbs = src.breadcrumb(Some(Path::new("C:\\Music\\Rock")));
        let labels: Vec<_> = crumbs.iter().map(|c| c.label.clone()).collect();
        assert_eq!(labels, vec!["C:", "Music", "Rock"]);
        assert_eq!(crumbs[0].path, Some(PathBuf::from("C:\\")));
        assert_eq!(crumbs[1].path, Some(PathBuf::from("C:\\Music")));
        assert!(src.breadcrumb(None).is_empty());
    }
}
