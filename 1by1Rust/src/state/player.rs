//! UI-independent player state and behaviour, ported from PlayerViewModel (C#).

use super::queue::{self, RepeatMode, Rng};
use super::settings::Settings;
use crate::audio::{AudioEngine, PlaybackStatus};
use crate::source::{BrowserEntry, EntryKind, FolderSource, PathSegment, extension_lower};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Startup action parsed from command-line arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchTarget {
    /// Normal startup (use saved last_path).
    Default,
    /// Open an existing directory directly.
    OpenDir(PathBuf),
    /// Open the file's parent folder, select it, and start playing it.
    PlayFile(PathBuf),
    /// Open the file's parent folder and select it (no auto-play).
    OpenFolderForFile(PathBuf),
}

/// Parses command-line arguments (excluding argv[0]) into a LaunchTarget.
/// Unknown flags (starting with "--") are ignored; non-existent paths fall back to Default.
pub fn parse_launch_args<I, S>(args: I) -> LaunchTarget
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut open_folder = false;
    let mut skip_next = false;
    let mut target_path: Option<PathBuf> = None;
    for raw in args {
        let s = raw.as_ref();
        if skip_next {
            skip_next = false;
            continue;
        }
        if s == std::ffi::OsStr::new("--open-folder") {
            open_folder = true;
            continue;
        }
        if let Some(text) = s.to_str() {
            if matches!(text, "--embed" | "--bg" | "--fg" | "--accent" | "--font" | "--ipc") {
                skip_next = true;
                continue;
            }
            if text.starts_with("--") {
                continue;
            }
        }
        if target_path.is_none() {
            target_path = Some(PathBuf::from(s));
        }
    }
    let Some(path) = target_path else {
        return LaunchTarget::Default;
    };
    if path.is_dir() {
        LaunchTarget::OpenDir(path)
    } else if path.is_file() {
        if open_folder {
            LaunchTarget::OpenFolderForFile(path)
        } else {
            LaunchTarget::PlayFile(path)
        }
    } else {
        LaunchTarget::Default
    }
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    {
        if a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) {
            return true;
        }
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

pub struct PlayerState {
    pub source: Box<dyn FolderSource>,
    pub engine: Box<dyn AudioEngine>,
    pub settings_path: PathBuf,

    /// None = root list ("This PC").
    pub current_path: Option<PathBuf>,
    pub entries: Vec<BrowserEntry>,
    pub selected: Option<usize>,

    /// Audio rows of the folder the current track was started from.
    playlist: Vec<BrowserEntry>,
    now_playing: Option<BrowserEntry>,
    /// Error / notice shown instead of the now-playing title.
    status_override: Option<String>,
    /// A rename/delete result shown in place of the file info until the next playback change.
    notice: Option<String>,

    pub repeat_mode: RepeatMode,
    pub shuffle: bool,
    /// Slider position 0..=1.
    pub volume: f32,
    pub muted: bool,
    pub theme: String,
    pub font_family: String,
    pub persian_font_family: String,
    pub font_bold: bool,
    pub font_italic: bool,
    pub ui_zoom: f32,
    /// SoundFont selection for MIDI playback.
    pub sound_font: String,
    pub eq_enabled: bool,
    pub eq_gains: [f32; crate::audio::eq::BAND_COUNT],
    pub eq_preset: String,
    pub speed: f32,
    pub pitch: f32,
    pub taskbar_progress: bool,
    /// Pin to top: keep the window above other windows.
    pub always_on_top: bool,
    /// Deprecated legacy cassette-shell setting, preserved only for settings.json round-trips.
    #[allow(dead_code)]
    pub cassette_shell: String,
    pub window_mode: super::settings::WindowMode,
    pub window_rect: Option<crate::platform::SavedWindowRect>,
    pub floating_rect: Option<crate::platform::SavedWindowRect>,
    pub window_maximized: bool,
    pub last_track: String,
    pub last_position_ms: u64,
    /// Height of the track/folder list rows, as a percentage of the default (70..=160).
    pub list_item_height_pct: u16,
    /// Width of the Settings category sidebar, in rem.
    pub settings_sidebar_width: f32,
    /// Selected player animation ("cassette" or one of the 9 dancer IDs).
    pub animation: String,
    /// Active background vocal/instrumental stem separation job, if any.
    pub separation_job: Option<crate::audio::separation::SeparationJob>,
    rng: Rng,
    /// Fisher-Yates shuffle deck of playlist indices for the current cycle.
    shuffle_deck: Vec<usize>,
    shuffle_deck_pos: usize,
    /// Played shuffle order (playlist indices) and the cursor within it, so Prev walks back.
    shuffle_hist: Vec<usize>,
    shuffle_hist_pos: usize,
    shuffle_playlist_len: usize,
    /// Incremented on every navigation so stale background duration results can be discarded.
    pub nav_generation: u64,
}

impl PlayerState {
    pub fn new(
        source: Box<dyn FolderSource>,
        engine: Box<dyn AudioEngine>,
        settings: Settings,
        settings_path: PathBuf,
    ) -> Self {
        let mut state = Self {
            source,
            engine,
            settings_path,
            current_path: None,
            entries: Vec::new(),
            selected: None,
            playlist: Vec::new(),
            now_playing: None,
            status_override: None,
            repeat_mode: settings.repeat_mode,
            shuffle: settings.shuffle,
            volume: settings.volume,
            muted: settings.muted,
            theme: settings.theme.clone(),
            font_family: settings.font_family.clone(),
            persian_font_family: settings.persian_font_family.clone(),
            font_bold: settings.font_bold,
            font_italic: settings.font_italic,
            ui_zoom: settings.ui_zoom,
            sound_font: settings.sound_font.clone(),
            eq_enabled: settings.eq_enabled,
            eq_gains: settings.eq_gain_array(),
            eq_preset: settings.eq_preset.clone(),
            speed: settings.speed,
            pitch: settings.pitch,
            taskbar_progress: settings.taskbar_progress,
            always_on_top: settings.always_on_top,
            cassette_shell: settings.cassette_shell.clone(),
            window_mode: super::settings::WindowMode::from_setting(&settings.window_mode),
            window_rect: settings.saved_window_rect(),
            floating_rect: settings.saved_floating_rect(),
            window_maximized: settings.window_maximized,
            last_track: settings.last_track.clone(),
            last_position_ms: settings.last_position_ms,
            list_item_height_pct: super::settings::clamp_list_item_height_pct(settings.list_item_height_pct),
            settings_sidebar_width: super::settings::clamp_settings_sidebar_width(settings.settings_sidebar_width),
            animation: crate::ui::dancer::sanitize_animation(&settings.animation).to_string(),
            separation_job: None,
            notice: None,
            rng: Rng::from_time(),
            shuffle_deck: Vec::new(),
            shuffle_deck_pos: 0,
            shuffle_hist: Vec::new(),
            shuffle_hist_pos: 0,
            shuffle_playlist_len: 0,
            nav_generation: 0,
        };
        state.apply_volume();
        state.engine.set_soundfont(&state.sound_font);
        state.apply_eq();
        let last = settings.last_path.trim().to_string();
        let start = if !last.is_empty() && Path::new(&last).is_dir() { Some(PathBuf::from(last)) } else { None };
        state.navigate_to(start);
        state
    }

    /// Applies a CLI LaunchTarget after initial startup.
    pub fn apply_launch_target(&mut self, target: LaunchTarget) {
        match target {
            LaunchTarget::Default => { self.restore_last_track(); }
            LaunchTarget::OpenDir(dir) => {
                self.navigate_to(Some(dir));
            }
            LaunchTarget::OpenFolderForFile(file) => {
                let parent = file.parent().map(Path::to_path_buf);
                self.navigate_to(parent);
                if let Some(idx) = self.entries.iter().position(|e| paths_match(&e.path, &file)) {
                    self.selected = Some(idx);
                }
            }
            LaunchTarget::PlayFile(file) => {
                let parent = file.parent().map(Path::to_path_buf);
                self.navigate_to(parent);
                if let Some(idx) = self.entries.iter().position(|e| paths_match(&e.path, &file)) {
                    self.selected = Some(idx);
                    let entry = self.entries[idx].clone();
                    if entry.is_audio() {
                        self.start_playback(&entry);
                    }
                }
            }
        }
    }

