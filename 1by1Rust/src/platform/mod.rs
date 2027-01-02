//! Platform-specific integration (Windows shell, window icon, taskbar progress & thumbnail
//! toolbar, SMTC media keys).

use std::collections::VecDeque;
use std::sync::Mutex;

pub mod geometry;
pub mod integration;
pub use integration::{IntegrationState, apply_integration_state, read_integration_state};

pub mod ipc;
pub use ipc::{EmbedConfig, IpcClient, IpcCommand, IpcOutbound};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;


/// Saved outer window rectangle in physical screen coordinates (Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedWindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Progress state shown on the taskbar button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskbarState {
    /// No progress shown (stopped / nothing loaded / disabled).
    None,
    /// Green fill (playing).
    Normal,
    /// Yellow fill (paused).
    Paused,
}

/// Playback command raised by Windows SMTC (hardware media keys, Bluetooth, Lock Screen)
/// or the taskbar thumbnail toolbar buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
    ToggleShuffle,
    CycleRepeat,
}

/// Repeat mode synced to the taskbar thumbnail toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaRepeatMode {
    #[default]
    None,
    All,
    One,
}

/// Playback status reported to SMTC and used to toggle the taskbar thumbnail Play/Pause icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Current track metadata synced to SMTC and the taskbar thumbnail toolbar.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MediaMetadata {
    pub title: String,
    pub subtitle: String,
    pub status: MediaPlaybackState,
    pub shuffle: bool,
    pub repeat: MediaRepeatMode,
}

static MEDIA_COMMANDS: Mutex<VecDeque<MediaCommand>> = Mutex::new(VecDeque::new());

/// Enqueues a media command from any thread (WinRT SMTC callback or Win32 subclass proc).
pub fn push_media_command(cmd: MediaCommand) {
    if let Ok(mut q) = MEDIA_COMMANDS.lock() {
        if q.len() < 64 {
            q.push_back(cmd);
        }
    }
}

/// Drains all pending media commands on the UI thread.
pub fn drain_media_commands() -> Vec<MediaCommand> {
    if let Ok(mut q) = MEDIA_COMMANDS.lock() {
        q.drain(..).collect()
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_command_queue_preserves_order_and_drains() {
        let _ = drain_media_commands();
        push_media_command(MediaCommand::Play);
        push_media_command(MediaCommand::Next);
        push_media_command(MediaCommand::TogglePlayPause);
        assert_eq!(
            drain_media_commands(),
            vec![MediaCommand::Play, MediaCommand::Next, MediaCommand::TogglePlayPause]
        );
        assert!(drain_media_commands().is_empty());
    }
}
