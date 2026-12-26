//! Windows per-user file-format associations and Explorer context menu integration
//! under HKCU\Software\Classes (no UAC/admin required).

use std::collections::BTreeSet;

/// Live or desired Windows shell integration state.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct IntegrationState {
    /// Lowercase audio extensions without leading dot (e.g. "mp3", "flac").
    pub formats: BTreeSet<String>,
    /// File context menu: "Open in 1by1".
    pub ctx_open_file: bool,
    /// File context menu: "Open containing folder in 1by1".
    pub ctx_open_containing_folder: bool,
    /// Folder + folder-background context menu: "Open this folder in 1by1".
    pub ctx_open_folder: bool,
}

#[cfg(not(windows))]
pub fn read_integration_state() -> IntegrationState {
    IntegrationState::default()
}

#[cfg(not(windows))]
pub fn apply_integration_state(_desired: &IntegrationState) -> Result<(), String> {
    Err("Windows shell integration is only available on Windows".into())
}

#[cfg(windows)]
mod imp {
    use super::IntegrationState;
    use crate::source::AUDIO_EXTENSIONS;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW,
        RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows::core::PCWSTR;

    const BASE_CLASSES: &str = r"Software\Classes";
    const PROG_ID: &str = "1by1Player.Audio";
    const PROG_FRIENDLY: &str = "1by1 Audio File";
    const APP_KEY: &str = r"Applications\1by1.exe";

    const CTX_OPEN_FILE_KEY: &str = r"*\shell\1by1OpenIn1by1";
    const CTX_OPEN_CONTAINING_KEY: &str = r"*\shell\1by1OpenContainingFolder";
    const CTX_OPEN_DIR_KEY: &str = r"Directory\shell\1by1OpenThisFolder";
    const CTX_OPEN_DIR_BG_KEY: &str = r"Directory\Background\shell\1by1OpenThisFolder";

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn join(base: &str, sub: &str) -> String {
        if sub.is_empty() {
            base.to_string()
        } else {
            format!(r"{base}\{sub}")
        }
    }