    // ---------- browsing ----------

    pub fn navigate_to(&mut self, path: Option<PathBuf>) {
        let path = path.filter(|p| !p.as_os_str().is_empty());
        self.current_path = path.clone();
        self.nav_generation += 1;
        self.entries = match self.source.browse(path.as_deref()) {
            Ok(list) => list,
            Err(e) => {
                let mut v = Vec::new();
                if path.is_some() {
                    v.push(BrowserEntry::new(EntryKind::ParentUp, "[..]", PathBuf::new()));
                }
                v.push(BrowserEntry::new(EntryKind::Directory, format!("⚠ {e}"), path.clone().unwrap_or_default()));
                v
            }
        };
        self.selected = if self.entries.is_empty() { None } else { Some(0) };
        self.persist();
    }

    pub fn go_up(&mut self) {
        let Some(cur) = self.current_path.clone() else { return };
        self.navigate_to(self.source.parent(&cur));
    }

    /// Activate a row: open folders/drives, go up on "[..]", play audio files.
    pub fn activate(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index).cloned() else { return };
        self.selected = Some(index);
        match entry.kind {
            EntryKind::ParentUp => self.go_up(),
            EntryKind::Drive | EntryKind::Directory => self.navigate_to(Some(entry.path.clone())),
            EntryKind::AudioFile => self.start_playback(&entry),
        }
    }

    pub fn activate_selected(&mut self) {
        if let Some(i) = self.selected {
            self.activate(i);
        }
    }

    pub fn move_selection(&mut self, delta: isize) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        let last = self.entries.len() as isize - 1;
        let cur = self.selected.map(|s| s as isize).unwrap_or(if delta > 0 { -1 } else { 0 });
        let next = (cur + delta).clamp(0, last) as usize;
        self.selected = Some(next);
        Some(next)
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.entries.len() {
            self.selected = Some(index);
        }
    }

    pub fn breadcrumb(&self) -> Vec<PathSegment> {
        self.source.breadcrumb(self.current_path.as_deref())
    }

    /// Paths of audio rows still missing a duration (for background probing).
    pub fn pending_durations(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|e| e.is_audio() && e.duration.is_none())
            .map(|e| e.path.clone())
            .collect()
    }

    pub fn apply_duration(&mut self, generation: u64, path: &Path, duration: Option<Duration>) {
        if generation != self.nav_generation {
            return;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.path == path) {
            e.duration = duration.or(Some(Duration::ZERO));
        }
    }

    pub fn now_playing_index_in_list(&self) -> Option<usize> {
        let np = self.now_playing.as_ref()?;
        self.entries.iter().position(|e| e.path == np.path)
    }

    // ---------- playback ----------

    fn start_playback(&mut self, entry: &BrowserEntry) {
        self.playlist = self.entries.iter().filter(|e| e.is_audio()).cloned().collect();
        if !self.playlist.iter().any(|e| e.path == entry.path) {
            self.playlist.push(entry.clone());
        }
        self.play_track(entry.clone());
    }

    fn play_track(&mut self, entry: BrowserEntry) {
        self.notice = None;
        let playable = match self.source.resolve_playable_path(&entry) {
            Ok(p) => p,
            Err(e) => return self.fail(&entry, &e),
        };
        if !playable.exists() {
            return self.fail(&entry, "file not found");
        }
        match self.engine.play(&playable) {
            Ok(()) => {
                self.now_playing = Some(entry.clone());
                self.status_override = None;
                if let Some(i) = self.entries.iter().position(|e| e.path == entry.path) {
                    self.selected = Some(i);
                }
            }
            Err(e) => self.fail(&entry, &e),
        }
    }

    fn fail(&mut self, entry: &BrowserEntry, message: &str) {
        self.engine.stop();
        self.now_playing = None;
        self.status_override = Some(format!("⚠ {} — {message}", entry.display_name));
    }

    pub fn toggle_play_pause(&mut self) {
        if self.engine.status() == PlaybackStatus::Stopped {
            self.play();
        } else {
            self.engine.toggle_pause();
        }
    }

    pub fn play(&mut self) {
        match self.engine.status() {
            PlaybackStatus::Stopped => {
                let pick = self
                    .selected
                    .and_then(|i| self.entries.get(i))
                    .filter(|e| e.is_audio())
                    .cloned()
                    .or_else(|| self.entries.iter().find(|e| e.is_audio()).cloned());
                if let Some(e) = pick {
                    self.start_playback(&e);
                }
            }
            PlaybackStatus::Paused => self.engine.resume(),
            PlaybackStatus::Playing => {}
        }
    }

    pub fn pause(&mut self) {
        if self.engine.status() == PlaybackStatus::Playing {
            self.engine.pause();
        }
    }

    pub fn apply_media_command(&mut self, cmd: crate::platform::MediaCommand) {
        use crate::platform::MediaCommand;
        match cmd {
            MediaCommand::Play => self.play(),
            MediaCommand::Pause => self.pause(),
            MediaCommand::TogglePlayPause => self.toggle_play_pause(),
            MediaCommand::Stop => self.stop(),
            MediaCommand::Next => self.next(),
            MediaCommand::Previous => self.prev(),
            MediaCommand::ToggleShuffle => self.toggle_shuffle(),
            MediaCommand::CycleRepeat => self.cycle_repeat(),
        }
    }

    pub fn media_metadata(&self) -> crate::platform::MediaMetadata {
        use crate::platform::{MediaMetadata, MediaPlaybackState, MediaRepeatMode};
        let status = match self.status() {
            PlaybackStatus::Playing => MediaPlaybackState::Playing,
            PlaybackStatus::Paused => MediaPlaybackState::Paused,
            PlaybackStatus::Stopped => MediaPlaybackState::Stopped,
        };
        let (title, subtitle) = match &self.now_playing {
            Some(entry) if status != MediaPlaybackState::Stopped => {
                let folder = entry
                    .path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "1by1 Player".into());
                (entry.display_name.clone(), folder)
            }
            _ => (String::new(), String::new()),
        };
        let repeat = match self.repeat_mode {
            RepeatMode::RepeatAll => MediaRepeatMode::All,
            RepeatMode::RepeatOne => MediaRepeatMode::One,
            RepeatMode::None | RepeatMode::LegacyShuffle => MediaRepeatMode::None,
        };
        MediaMetadata { title, subtitle, status, shuffle: self.shuffle, repeat }
    }

    pub fn set_taskbar_progress(&mut self, enabled: bool) {
        if self.taskbar_progress != enabled {
            self.taskbar_progress = enabled;
            self.persist();
        }
    }

    pub fn set_always_on_top(&mut self, enabled: bool) {
        if self.always_on_top != enabled {
            self.always_on_top = enabled;
            self.persist();
        }
    }

    /// Sets the list row height percentage (clamped to 70..=160) and saves it.
    pub fn set_list_item_height_pct(&mut self, pct: u16) {
        let pct = super::settings::clamp_list_item_height_pct(pct);
        if self.list_item_height_pct != pct {
            self.list_item_height_pct = pct;
            self.persist();
        }
    }


    /// Sets the Settings sidebar width in rem (absolutely clamped) without writing settings.json;
    /// used while the divider is being dragged. Call persist when the drag ends.
    pub fn set_settings_sidebar_width_live(&mut self, width_rem: f32) {
        self.settings_sidebar_width = super::settings::clamp_settings_sidebar_width(width_rem);
    }

    /// Selects the player animation ("cassette" or a dancer ID) and persists settings.
    pub fn set_animation(&mut self, id: &str) {
        let canon = crate::ui::dancer::sanitize_animation(id);
        if self.animation != canon {
            self.animation = canon.to_string();
            self.persist();
        }
    }

    pub fn stop(&mut self) {
        self.notice = None;
        self.engine.stop();
        self.now_playing = None;
        self.status_override = None;
    }

    pub fn next(&mut self) {
        self.advance(false);
    }

    fn advance(&mut self, auto: bool) {
        let Some(np) = self.now_playing.clone() else {
            self.stop();
            return;
        };
        let Some(cur) = self.playlist.iter().position(|e| e.path == np.path) else {
            self.stop();
            return;
        };
        if self.shuffle {
            match self.shuffle_next(cur, auto) {
                Some(i) => {
                    let t = self.playlist[i].clone();
                    self.play_track(t);
                }
                None => self.stop(),
            }
            return;
        }
        let rng = &mut self.rng;
        match queue::next_index(cur, self.playlist.len(), self.repeat_mode, false, auto, &mut |n| rng.below(n)) {
            Some(i) => {
                let t = self.playlist[i].clone();
                self.play_track(t);
            }
            None => self.stop(),
        }
    }


    fn fisher_yates(&mut self, deck: &mut [usize]) {
        if deck.len() < 2 {
            return;
        }
        for i in (1..deck.len()).rev() {
            let j = self.rng.below(i + 1);
            deck.swap(i, j);
        }
    }

    fn build_shuffle_deck(&mut self, current: usize, previous_tail: &[usize]) {
        let n = self.playlist.len();
        let mut deck: Vec<usize> = (0..n).collect();
        self.fisher_yates(&mut deck);
        if previous_tail.is_empty() {
            if let Some(pos) = deck.iter().position(|&i| i == current) {
                deck.swap(0, pos);
            }
            self.shuffle_deck_pos = 0;
        } else {
            let k = if n >= 4 { (n / 3).min(2).max(1) } else { 1 };
            let avoid = previous_tail.len().min(k.max(1));
            let banned = &previous_tail[previous_tail.len() - avoid..];
            // Move banned tracks out of the prefix of the new deck.
            for slot in 0..k.min(n) {
                if banned.contains(&deck[slot]) {
                    if let Some(swap_with) = (k.min(n)..n).find(|&j| !banned.contains(&deck[j])) {
                        deck.swap(slot, swap_with);
                    }
                }
            }
            if banned.contains(&deck[0]) {
                if let Some(swap_with) = (1..n).find(|&j| !banned.contains(&deck[j])) {
                    deck.swap(0, swap_with);
                }
            }
            self.shuffle_deck_pos = 0;
        }
        self.shuffle_deck = deck;
        self.shuffle_playlist_len = n;
    }

    fn ensure_shuffle_deck(&mut self, current: usize) {
        let stale = self.shuffle_deck.len() != self.playlist.len()
            || self.shuffle_playlist_len != self.playlist.len()
            || self.shuffle_hist.is_empty()
            || self.shuffle_hist.get(self.shuffle_hist_pos).copied() != Some(current);
        if stale {
            self.build_shuffle_deck(current, &[]);
            self.shuffle_hist = vec![current];
            self.shuffle_hist_pos = 0;
        }
    }

    fn shuffle_next(&mut self, current: usize, auto: bool) -> Option<usize> {
        let n = self.playlist.len();
        if n == 0 {
            return None;
        }
        let mode = if self.repeat_mode == RepeatMode::LegacyShuffle { RepeatMode::None } else { self.repeat_mode };
        if auto && mode == RepeatMode::RepeatOne {
            return Some(current);
        }
        self.ensure_shuffle_deck(current);
        if self.shuffle_hist_pos + 1 < self.shuffle_hist.len() {
            self.shuffle_hist_pos += 1;
            return Some(self.shuffle_hist[self.shuffle_hist_pos]);
        }
        if self.shuffle_deck_pos + 1 < self.shuffle_deck.len() {
            self.shuffle_deck_pos += 1;
            let i = self.shuffle_deck[self.shuffle_deck_pos];
            self.shuffle_hist.push(i);
            self.shuffle_hist_pos = self.shuffle_hist.len() - 1;
            return Some(i);
        }
        // Deck exhausted.
        if n == 1 {
            return if mode == RepeatMode::RepeatAll || !auto { Some(0) } else { None };
        }
        let wraps = !auto || mode == RepeatMode::RepeatAll;
        if !wraps {
            return None;
        }
        let tail_len = self.shuffle_deck.len().min(2);
        let tail = self.shuffle_deck[self.shuffle_deck.len() - tail_len..].to_vec();
        self.build_shuffle_deck(current, &tail);
        let i = self.shuffle_deck[0];
        self.shuffle_hist.push(i);
        self.shuffle_hist_pos = self.shuffle_hist.len() - 1;
        Some(i)
    }
    pub fn prev(&mut self) {
        let Some(np) = self.now_playing.clone() else { return };
        let Some(cur) = self.playlist.iter().position(|e| e.path == np.path) else { return };
        // Like most players: if we're more than 3 s in, restart the track first.
        if self.engine.position() > Duration::from_secs(3) {
            let _ = self.engine.seek(Duration::ZERO);
            return;
        }
        if self.shuffle {
            self.ensure_shuffle_deck(cur);
            if self.shuffle_hist_pos > 0 {
                self.shuffle_hist_pos -= 1;
                let i = self.shuffle_hist[self.shuffle_hist_pos];
                if i < self.playlist.len() {
                    let t = self.playlist[i].clone();
                    self.play_track(t);
                    return;
                }
            }
            let _ = self.engine.seek(Duration::ZERO);
            return;
        }
        if let Some(i) = queue::prev_index(cur, self.playlist.len(), self.repeat_mode, false) {
            let t = self.playlist[i].clone();
            self.play_track(t);
        } else {
            let _ = self.engine.seek(Duration::ZERO);
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = self.repeat_mode.cycle();
        self.persist();
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.shuffle_deck.clear();
        self.shuffle_hist.clear();
        self.persist();
    }

    pub fn seek_to(&mut self, position: Duration) {
        let _ = self.engine.seek(position);
    }

    pub fn seek_by(&mut self, seconds: f64) {
        if self.engine.status() == PlaybackStatus::Stopped {
            return;
        }
        let pos = self.engine.position().as_secs_f64() + seconds;
        let _ = self.engine.seek(Duration::from_secs_f64(pos.max(0.0)));
    }

    // ---------- volume ----------

    fn apply_volume(&mut self) {
        // same perceptual curve as the original: gain = pos^2
        let gain = if self.muted || self.volume <= 0.0 { 0.0 } else { self.volume * self.volume };
        self.engine.set_volume(gain);
    }

    pub fn set_volume(&mut self, slider: f32) {
        self.volume = slider.clamp(0.0, 1.0);
        if self.volume > 0.0 {
            self.muted = false;
        }
        self.apply_volume();
        self.persist();
    }

    pub fn adjust_volume(&mut self, delta: f32) {
        let v = self.volume + delta;
        self.set_volume(v);
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.apply_volume();
        self.persist();
    }

    // ---------- periodic tick ----------

    /// Start an offline Demucs vocal/instrumental stem separation job in the background.
    pub fn start_separation(&mut self, path: PathBuf, selection: crate::audio::separation::StemSelection) {
        if self.separation_job.is_some() {
            return;
        }
        self.notice = None;
        self.separation_job = Some(crate::audio::separation::start_separation_job(
            path,
            selection,
            self.sound_font.clone(),
        ));
    }

    pub fn cancel_separation(&mut self) {
        if let Some(job) = self.separation_job.as_ref() {
            job.cancel();
        }
    }

    pub fn is_separating(&self) -> bool {
        self.separation_job.is_some()
    }

    /// Called on a timer by the UI. Returns true if state changed (track finished or separation completed).
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(res) = self.separation_job.as_ref().and_then(|j| j.take_result()) {
            self.separation_job = None;
            match res {
                Ok(outcome) => {
                    let names: Vec<String> = outcome
                        .written_paths
                        .iter()
                        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .collect();
                    self.notice = Some(format!(
                        "Exported {} ({:.1}s · {})",
                        names.join(" & "),
                        outcome.elapsed_secs,
                        outcome.provider
                    ));
                    if let Some(first) = outcome.written_paths.first() {
                        if first.parent() == self.current_path.as_deref() {
                            self.refresh_listing(Some(first.as_path()));
                        }
                    }
                }
                Err(msg) => {
                    if msg == "Cancelled" {
                        self.notice = Some("Stem separation cancelled".into());
                    } else {
                        self.notice = Some(format!("⚠ {msg}"));
                    }
                }
            }
            changed = true;
        }
        if self.engine.take_finished() {
            self.advance(true);
            return true;
        }
        // Backfill the playing row's duration from the engine when probing couldn't tell.
        if let (Some(np), Some(d)) = (self.now_playing.as_ref(), self.engine.duration()) {
            if let Some(e) = self.entries.iter_mut().find(|e| e.path == np.path) {
                if e.duration.is_none_or(|x| x.is_zero()) && !d.is_zero() {
                    e.duration = Some(d);
                }
            }
        }
        changed
    }

    // ---------- readouts ----------

    pub fn status(&self) -> PlaybackStatus {
        self.engine.status()
    }

    pub fn now_playing_title(&self) -> String {
        if let Some(s) = &self.status_override {
            return s.clone();
        }
        self.now_playing
            .as_ref()
            .map(|e| e.display_name.clone())
            .unwrap_or_else(|| "(nothing playing)".into())
    }

    /// Path of the loaded track (playing or paused), if any.
    pub fn now_playing_path(&self) -> Option<&Path> {
        if self.engine.status() == PlaybackStatus::Stopped {
            return None;
        }
        self.now_playing.as_ref().map(|e| e.path.as_path())
    }

    pub fn position(&self) -> Duration {
        self.engine.position()
    }

    pub fn duration(&self) -> Duration {
        self.engine.duration().unwrap_or(Duration::ZERO)
    }

    /// Left side of the status bar: "N tracks · total".
    pub fn folder_status(&self) -> String {
        let audio: Vec<_> = self.entries.iter().filter(|e| e.is_audio()).collect();
        if audio.is_empty() {
            return String::new();
        }
        let mut total = Duration::ZERO;
        let mut partial = false;
        for e in &audio {
            match e.duration {
                Some(d) => total += d,
                None => partial = true,
            }
        }
        format!(
            "{} track{} · {}{}",
            audio.len(),
            if audio.len() == 1 { "" } else { "s" },
            fmt_time(total),
            if partial { "…" } else { "" }
        )
    }

    /// Right side of the status bar: "MP3 · 320 kbps · 04:12".
    /// Path of the loaded track, for caching per-file status info.
    pub fn now_playing_file(&self) -> Option<&Path> {
        self.now_playing.as_ref().map(|np| np.path.as_path())
    }

    /// Same as current_file_info but with the file size supplied by the caller, so the
    /// UI can avoid a disk stat on every frame.
    pub fn current_file_info_with_len(&self, len: Option<u64>) -> String {
        let Some(np) = self.now_playing.as_ref() else { return String::new() };
        let mut parts = vec![extension_lower(&np.path).to_uppercase()];
        let dur = self.duration();
        if let Some(len) = len {
            if dur.as_secs_f64() > 0.0 {
                let kbps = (len as f64 * 8.0 / dur.as_secs_f64() / 1000.0).round() as u64;
                parts.push(format!("{kbps} kbps"));
            }
        }
        parts.push(fmt_time(dur));
        parts.join(" · ")
    }

    /// Re-lists the current folder (after a rename/delete) keeping the selection on
    /// the given path when it still exists, otherwise near its previous row.
    pub fn refresh_listing(&mut self, keep: Option<&Path>) {
        let prev_index = self.selected.unwrap_or(0);
        let wanted = keep.map(Path::to_path_buf).or_else(|| {
            self.selected.and_then(|i| self.entries.get(i)).map(|e| e.path.clone())
        });
        self.nav_generation += 1;
        self.entries = match self.source.browse(self.current_path.as_deref()) {
            Ok(list) => list,
            Err(e) => {
                let mut v = Vec::new();
                if self.current_path.is_some() {
                    v.push(BrowserEntry::new(EntryKind::ParentUp, "[..]", PathBuf::new()));
                }
                v.push(BrowserEntry::new(EntryKind::Directory, format!("⚠ {e}"), self.current_path.clone().unwrap_or_default()));
                v
            }
        };
        self.selected = if self.entries.is_empty() {
            None
        } else {
            wanted
                .and_then(|p| self.entries.iter().position(|e| e.path == p))
                .or(Some(prev_index.min(self.entries.len() - 1)))
        };
    }

    fn same_path(a: &Path, b: &Path) -> bool {
        if cfg!(windows) {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        } else {
            a == b
        }
    }

    /// The loaded track (playing or paused) if it is `path`.
    fn loaded_state_of(&self, path: &Path) -> Option<(PlaybackStatus, Duration)> {
        let np = self.now_playing.as_ref()?;
        let status = self.engine.status();
        if status == PlaybackStatus::Stopped || !Self::same_path(&np.path, path) {
            return None;
        }
        Some((status, self.engine.position()))
    }

    /// Re-opens `entry` and restores the previous position and paused state.
    fn reopen_at(&mut self, entry: BrowserEntry, status: PlaybackStatus, position: Duration) {
        match self.engine.play(&entry.path) {
            Ok(()) => {
                if !position.is_zero() {
                    let _ = self.engine.seek(position);
                }
                if status == PlaybackStatus::Paused {
                    self.engine.pause();
                }
                self.now_playing = Some(entry);
                self.status_override = None;
            }
            Err(e) => self.fail(&entry, &e),
        }
    }

    /// Keeps already-known track lengths across a re-list of the same folder.
    fn restore_durations(&mut self, known: &[(PathBuf, Option<Duration>)]) {
        for e in self.entries.iter_mut() {
            if e.is_audio() && e.duration.is_none() {
                if let Some((_, d)) = known.iter().find(|(p, _)| Self::same_path(p, &e.path)) {
                    e.duration = *d;
                }
            }
        }
    }

    fn known_durations(&self) -> Vec<(PathBuf, Option<Duration>)> {
        self.entries.iter().filter(|e| e.is_audio()).map(|e| (e.path.clone(), e.duration)).collect()
    }

    /// Windows keeps the file open on the decoder's background thread for a moment after
    /// stop (the producer is not joined), so retry briefly on sharing violations.
    fn retry_while_locked<T>(mut op: impl FnMut() -> Result<T, String>) -> Result<T, String> {
        let mut last = String::new();
        for attempt in 0..40 {
            match op() {
                Ok(v) => return Ok(v),
                Err(e) => {
                    last = e;
                    let locked = last.contains("being used by another process")
                        || last.contains("os error 32")
                        || last.contains("os error 5")
                        || last.contains("Access is denied");
                    if !locked {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(if attempt < 10 { 10 } else { 25 }));
                }
            }
        }
        Err(last)
    }

    fn label_of(path: &Path) -> String {
        path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn file_name_of(path: &Path) -> String {
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Renames a local audio file from the row menu. Returns true on success.
    /// A loaded (playing or paused) track keeps playing from the same position under its new name.
    pub fn rename_entry(&mut self, path: &Path, typed: &str) -> bool {
        let label = Self::label_of(path);
        let loaded = self.loaded_state_of(path);
        if loaded.is_some() {
            self.engine.stop();
        }
        let known = self.known_durations();
        let result = Self::retry_while_locked(|| crate::state::row_menu::rename_file(path, typed));
        let ok = match result {
            Ok(new_path) => {
                let name = Self::file_name_of(&new_path);
                for e in self.playlist.iter_mut() {
                    if Self::same_path(&e.path, path) {
                        e.path = new_path.clone();
                        e.display_name = name.clone();
                    }
                }
                if let Some((status, pos)) = loaded {
                    let mut entry = self.now_playing.clone().unwrap_or_else(|| BrowserEntry::new(EntryKind::AudioFile, name.clone(), new_path.clone()));
                    entry.path = new_path.clone();
                    entry.display_name = name.clone();
                    self.reopen_at(entry, status, pos);
                }
                let mut known = known;
                for (p, _) in known.iter_mut() {
                    if Self::same_path(p, path) {
                        *p = new_path.clone();
                    }
                }
                self.refresh_listing(Some(&new_path));
                self.restore_durations(&known);
                self.notice = Some(format!("Renamed to {name}"));
                true
            }
            Err(e) => {
                if let Some((status, pos)) = loaded {
                    if let Some(entry) = self.now_playing.clone() {
                        self.reopen_at(entry, status, pos);
                    }
                }
                self.notice = Some(format!("⚠ {label} — {e}"));
                false
            }
        };
        ok
    }

    /// Moves a local audio file to the Recycle Bin. Returns true on success.
    /// When the deleted track is playing, playback continues with the next track in the
    /// playlist (or stops when it was the last one); when it was paused, the next track is
    /// loaded paused.
    pub fn delete_entry(&mut self, path: &Path) -> bool {
        let label = Self::label_of(path);
        let index = self.entries.iter().position(|e| Self::same_path(&e.path, path));
        let loaded = self.loaded_state_of(path);
        let playlist_ix = self.playlist.iter().position(|e| Self::same_path(&e.path, path));
        if loaded.is_some() {
            self.engine.stop();
        }
        let known = self.known_durations();
        match Self::retry_while_locked(|| crate::state::row_menu::delete_file(path)) {
            Ok(()) => {
                // Successor: the following playlist entry, else the preceding one.
                let successor = playlist_ix.and_then(|i| {
                    self.playlist.get(i + 1).or_else(|| if i > 0 { self.playlist.get(i - 1) } else { None }).cloned()
                });
                self.playlist.retain(|e| !Self::same_path(&e.path, path));
                self.refresh_listing(None);
                self.restore_durations(&known);
                if let (Some(i), false) = (index, self.entries.is_empty()) {
                    self.selected = Some(i.min(self.entries.len() - 1));
                }
                if let Some((status, _)) = loaded {
                    self.now_playing = None;
                    match successor.filter(|s| s.path.exists()) {
                        Some(next) => {
                            self.play_track(next.clone());
                            if status == PlaybackStatus::Paused && self.now_playing.is_some() {
                                self.engine.pause();
                            }
                            // play_track selects the new track; keep the list selection where the deleted row was.
                            if let (Some(i), false) = (index, self.entries.is_empty()) {
                                self.selected = Some(i.min(self.entries.len() - 1));
                            }
                        }
                        None => {
                            self.engine.stop();
                            self.status_override = None;
                        }
                    }
                }
                let what = if crate::state::row_menu::delete_is_recoverable() { "Moved to the Recycle Bin" } else { "Deleted permanently" };
                self.notice = Some(format!("{what}: {label}"));
                true
            }
            Err(e) => {
                if let Some((status, pos)) = loaded {
                    if let Some(entry) = self.now_playing.clone() {
                        self.reopen_at(entry, status, pos);
                    }
                }
                self.notice = Some(format!("⚠ {label} — {e}"));
                false
            }
        }
    }

    pub fn set_notice_text(&mut self, text: String) {
        self.notice = Some(text);
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Changes the SoundFont used for MIDI; a playing/paused MIDI track restarts on the new font
    /// at the same position. Persists the choice.
    pub fn set_sound_font(&mut self, selection: &str) {
        self.sound_font = selection.to_string();
        self.engine.set_soundfont(&self.sound_font);
        self.persist();
    }

    // ---------- equalizer / speed / pitch ----------

    fn apply_eq(&mut self) {
        self.engine.set_eq_enabled(self.eq_enabled);
        self.engine.set_eq_gains(&self.eq_gains);
        self.engine.set_speed(self.speed);
        self.engine.set_pitch(self.pitch);
    }

    pub fn set_eq_enabled(&mut self, on: bool) {
        self.eq_enabled = on;
        self.engine.set_eq_enabled(on);
        self.persist();
    }

    pub fn set_eq_band(&mut self, band: usize, db: f32) {
        if band >= self.eq_gains.len() {
            return;
        }
        self.eq_gains[band] = crate::audio::eq::clamp_gain(db);
        self.eq_preset = crate::audio::eq::preset_for_gains(&self.eq_gains).to_string();
        self.engine.set_eq_gains(&self.eq_gains);
    }

    /// Applies a named preset (unknown names are ignored).
    pub fn apply_eq_preset(&mut self, name: &str) {
        if let Some(g) = crate::audio::eq::preset_gains(name) {
            self.eq_gains = g;
            self.eq_preset = crate::audio::eq::preset_for_gains(&g).to_string();
            self.engine.set_eq_gains(&self.eq_gains);
            self.persist();
        }
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = crate::audio::speed::clamp_speed(speed);
        self.engine.set_speed(self.speed);
    }

    pub fn set_pitch(&mut self, semitones: f32) {
        self.pitch = crate::audio::speed::clamp_pitch(semitones);
        self.engine.set_pitch(self.pitch);
    }

    /// Reset (as in the original): all bands flat, speed 1.00x, pitch 0 st.
    pub fn reset_eq(&mut self) {
        self.eq_gains = [0.0; crate::audio::eq::BAND_COUNT];
        self.eq_preset = "Flat".into();
        self.speed = 1.0;
        self.pitch = 0.0;
        self.apply_eq();
        self.persist();
    }


    /// Updates the persisted window/view mode and saves immediately.
    pub fn set_window_mode(&mut self, mode: super::settings::WindowMode) {
        if self.window_mode != mode {
            self.window_mode = mode;
            self.persist();
        }
    }

    /// Updates saved window/floating rects and playback track/position, persisting only when changed.
    pub fn record_window_geometry(
        &mut self,
        floating: bool,
        current: Option<crate::platform::SavedWindowRect>,
        maximized: bool,
    ) {
        if floating {
            self.sync_session_inner(None, current, None);
        } else {
            self.sync_session_inner(current, None, current.map(|_| maximized));
        }
    }

    pub fn sync_persisted_session(
        &mut self,
        normal_rect: Option<crate::platform::SavedWindowRect>,
        floating_rect: Option<crate::platform::SavedWindowRect>,
    ) {
        self.sync_session_inner(normal_rect, floating_rect, None);
    }

    fn sync_session_inner(
        &mut self,
        normal_rect: Option<crate::platform::SavedWindowRect>,
        floating_rect: Option<crate::platform::SavedWindowRect>,
        maximized: Option<bool>,
    ) {
        let mut changed = false;
        if let Some(m) = maximized {
            if self.window_maximized != m {
                self.window_maximized = m;
                changed = true;
            }
        }
        if let Some(r) = normal_rect {
            if self.window_rect != Some(r) {
                self.window_rect = Some(r);
                changed = true;
            }
        }
        if let Some(r) = floating_rect {
            if self.floating_rect != Some(r) {
                self.floating_rect = Some(r);
                changed = true;
            }
        }
        let track = self
            .now_playing
            .as_ref()
            .filter(|_| self.status() != PlaybackStatus::Stopped)
            .map(|e| e.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pos_ms = if track.is_empty() { 0 } else { self.position().as_millis() as u64 };
        if self.last_track != track || self.last_position_ms.abs_diff(pos_ms) >= 1000 || (pos_ms == 0 && self.last_position_ms != 0) {
            self.last_track = track;
            self.last_position_ms = pos_ms;
            changed = true;
        }
        if changed {
            self.persist();
        }
    }

    /// Restores the last playing/paused track (paused at its saved position, with zero audio blip).
    fn restore_last_track(&mut self) {
        let track_str = self.last_track.trim().to_string();
        if track_str.is_empty() {
            return;
        }
        let track_path = PathBuf::from(&track_str);
        if !track_path.is_file() {
            return;
        }
        // Ensure we are in the track's folder if not already.
        if let Some(parent) = track_path.parent() {
            let need_nav = self.current_path.as_deref() != Some(parent);
            if need_nav && parent.is_dir() {
                self.navigate_to(Some(parent.to_path_buf()));
            }
        }
        let Some(idx) = self.entries.iter().position(|e| paths_match(&e.path, &track_path)) else {
            return;
        };
        let entry = self.entries[idx].clone();
        if !entry.is_audio() {
            return;
        }
        self.selected = Some(idx);
        let target_pos_ms = self.last_position_ms;
        // Mute briefly while loading so there is zero audio blip before pausing.
        self.engine.set_volume(0.0);
        self.start_playback(&entry);
        if self.now_playing.is_some() {
            self.engine.pause();
            if target_pos_ms > 0 {
                let _ = self.engine.seek(Duration::from_millis(target_pos_ms));
            }
        }
        self.apply_volume();
    }

    // ---------- persistence ----------

    pub fn settings(&self) -> Settings {
        Settings {
            last_path: self
                .current_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            volume: self.volume,
            muted: self.muted,
            repeat_mode: self.repeat_mode,
            shuffle: self.shuffle,
            theme: self.theme.clone(),
            font_family: self.font_family.clone(),
            persian_font_family: self.persian_font_family.clone(),
            font_bold: self.font_bold,
            font_italic: self.font_italic,
            ui_zoom: self.ui_zoom,
            sound_font: self.sound_font.clone(),
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains.to_vec(),
            eq_preset: self.eq_preset.clone(),
            speed: self.speed,
            pitch: self.pitch,
            taskbar_progress: self.taskbar_progress,
            always_on_top: self.always_on_top,
            cassette_shell: self.cassette_shell.clone(),
            window_mode: self.window_mode.name().into(),
            window_x: self.window_rect.map(|r| r.x),
            window_y: self.window_rect.map(|r| r.y),
            window_width: self.window_rect.map(|r| r.width),
            window_height: self.window_rect.map(|r| r.height),
            floating_x: self.floating_rect.map(|r| r.x),
            floating_y: self.floating_rect.map(|r| r.y),
            floating_width: self.floating_rect.map(|r| r.width),
            floating_height: self.floating_rect.map(|r| r.height),
            window_maximized: self.window_maximized,
            last_track: self.last_track.clone(),
            last_position_ms: self.last_position_ms,
            list_item_height_pct: self.list_item_height_pct,
            settings_sidebar_width: self.settings_sidebar_width,
            animation: self.animation.clone(),
        }
    }

    pub fn persist(&self) {
        let _ = self.settings().save_to(&self.settings_path);
    }
}

pub fn fmt_time(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::LocalFolderSource;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Records calls instead of touching an audio device.
    #[derive(Default)]
    struct FakeEngine {
        played: Vec<PathBuf>,
        status: Option<PlaybackStatus>,
        finished: bool,
        pos: Duration,
    }
    type Shared = Rc<RefCell<FakeEngine>>;
    struct FakeHandle(Shared);
    impl AudioEngine for FakeHandle {
        fn play(&mut self, path: &Path) -> Result<(), String> {
            let mut e = self.0.borrow_mut();
            e.played.push(path.to_path_buf());
            e.status = Some(PlaybackStatus::Playing);
            e.pos = Duration::ZERO;
            Ok(())
        }
        fn pause(&mut self) {
            self.0.borrow_mut().status = Some(PlaybackStatus::Paused);
        }
        fn resume(&mut self) {
            self.0.borrow_mut().status = Some(PlaybackStatus::Playing);
        }
        fn stop(&mut self) {
            self.0.borrow_mut().status = Some(PlaybackStatus::Stopped);
        }
        fn seek(&mut self, p: Duration) -> Result<(), String> {
            self.0.borrow_mut().pos = p;
            Ok(())
        }
        fn set_volume(&mut self, _g: f32) {}
        fn position(&self) -> Duration {
            self.0.borrow().pos
        }
        fn duration(&self) -> Option<Duration> {
            Some(Duration::from_secs(100))
        }
        fn status(&self) -> PlaybackStatus {
            self.0.borrow().status.unwrap_or(PlaybackStatus::Stopped)
        }
        fn take_finished(&mut self) -> bool {
            let mut e = self.0.borrow_mut();
            std::mem::take(&mut e.finished)
        }
        fn probe_duration(&self, _p: &Path) -> Option<Duration> {
            Some(Duration::from_secs(61))
        }
    }

    struct Fixture {
        dir: PathBuf,
    }
    impl Fixture {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("1by1-player-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("sub")).unwrap();
            for f in ["a1.mp3", "a2.mp3", "a3.mp3"] {
                std::fs::write(dir.join(f), b"xx").unwrap();
            }
            Self { dir }
        }
        fn state(&self, shared: Shared) -> PlayerState {
            let settings = Settings { last_path: self.dir.to_string_lossy().into(), ..Default::default() };
            PlayerState::new(
                Box::new(LocalFolderSource::new()),
                Box::new(FakeHandle(shared)),
                settings,
                self.dir.join("settings.json"),
            )
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn names(s: &Shared) -> Vec<String> {
        s.borrow().played.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn restores_last_folder_and_lists_it() {
        let f = Fixture::new("restore");
        let s = f.state(Default::default());
        let list: Vec<_> = s.entries.iter().map(|e| e.display_name.clone()).collect();
        assert_eq!(list, vec!["[..]", "[sub]", "a1.mp3", "a2.mp3", "a3.mp3"]);
        assert_eq!(s.selected, Some(0));
    }

    #[test]
    fn plays_through_folder_and_stops_at_end_without_repeat() {
        let f = Fixture::new("seq");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.activate(2); // a1
        assert_eq!(s.now_playing_title(), "a1.mp3");
        s.next();
        s.next();
        s.next(); // past the end -> stop
        assert_eq!(names(&shared), vec!["a1.mp3", "a2.mp3", "a3.mp3"]);
        assert_eq!(s.status(), PlaybackStatus::Stopped);
        assert_eq!(s.now_playing_title(), "(nothing playing)");
    }

    #[test]
    fn repeat_all_wraps_and_auto_end_advances() {
        let f = Fixture::new("all");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.repeat_mode = RepeatMode::RepeatAll;
        s.activate(4); // a3
        shared.borrow_mut().finished = true;
        assert!(s.tick());
        assert_eq!(names(&shared), vec!["a3.mp3", "a1.mp3"]);
        s.prev();
        assert_eq!(names(&shared).last().unwrap(), "a3.mp3");
    }

    #[test]
    fn repeat_one_replays_on_auto_end_only() {
        let f = Fixture::new("one");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.repeat_mode = RepeatMode::RepeatOne;
        s.activate(2);
        shared.borrow_mut().finished = true;
        s.tick();
        assert_eq!(names(&shared), vec!["a1.mp3", "a1.mp3"]);
        s.next();
        assert_eq!(names(&shared).last().unwrap(), "a2.mp3");
    }

    #[test]
    fn play_pause_and_stop() {
        let f = Fixture::new("pp");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.toggle_play_pause(); // nothing selected that is audio -> first audio row
        assert_eq!(names(&shared), vec!["a1.mp3"]);
        s.toggle_play_pause();
        assert_eq!(s.status(), PlaybackStatus::Paused);
        s.toggle_play_pause();
        assert_eq!(s.status(), PlaybackStatus::Playing);
        s.stop();
        assert_eq!(s.status(), PlaybackStatus::Stopped);
    }

    #[test]
    fn navigation_selection_and_persistence() {
        let f = Fixture::new("nav");
        let mut s = f.state(Default::default());
        s.move_selection(1);
        assert_eq!(s.selected, Some(1));
        s.activate_selected(); // enter "sub"
        assert!(s.current_path.as_ref().unwrap().ends_with("sub"));
        s.go_up();
        assert_eq!(s.current_path.as_deref(), Some(f.dir.as_path()));
        let saved = Settings::load_from(&f.dir.join("settings.json"));
        assert_eq!(Path::new(&saved.last_path), f.dir.as_path());
    }

    #[test]
    fn folder_status_counts_tracks() {
        let f = Fixture::new("status");
        let mut s = f.state(Default::default());
        assert_eq!(s.folder_status(), "3 tracks · 00:00…");
        let generation = s.nav_generation;
        let paths = s.pending_durations();
        for p in paths {
            s.apply_duration(generation, &p, Some(Duration::from_secs(61)));
        }
        assert_eq!(s.folder_status(), "3 tracks · 03:03");
    }
    #[test]
    fn eq_presets_bands_speed_and_reset_update_state_and_persist() {
        let f = Fixture::new("eq");
        let mut s = f.state(Default::default());
        assert!(s.eq_enabled);
        assert_eq!(s.eq_preset, "Flat");

        s.apply_eq_preset("Rock");
        assert_eq!(s.eq_preset, "Rock");
        assert_eq!(s.eq_gains[0], 4.0);
        s.apply_eq_preset("does not exist");
        assert_eq!(s.eq_preset, "Rock");

        s.set_eq_band(0, 1.0);
        assert_eq!(s.eq_preset, "Custom");
        s.set_eq_band(3, 40.0); // clamped to +12
        assert_eq!(s.eq_gains[3], 12.0);
        s.set_eq_band(99, 3.0); // out of range ignored
        s.persist();

        s.set_speed(9.0);
        assert_eq!(s.speed, 5.0);
        s.set_speed(1.5);
        s.set_pitch(-30.0);
        assert_eq!(s.pitch, -10.0);
        s.set_eq_enabled(false);
        s.persist();

        let saved = Settings::load_from(&f.dir.join("settings.json"));
        assert!(!saved.eq_enabled);
        assert_eq!(saved.eq_preset, "Custom");
        assert_eq!(saved.eq_gains[0], 1.0);
        assert_eq!(saved.eq_gains[3], 12.0);
        assert_eq!(saved.speed, 1.5);
        assert_eq!(saved.pitch, -10.0);

        // restored on the next start
        let settings = Settings::load_from(&f.dir.join("settings.json"));
        let again = PlayerState::new(
            Box::new(LocalFolderSource::new()),
            Box::new(FakeHandle(Default::default())),
            settings,
            f.dir.join("settings.json"),
        );
        assert_eq!(again.eq_gains[3], 12.0);
        assert_eq!(again.speed, 1.5);
        assert!(!again.eq_enabled);

        s.reset_eq();
        assert_eq!(s.eq_gains, [0.0; 10]);
        assert_eq!(s.eq_preset, "Flat");
        assert_eq!(s.speed, 1.0);
        assert_eq!(s.pitch, 0.0);
        let saved = Settings::load_from(&f.dir.join("settings.json"));
        assert_eq!(saved.speed, 1.0);
        assert!(!saved.eq_enabled); // Reset leaves the enable toggle alone
    }

    #[test]
    fn shuffle_toggle_is_independent_of_repeat_and_persisted() {
        let f = Fixture::new("shuffle-toggle");
        let mut s = f.state(Default::default());
        assert!(!s.shuffle);
        s.toggle_shuffle();
        assert!(s.shuffle);
        assert_eq!(s.repeat_mode, RepeatMode::None);
        s.cycle_repeat();
        assert_eq!(s.repeat_mode, RepeatMode::RepeatAll);
        assert!(s.shuffle);
        let saved = s.settings();
        assert!(saved.shuffle);
        assert_eq!(saved.repeat_mode, RepeatMode::RepeatAll);
        s.toggle_shuffle();
        assert!(!s.shuffle);
        assert_eq!(s.repeat_mode, RepeatMode::RepeatAll);
    }

    #[test]
    fn shuffle_with_repeat_all_keeps_playing_random_other_tracks() {
        let f = Fixture::new("shuffle-all");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.shuffle = true;
        s.repeat_mode = RepeatMode::RepeatAll;
        s.activate(2);
        for _ in 0..12 {
            shared.borrow_mut().finished = true;
            assert!(s.tick());
            assert_eq!(s.status(), PlaybackStatus::Playing);
        }
        let played = names(&shared);
        assert_eq!(played.len(), 13);
        for w in played.windows(2) {
            assert_ne!(w[0], w[1], "shuffle repeated the same track: {played:?}");
        }
    }

    #[test]
    fn legacy_shuffle_setting_loads_as_shuffle_on() {
        let f = Fixture::new("shuffle-legacy");
        let settings: crate::state::settings::Settings =
            serde_json::from_str(r#"{ "repeat_mode": "Shuffle" }"#).unwrap();
        let settings = crate::state::settings::Settings { last_path: f.dir.to_string_lossy().into(), ..settings.sanitized() };
        let s = PlayerState::new(
            Box::new(LocalFolderSource::new()),
            Box::new(FakeHandle(Default::default())),
            settings,
            f.dir.join("settings.json"),
        );
        assert!(s.shuffle);
        assert_eq!(s.repeat_mode, RepeatMode::None);
    }

    #[test]
    fn media_commands_control_playback_and_sync_metadata() {
        use crate::platform::{MediaCommand, MediaPlaybackState};
        let f = Fixture::new("media-cmd");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());

        assert_eq!(s.media_metadata().status, MediaPlaybackState::Stopped);
        s.apply_media_command(MediaCommand::Play);
        assert_eq!(s.status(), PlaybackStatus::Playing);
        let meta = s.media_metadata();
        assert_eq!(meta.status, MediaPlaybackState::Playing);
        assert_eq!(meta.title, "a1.mp3");
        assert!(!meta.subtitle.is_empty());

        s.apply_media_command(MediaCommand::Pause);
        assert_eq!(s.status(), PlaybackStatus::Paused);
        assert_eq!(s.media_metadata().status, MediaPlaybackState::Paused);

        s.apply_media_command(MediaCommand::Play);
        assert_eq!(s.status(), PlaybackStatus::Playing);

        s.apply_media_command(MediaCommand::Next);
        assert_eq!(s.now_playing_title(), "a2.mp3");
        assert_eq!(s.media_metadata().title, "a2.mp3");

        s.apply_media_command(MediaCommand::Previous);
        assert_eq!(s.now_playing_title(), "a1.mp3");

        s.apply_media_command(MediaCommand::TogglePlayPause);
        assert_eq!(s.status(), PlaybackStatus::Paused);

        s.apply_media_command(MediaCommand::Stop);
        assert_eq!(s.status(), PlaybackStatus::Stopped);
        assert_eq!(s.media_metadata().status, MediaPlaybackState::Stopped);
        assert_eq!(s.media_metadata().title, "");
    }

    #[test]
    fn taskbar_progress_setting_toggles_and_persists() {
        let f = Fixture::new("tb-toggle");
        let mut s = f.state(Default::default());
        assert!(s.taskbar_progress);
        s.set_taskbar_progress(false);
        assert!(!s.taskbar_progress);
        assert!(!s.settings().taskbar_progress);
        let loaded = crate::state::settings::Settings::load_from(&f.dir.join("settings.json"));
        assert!(!loaded.taskbar_progress);
    }

    #[test]
    fn cli_launch_args_parse_and_apply_cleanly() {
        let f = Fixture::new("cli-launch");
        let file = f.dir.join("a2.mp3");
        let sub = f.dir.join("sub");
        let missing = f.dir.join("does-not-exist.mp3");

        assert_eq!(parse_launch_args(Vec::<&str>::new()), LaunchTarget::Default);
        assert_eq!(parse_launch_args(["--unknown-flag"]), LaunchTarget::Default);
        assert_eq!(parse_launch_args([missing.as_os_str()]), LaunchTarget::Default);
        assert_eq!(parse_launch_args([sub.as_os_str()]), LaunchTarget::OpenDir(sub.clone()));
        assert_eq!(parse_launch_args([file.as_os_str()]), LaunchTarget::PlayFile(file.clone()));
        assert_eq!(
            parse_launch_args(["--unknown", "--open-folder", &file.to_string_lossy()]),
            LaunchTarget::OpenFolderForFile(file.clone())
        );

        // PlayFile: navigates to parent, selects a2.mp3, starts playback
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        s.apply_launch_target(LaunchTarget::PlayFile(file.clone()));
        assert_eq!(s.status(), PlaybackStatus::Playing);
        assert_eq!(s.now_playing_title(), "a2.mp3");
        assert_eq!(s.selected.and_then(|i| s.entries.get(i)).map(|e| e.display_name.as_str()), Some("a2.mp3"));

        // OpenFolderForFile: navigates to parent, selects a2.mp3, does NOT auto-play
        let shared2: Shared = Default::default();
        let mut s2 = f.state(shared2.clone());
        s2.apply_launch_target(LaunchTarget::OpenFolderForFile(file.clone()));
        assert_eq!(s2.status(), PlaybackStatus::Stopped);
        assert_eq!(s2.selected.and_then(|i| s2.entries.get(i)).map(|e| e.display_name.as_str()), Some("a2.mp3"));

        // OpenDir: opens sub directly
        let mut s3 = f.state(Default::default());
        s3.apply_launch_target(LaunchTarget::OpenDir(sub.clone()));
        assert_eq!(s3.current_path.as_deref(), Some(sub.as_path()));
    }

    fn play_row(s: &mut PlayerState, name: &str) {
        let ix = s.entries.iter().position(|e| e.display_name == name).unwrap();
        s.activate(ix);
    }

    fn np_name(s: &PlayerState) -> Option<String> {
        s.now_playing.as_ref().map(|e| e.display_name.clone())
    }

    #[test]
    fn rename_of_playing_track_resumes_at_same_position_under_new_name() {
        let f = Fixture::new("rename-playing");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        play_row(&mut s, "a2.mp3");
        s.seek_to(Duration::from_secs(42));
        let old = f.dir.join("a2.mp3");
        assert!(s.rename_entry(&old, "renamed"));
        let new = f.dir.join("renamed.mp3");
        assert!(!old.exists() && new.exists());
        assert_eq!(s.status(), PlaybackStatus::Playing);
        assert_eq!(s.position(), Duration::from_secs(42));
        assert_eq!(np_name(&s).as_deref(), Some("renamed.mp3"));
        assert_eq!(shared.borrow().played.last().unwrap(), &new);
        assert!(s.entries.iter().any(|e| e.path == new));
        assert!(!s.entries.iter().any(|e| e.path == old));
        assert_eq!(s.selected.and_then(|i| s.entries.get(i)).map(|e| e.path.clone()), Some(new.clone()));
        // the playlist follows the rename: next goes to a3
        s.next();
        assert_eq!(np_name(&s).as_deref(), Some("a3.mp3"));
    }

    #[test]
    fn rename_of_paused_track_stays_paused_and_other_tracks_are_untouched() {
        let f = Fixture::new("rename-paused");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        play_row(&mut s, "a1.mp3");
        s.seek_to(Duration::from_secs(7));
        s.pause();
        assert!(s.rename_entry(&f.dir.join("a1.mp3"), "first"));
        assert_eq!(s.status(), PlaybackStatus::Paused);
        assert_eq!(s.position(), Duration::from_secs(7));
        assert_eq!(np_name(&s).as_deref(), Some("first.mp3"));

        // renaming a track that is not loaded leaves playback alone
        let before = shared.borrow().played.len();
        assert!(s.rename_entry(&f.dir.join("a3.mp3"), "third"));
        assert_eq!(shared.borrow().played.len(), before);
        assert_eq!(s.status(), PlaybackStatus::Paused);
        assert_eq!(np_name(&s).as_deref(), Some("first.mp3"));
    }

    #[test]
    fn rename_failure_keeps_dialog_error_and_playback() {
        let f = Fixture::new("rename-fail");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        play_row(&mut s, "a1.mp3");
        s.seek_to(Duration::from_secs(5));
        assert!(!s.rename_entry(&f.dir.join("a1.mp3"), "a2"));
        assert!(f.dir.join("a1.mp3").exists());
        assert!(s.notice().unwrap_or("").contains("already there"));
        assert_eq!(s.status(), PlaybackStatus::Playing);
        assert_eq!(s.position(), Duration::from_secs(5));
        assert_eq!(np_name(&s).as_deref(), Some("a1.mp3"));
        assert!(!s.rename_entry(&f.dir.join("a1.mp3"), "bad|name"));
    }

    #[test]
    fn delete_of_playing_track_advances_to_next_and_stops_after_last() {
        let f = Fixture::new("delete-playing");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        play_row(&mut s, "a2.mp3");
        assert!(s.delete_entry(&f.dir.join("a2.mp3")));
        assert!(!f.dir.join("a2.mp3").exists());
        assert_eq!(s.status(), PlaybackStatus::Playing);
        assert_eq!(np_name(&s).as_deref(), Some("a3.mp3"));
        assert!(!s.entries.iter().any(|e| e.display_name == "a2.mp3"));

        // deleting the last track falls back to the previous one
        assert!(s.delete_entry(&f.dir.join("a3.mp3")));
        assert_eq!(np_name(&s).as_deref(), Some("a1.mp3"));
        assert_eq!(s.status(), PlaybackStatus::Playing);

        // deleting the only remaining track clears now playing
        assert!(s.delete_entry(&f.dir.join("a1.mp3")));
        assert_eq!(s.status(), PlaybackStatus::Stopped);
        assert_eq!(np_name(&s), None);
        assert!(!s.entries.iter().any(|e| e.is_audio()));
    }

    #[test]
    fn delete_of_paused_track_loads_next_paused_and_unrelated_delete_keeps_playback() {
        let f = Fixture::new("delete-paused");
        let shared: Shared = Default::default();
        let mut s = f.state(shared.clone());
        play_row(&mut s, "a1.mp3");
        // deleting another file does not disturb the playing track
        assert!(s.delete_entry(&f.dir.join("a3.mp3")));
        assert_eq!(s.status(), PlaybackStatus::Playing);
        assert_eq!(np_name(&s).as_deref(), Some("a1.mp3"));

        s.pause();
        assert!(s.delete_entry(&f.dir.join("a1.mp3")));
        assert_eq!(np_name(&s).as_deref(), Some("a2.mp3"));
        assert_eq!(s.status(), PlaybackStatus::Paused);
    }

    #[test]
    fn shuffle_bag_visits_every_track_once_per_cycle() {
        for n in [10usize, 25] {
            let f = Fixture::new(&format!("bag-{n}"));
            for i in 4..=n {
                std::fs::write(f.dir.join(format!("a{i}.mp3")), b"xx").unwrap();
            }
            let shared: Shared = Default::default();
            let mut s = f.state(shared.clone());
            s.shuffle = true;
            s.repeat_mode = RepeatMode::RepeatAll;
            s.activate(2);
            for _ in 1..n {
                s.next();
            }
            let played = names(&shared);
            let first: Vec<_> = played[played.len() - n..].to_vec();
            let mut uniq = first.clone();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), n, "cycle of {n} had duplicates: {first:?}");

            let k = if n >= 4 { (n / 3).min(2).max(1) } else { 1 };
            let tail: Vec<_> = first[first.len() - k..].to_vec();
            for _ in 0..k {
                s.next();
            }
            let after = names(&shared);
            let prefix: Vec<_> = after[after.len() - k..].to_vec();
            for t in &prefix {
                assert!(!tail.contains(t), "new cycle prefix {prefix:?} repeats previous tail {tail:?}");
            }
            let mut second_seen = prefix.clone();
            second_seen.sort();
            second_seen.dedup();
            assert_eq!(second_seen.len(), k, "new cycle prefix repeated itself: {prefix:?}");

            // Prev walks back through the played shuffle order, including across the cycle boundary.
            let history = names(&shared);
            for step in 1..history.len() {
                s.prev();
                let now = names(&shared);
                let expected = &history[history.len() - 1 - step];
                assert_eq!(now.last().unwrap(), expected, "Prev step {step} did not follow played shuffle order");
            }
        }
    }

    #[test]
    fn normal_and_floating_window_geometry_persist_independently() {
        use crate::platform::{SavedWindowRect as R, geometry};
        use crate::state::settings::WindowMode;
        let f = Fixture::new("window-geometry");
        let path = f.dir.join("settings.json");
        let normal = R { x: 120, y: 80, width: 640, height: 700 };
        let changed_normal = R { x: 200, y: 100, width: 800, height: 600 };
        let floating = R { x: 700, y: 300, width: 320, height: 220 };

        {
            let mut s = f.state(Default::default());
            assert_eq!(s.floating_rect, None);
            s.record_window_geometry(false, Some(normal), true);
            s.set_window_mode(WindowMode::FloatingCassette);
            let first = geometry::floating_entry(normal, s.floating_rect, 0.5, 1.0, 160, 1200, None);
            assert_eq!((first.width, first.height), (160, 320));
            s.record_window_geometry(true, Some(first), false);
            s.record_window_geometry(true, Some(floating), false);
            s.record_window_geometry(true, None, false);
        }

        let saved = Settings::load_from(&path);
        let mut s = PlayerState::new(
            Box::new(LocalFolderSource::new()),
            Box::new(FakeHandle(Default::default())),
            saved,
            path.clone(),
        );
        assert_eq!(s.window_mode, WindowMode::FloatingCassette);
        assert_eq!(s.floating_rect, Some(floating));
        assert_eq!(s.window_rect, Some(normal));
        assert!(s.window_maximized);

        s.set_window_mode(WindowMode::ExpandedCassette);
        assert_eq!(geometry::normal_exit(s.window_rect.unwrap(), None), normal);
        s.record_window_geometry(false, Some(changed_normal), false);
        let again = Settings::load_from(&path);
        assert_eq!(again.saved_window_rect(), Some(changed_normal));
        assert!(!again.window_maximized);
        assert_eq!(again.saved_floating_rect(), Some(floating));
    }
}
