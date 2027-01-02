//! No-op implementations for non-Windows platforms.

use super::{MediaMetadata, TaskbarState};

pub fn set_window_border_color(_r: u8, _g: u8, _b: u8, _dark: bool) {}

pub fn set_window_icon() {}

pub fn set_always_on_top(_enabled: bool) {}

pub fn main_window_ready() -> bool {
    true
}

pub fn set_taskbar_progress(_state: TaskbarState, _fraction: f32) {}

pub fn init_media_controls() {}

pub fn update_media_controls(_meta: &MediaMetadata) {}

pub fn open_containing_folder(path: &std::path::Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(path);
    std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub const DELETE_IS_RECOVERABLE: bool = false;

pub fn move_to_recycle_bin(path: &std::path::Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

pub fn enter_floating_cassette(_aspect_ratio: f64, _default_logical_w: i32, _min_logical_w: i32, _max_logical_w: i32, _saved_floating: Option<super::SavedWindowRect>) {}

pub fn current_normal_window_state() -> Option<(super::SavedWindowRect, bool)> { None }
pub fn maximize_normal_window() {}

pub fn exit_floating_cassette() {}
pub fn set_floating_aspect_ratio(_aspect_ratio: f64) {}

pub fn has_floating_exit_request() -> bool { false }
pub fn take_floating_exit_request() -> bool { false }

pub fn set_taskbar_cassette_art(_art: std::sync::Arc<crate::ui::cassette::CassetteArt>) {}

pub fn update_taskbar_cassette(_snap: crate::ui::cassette::TaskbarCassetteSnapshot) {}

pub fn is_taskbar_thumbnail_active() -> bool { false }

pub fn current_window_rect() -> Option<super::SavedWindowRect> { None }

pub fn restore_normal_window_rect(_rect: super::SavedWindowRect) {}

pub fn reparent_into_container(_parent_hwnd: isize) -> bool { false }

pub fn resize_embedded_window(_width: i32, _height: i32) {}

pub fn focus_embedded_window() {}

pub fn restore_floating_cassette(
    _aspect_ratio: f64,
    _default_logical_w: i32,
    _min_logical_w: i32,
    _max_logical_w: i32,
    _saved_floating: Option<super::SavedWindowRect>,
    _saved_normal: Option<super::SavedWindowRect>,
    _saved_normal_maximized: bool,
) {}