    struct RegKey(HKEY);
    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn open_key(subkey: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<RegKey> {
        let w = wide(subkey);
        let mut h = HKEY::default();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), None, access, &mut h) };
        if rc == ERROR_SUCCESS { Some(RegKey(h)) } else { None }
    }

    fn create_key(subkey: &str) -> Result<RegKey, String> {
        let w = wide(subkey);
        let mut h = HKEY::default();
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(w.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE | KEY_READ,
                None,
                &mut h,
                None,
            )
        };
        if rc == ERROR_SUCCESS {
            Ok(RegKey(h))
        } else {
            Err(format!("Failed to create registry key HKCU\\{subkey} (error {})", rc.0))
        }
    }

    fn set_sz(key: &RegKey, name: Option<&str>, value: &str) -> Result<(), String> {
        let w_name = name.map(wide);
        let name_ptr = match &w_name {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };
        let w_val = wide(value);
        let bytes = unsafe {
            std::slice::from_raw_parts(w_val.as_ptr() as *const u8, w_val.len() * std::mem::size_of::<u16>())
        };
        let rc = unsafe { RegSetValueExW(key.0, name_ptr, None, REG_SZ, Some(bytes)) };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("Failed to write registry value {:?} (error {})", name, rc.0))
        }
    }

    fn query_sz(key: &RegKey, name: Option<&str>) -> Option<String> {
        let w_name = name.map(wide);
        let name_ptr = match &w_name {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };
        let mut ty = REG_VALUE_TYPE(0);
        let mut len = 0u32;
        let rc = unsafe { RegQueryValueExW(key.0, name_ptr, None, Some(&mut ty), None, Some(&mut len)) };
        if rc != ERROR_SUCCESS || len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let rc = unsafe {
            RegQueryValueExW(key.0, name_ptr, None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut len))
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let words: Vec<u16> = buf[..len as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let trimmed = words.split(|&c| c == 0).next().unwrap_or(&[]);
        Some(String::from_utf16_lossy(trimmed))
    }

    fn value_exists(subkey: &str, name: &str) -> bool {
        let Some(k) = open_key(subkey, KEY_QUERY_VALUE) else { return false };
        let w_name = wide(name);
        let mut len = 0u32;
        let rc = unsafe { RegQueryValueExW(k.0, PCWSTR(w_name.as_ptr()), None, None, None, Some(&mut len)) };
        rc == ERROR_SUCCESS
    }

    fn delete_value(subkey: &str, name: Option<&str>) {
        if let Some(k) = open_key(subkey, KEY_SET_VALUE) {
            let w_name = name.map(wide);
            let name_ptr = match &w_name {
                Some(v) => PCWSTR(v.as_ptr()),
                None => PCWSTR::null(),
            };
            unsafe {
                let _ = RegDeleteValueW(k.0, name_ptr);
            }
        }
    }

    fn delete_key_if_empty(subkey: &str) {
        let empty = {
            let Some(k) = open_key(subkey, KEY_QUERY_VALUE) else { return };
            let mut subkeys = 1u32;
            let mut values = 1u32;
            let rc = unsafe {
                RegQueryInfoKeyW(k.0, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None)
            };
            rc == ERROR_SUCCESS && subkeys == 0 && values == 0
        };
        if empty {
            let w = wide(subkey);
            unsafe {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()));
            }
        }
    }

    fn delete_tree(subkey: &str) {
        let w = wide(subkey);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()));
        }
    }

    fn write_context_menu(base: &str, rel_key: &str, label: &str, exe: &str, command: &str) -> Result<(), String> {
        let root = join(base, rel_key);
        let k = create_key(&root)?;
        set_sz(&k, None, label)?;
        set_sz(&k, Some("Icon"), &format!("{exe},0"))?;
        let cmd_k = create_key(&join(&root, "command"))?;
        set_sz(&cmd_k, None, command)?;
        Ok(())
    }

    pub fn read_state_at(base: &str) -> IntegrationState {
        let mut state = IntegrationState::default();
        for &ext in AUDIO_EXTENSIONS {
            let ext_key = join(base, &format!(".{ext}"));
            let owp_key = join(&ext_key, "OpenWithProgids");
            let has_owp = value_exists(&owp_key, PROG_ID);
            let has_default = open_key(&ext_key, KEY_QUERY_VALUE)
                .and_then(|k| query_sz(&k, None))
                .is_some_and(|v| v.eq_ignore_ascii_case(PROG_ID));
            if has_owp || has_default {
                state.formats.insert(ext.to_string());
            }
        }
        state.ctx_open_file = open_key(&join(base, CTX_OPEN_FILE_KEY), KEY_QUERY_VALUE).is_some();
        state.ctx_open_containing_folder = open_key(&join(base, CTX_OPEN_CONTAINING_KEY), KEY_QUERY_VALUE).is_some();
        state.ctx_open_folder = open_key(&join(base, CTX_OPEN_DIR_KEY), KEY_QUERY_VALUE).is_some();
        state
    }

    pub fn apply_state_at(
        base: &str,
        exe: &str,
        desired: &IntegrationState,
        notify_shell: bool,
    ) -> Result<(), String> {
        let open_cmd = format!("\"{exe}\" \"%1\"");
        let icon = format!("{exe},0");

        if !desired.formats.is_empty() {
            let prog_root = join(base, PROG_ID);
            let pk = create_key(&prog_root)?;
            set_sz(&pk, None, PROG_FRIENDLY)?;
            let di = create_key(&join(&prog_root, "DefaultIcon"))?;
            set_sz(&di, None, &icon)?;
            let cmd = create_key(&join(&prog_root, r"shell\open\command"))?;
            set_sz(&cmd, None, &open_cmd)?;

            let app_root = join(base, APP_KEY);
            let app_di = create_key(&join(&app_root, "DefaultIcon"))?;
            set_sz(&app_di, None, &icon)?;
            let app_cmd = create_key(&join(&app_root, r"shell\open\command"))?;
            set_sz(&app_cmd, None, &open_cmd)?;
        }

        for &ext in AUDIO_EXTENSIONS {
            let ext_key = join(base, &format!(".{ext}"));
            let owp_key = join(&ext_key, "OpenWithProgids");
            if desired.formats.contains(ext) {
                let ek = create_key(&ext_key)?;
                set_sz(&ek, None, PROG_ID)?;
                let ok = create_key(&owp_key)?;
                set_sz(&ok, Some(PROG_ID), "")?;
            } else {
                delete_value(&owp_key, Some(PROG_ID));
                delete_key_if_empty(&owp_key);
                if open_key(&ext_key, KEY_QUERY_VALUE)
                    .and_then(|k| query_sz(&k, None))
                    .is_some_and(|v| v.eq_ignore_ascii_case(PROG_ID))
                {
                    delete_value(&ext_key, None);
                }
                delete_key_if_empty(&ext_key);
            }
        }

        if desired.formats.is_empty() {
            delete_tree(&join(base, PROG_ID));
            delete_tree(&join(base, APP_KEY));
        }

        if desired.ctx_open_file {
            write_context_menu(base, CTX_OPEN_FILE_KEY, "Open in 1by1", exe, &open_cmd)?;
        } else {
            delete_tree(&join(base, CTX_OPEN_FILE_KEY));
        }

        if desired.ctx_open_containing_folder {
            let cmd = format!("\"{exe}\" --open-folder \"%1\"");
            write_context_menu(base, CTX_OPEN_CONTAINING_KEY, "Open containing folder in 1by1", exe, &cmd)?;
        } else {
            delete_tree(&join(base, CTX_OPEN_CONTAINING_KEY));
        }

        if desired.ctx_open_folder {
            write_context_menu(base, CTX_OPEN_DIR_KEY, "Open this folder in 1by1", exe, &open_cmd)?;
            let bg_cmd = format!("\"{exe}\" \"%V\"");
            write_context_menu(base, CTX_OPEN_DIR_BG_KEY, "Open this folder in 1by1", exe, &bg_cmd)?;
        } else {
            delete_tree(&join(base, CTX_OPEN_DIR_KEY));
            delete_tree(&join(base, CTX_OPEN_DIR_BG_KEY));
        }

        if notify_shell {
            unsafe {
                SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
            }
        }
        Ok(())
    }

    pub fn read_integration_state() -> IntegrationState {
        read_state_at(BASE_CLASSES)
    }

    pub fn apply_integration_state(desired: &IntegrationState) -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve 1by1.exe path: {e}"))?
            .to_string_lossy()
            .into_owned();
        apply_state_at(BASE_CLASSES, &exe, desired, true)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct TempRoot(String);
        impl TempRoot {
            fn new(tag: &str) -> Self {
                let k = format!(r"Software\1by1TestIntegration_{}_{}", std::process::id(), tag);
                delete_tree(&k);
                Self(k)
            }
        }
        impl Drop for TempRoot {
            fn drop(&mut self) {
                delete_tree(&self.0);
            }
        }

        #[test]
        fn format_associations_apply_update_and_clear_completely() {
            let root = TempRoot::new("formats");
            let exe = r"D:\Apps\1by1.exe";

            // Seed an unrelated default ProgID on .wav to ensure we never clobber other apps when unchecked.
            let wav_k = create_key(&join(&root.0, ".wav")).unwrap();
            set_sz(&wav_k, None, "OtherPlayer.Wav").unwrap();
            drop(wav_k);

            let mut desired = IntegrationState::default();
            desired.formats.insert("mp3".into());
            desired.formats.insert("flac".into());
            apply_state_at(&root.0, exe, &desired, false).unwrap();

            let read = read_state_at(&root.0);
            assert_eq!(read.formats, desired.formats);
            assert!(open_key(&join(&root.0, PROG_ID), KEY_QUERY_VALUE).is_some());
            assert!(open_key(&join(&root.0, APP_KEY), KEY_QUERY_VALUE).is_some());
            // Unchecked .wav kept its unrelated default ProgID
            assert_eq!(
                open_key(&join(&root.0, ".wav"), KEY_QUERY_VALUE).and_then(|k| query_sz(&k, None)).as_deref(),
                Some("OtherPlayer.Wav")
            );

            // Uncheck flac only
            desired.formats.remove("flac");
            apply_state_at(&root.0, exe, &desired, false).unwrap();
            let read2 = read_state_at(&root.0);
            assert!(read2.formats.contains("mp3"));
            assert!(!read2.formats.contains("flac"));
            assert!(open_key(&join(&root.0, PROG_ID), KEY_QUERY_VALUE).is_some());

            // Clear all formats -> removes mp3 AND ProgID AND Applications\1by1.exe
            desired.formats.clear();
            apply_state_at(&root.0, exe, &desired, false).unwrap();
            let read3 = read_state_at(&root.0);
            assert!(read3.formats.is_empty());
            assert!(open_key(&join(&root.0, PROG_ID), KEY_QUERY_VALUE).is_none());
            assert!(open_key(&join(&root.0, APP_KEY), KEY_QUERY_VALUE).is_none());
            assert_eq!(
                open_key(&join(&root.0, ".wav"), KEY_QUERY_VALUE).and_then(|k| query_sz(&k, None)).as_deref(),
                Some("OtherPlayer.Wav")
            );
        }

        #[test]
        fn context_menus_toggle_independently_including_directory_background() {
            let root = TempRoot::new("ctx");
            let exe = r"D:\Apps\1by1.exe";

            let mut desired = IntegrationState {
                formats: std::collections::BTreeSet::new(),
                ctx_open_file: true,
                ctx_open_containing_folder: true,
                ctx_open_folder: true,
            };
            apply_state_at(&root.0, exe, &desired, false).unwrap();
            let r = read_state_at(&root.0);
            assert!(r.ctx_open_file && r.ctx_open_containing_folder && r.ctx_open_folder);
            assert!(open_key(&join(&root.0, CTX_OPEN_DIR_BG_KEY), KEY_QUERY_VALUE).is_some());

            let cmd_containing = open_key(&join(&root.0, &format!(r"{CTX_OPEN_CONTAINING_KEY}\command")), KEY_QUERY_VALUE)
                .and_then(|k| query_sz(&k, None))
                .unwrap();
            assert!(cmd_containing.contains("--open-folder"));

            // Remove only "Open containing folder" and "Open this folder"
            desired.ctx_open_containing_folder = false;
            desired.ctx_open_folder = false;
            apply_state_at(&root.0, exe, &desired, false).unwrap();
            let r2 = read_state_at(&root.0);
            assert!(r2.ctx_open_file);
            assert!(!r2.ctx_open_containing_folder);
            assert!(!r2.ctx_open_folder);
            assert!(open_key(&join(&root.0, CTX_OPEN_DIR_BG_KEY), KEY_QUERY_VALUE).is_none());

            // Remove remaining
            desired.ctx_open_file = false;
            apply_state_at(&root.0, exe, &desired, false).unwrap();
            let r3 = read_state_at(&root.0);
            assert!(!r3.ctx_open_file);
        }
    }
}

#[cfg(windows)]
pub use imp::{apply_integration_state, read_integration_state};
