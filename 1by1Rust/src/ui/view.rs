//! Root GPUI view: breadcrumb, browser list, now playing + seek, transport + volume, status bar.

use crate::audio::PlaybackStatus;
use crate::audio::eq;
use crate::audio::speed;
use crate::source::EntryKind;
use crate::platform::{self, TaskbarState};
use crate::source::BrowserEntry;
use crate::state::row_menu::{self, RowMenu};
use crate::state::PlayerState;
use crate::state::player::fmt_time;
use crate::state::RepeatMode;
use crate::ui::assets::{icon_element, icon_path};
use crate::ui::fonts;
use crate::ui::scrollbar::{self, ScrollDrag, ScrollMetrics, ScrollTarget};
use crate::ui::settings_categories::SettingsCategory;
use crate::ui::tags_ui;
use crate::ui::theme::{self, Theme};
use gpui::{ Bounds, BoxShadow, hsla, Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollStrategy, SharedString,
    ScrollHandle, UniformListScrollHandle, Window, WindowControlArea, deferred, canvas, div, img,
    prelude::*, px, relative, rems, rgb, svg, uniform_list,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Diameter of a horizontal slider's round thumb, in rems (the slider itself is 1 rem tall).
const SLIDER_THUMB_REM: f32 = 0.75;

#[derive(Clone, Copy, PartialEq, Eq)]

enum Slider {
    Seek,
    Volume,
    EqBand(usize),
    Speed,
    Pitch,
}

/// In-progress drag of the Settings sidebar divider.
#[derive(Clone, Copy)]
struct SettingsSidebarDrag {
    /// Pointer x where the drag started.
    start_x: Pixels,
    /// Sidebar width (rem) when the drag started, so grabbing off-centre does not jump.
    start_width_rem: f32,
}

pub struct PlayerView {
    pub state: PlayerState,
    theme: Theme,
    focus: FocusHandle,
    list_scroll: UniformListScrollHandle,
    settings_scroll: ScrollHandle,
    sidebar_scroll: ScrollHandle,
    eq_scroll: ScrollHandle,
    font_dropdown_scroll: ScrollHandle,
    /// Scroll position of the TAGS/FILE column in the Track Details dialog.
    details_scroll: ScrollHandle,
    list_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    settings_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    sidebar_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    eq_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    font_dropdown_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    details_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll_drag: Option<ScrollDrag>,
    settings_category: SettingsCategory,
    seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    volume_bounds: Rc<Cell<Bounds<Pixels>>>,
    eq_band_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    speed_bounds: Rc<Cell<Bounds<Pixels>>>,
    pitch_bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: Option<Slider>,
    /// A slider drag was ended by the window-level release handler (equalizer panel); the root's
    /// mouse-up then swallows that release so it does not click whatever is underneath.
    slider_release_pending: bool,
    /// Drag of the Settings sidebar divider, if any.
    settings_sidebar_drag: Option<SettingsSidebarDrag>,
    /// The divider drag was ended by the window-level release handler; the Settings overlay's
    /// mouse-up then swallows that release so nothing underneath reacts to it.
    settings_sidebar_release_pending: bool,
    /// Bounds of the Settings body row (sidebar + divider + content), measured during prepaint.
    settings_split_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// While dragging the seek bar, the preview position (applied on release).
    seek_preview: Option<f32>,
    focused_once: bool,
    settings_open: bool,
    eq_open: bool,
    /// Preset dropdown inside the equalizer panel is open.
    eq_preset_menu_open: bool,
    /// Which font dropdown (English or Persian) is currently open in Settings -> Font.
    open_font_dropdown: Option<FontDropdownKind>,
    /// Animation / dancer popup dropdown in Settings -> Display is open.
    animation_dropdown_open: bool,
    /// Cached list of all installed font family names from the OS text system.
    system_fonts_cache: Vec<String>,
    /// Set once the window icon has been applied (the HWND may not exist on the first frame).
    icon_applied: bool,
    /// Last border colour + dark flag pushed to DWM (re-applied when the theme changes).
    border_applied: Option<(u32, bool)>,
    /// Animated cassette shown at the right of the now-playing title, above the track time.
    cassette: crate::ui::cassette::CassetteWidget,
    /// Lazy single-active-dancer frame cache + speed-scaled animator for Expanded & Floating views.
    dancer: crate::ui::dancer::DancerWidget,
    /// Live tape-spool + reel overlay (crop of the cassette), rebuilt when progress or angle changes.
    cassette_overlay: Option<std::sync::Arc<gpui::RenderImage>>,
    cassette_overlay_key: Option<(u32, u32, u32, u8, u8, u8)>,
    /// Same overlay at the mini shell's resolution, for the small cassette in the now-playing row
    /// (the full-resolution overlay would be minified ~10x there and look pixelated).
    cassette_overlay_compact: Option<std::sync::Arc<gpui::RenderImage>>,
    cassette_overlay_mini: Option<std::sync::Arc<gpui::RenderImage>>,
    /// Overlay key each cached overlay variant was built for (variants not on screen are not rebuilt).
    cassette_overlay_full_key: Option<(u32, u32, u32, u8, u8, u8)>,
    cassette_overlay_compact_key: Option<(u32, u32, u32, u8, u8, u8)>,
    cassette_overlay_mini_key: Option<(u32, u32, u32, u8, u8, u8)>,
    /// Cached size of the now-playing file, so the status bar does not stat the disk every frame.
    now_file_len: std::cell::RefCell<Option<(std::path::PathBuf, Option<u64>)>>,
    /// The cassette is expanded to fill the window width above the seek slider.
    cassette_expanded: bool,
    /// True when the window is in frameless, transparent, always-on-top floating cassette mode.
    floating_cassette: bool,
    /// Bounds of the expanded cassette area (content box), measured during prepaint.
    cassette_area_bounds: Rc<Cell<Bounds<Pixels>>>,
    context_menu: Option<ContextMenu>,
    prompt: Option<Prompt>,
    /// Track Details dialog (tags, cover art, technical info).
    details: Option<tags_ui::DetailsDialog>,
    /// Tags of the loaded track, read in the background for the now-playing area.
    now_tags: Option<tags_ui::LoadedTags>,
    /// Path whose tags are being read right now (avoids duplicate background reads).
    now_tags_pending: Option<std::path::PathBuf>,
    integration_state: platform::IntegrationState,
    integration_status: Option<String>,
    /// Visual Studio VSIX embedding config (empty in standalone mode).
    embed: platform::EmbedConfig,
    /// True once the GPUI HWND has been reparented into the VS host container.
    embed_attached: bool,
    /// Visual Studio Environment English font family (used instead of settings.font_family in embed mode).
    vs_font_family: Option<String>,
    /// Duplex Named Pipe IPC client to Visual Studio (None in standalone mode).
    ipc: Option<platform::IpcClient>,
    /// Last track title sent to Visual Studio over IPC to avoid duplicate messages.
    last_sent_title: String,
    _tick: gpui::Task<()>,
}

struct ContextMenu {
    entry: BrowserEntry,
    menu: RowMenu,
    position: Point<Pixels>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FontDropdownKind {
    English,
    Persian,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptKind {
    Rename,
    Delete,
    SeparateStems,
}

struct Prompt {
    kind: PromptKind,
    entry: BrowserEntry,
    input: String,
    /// True while the whole text behaves as selected (first typed char replaces it).
    select_all: bool,
    error: Option<String>,
    stem_selection: crate::audio::separation::StemSelection,
}

/// Layered drop shadow for floating panels and menus. Stronger than the stock shadow
/// (alpha 0.1) so the panel clearly lifts off both dark and light backgrounds.
fn floating_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(12.), hsla(0., 0., 0., 0.45)).blur_radius(px(32.)).spread_radius(px(-4.)),
        BoxShadow::new(px(0.), px(4.), hsla(0., 0., 0., 0.32)).blur_radius(px(12.)).spread_radius(px(-2.)),
        BoxShadow::new(px(0.), px(0.), hsla(0., 0., 0., 0.30)).blur_radius(px(1.)).spread_radius(px(0.5)),
    ]
}

/// Small hover label for titlebar buttons (e.g. "Always on top").
struct TitlebarTooltip {
    text: SharedString,
    theme: Theme,
}

impl Render for TitlebarTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .bg(t.bg)
            .border_1()
            .border_color(t.subtle.opacity(0.6))
            .shadow_md()
            .text_size(px(12.0))
            .text_color(t.fg)
            .whitespace_nowrap()
            .child(self.text.clone())
    }
}

/// Pill toggle switch shared by the Equalizer enable switch and every boolean Settings option,
/// so they all look identical: rounded pill track in the accent colour when on / subtle when
/// off, with a crisp circular thumb on the right when on and on the left when off.
/// The caller attaches the click handler.
fn render_toggle_switch(id: impl Into<gpui::ElementId>, enabled: bool, t: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .w(rems(2.0))
        .h(rems(1.125))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .bg(if enabled { t.accent } else { t.subtle })
        .child(
            div()
                .absolute()
                .top(rems(0.125))
                .when(enabled, |d| d.right(rems(0.125)))
                .when(!enabled, |d| d.left(rems(0.125)))
                .size(rems(0.875))
                .rounded_full()
                .bg(if enabled { t.bg } else { t.fg }),
        )
}

impl PlayerView {
    pub fn new(state: PlayerState, embed: platform::EmbedConfig, cx: &mut Context<Self>) -> Self {
        let is_embedded = embed.is_embedded();
        let theme = if is_embedded {
            let (bg, fg, accent) = embed.vs_theme_colors();
            Theme::from_vs_theme(bg, fg, accent)
        } else {
            Theme::resolve(&state.theme)
        };
        let vs_font_family = if is_embedded {
            embed.vs_font_family().map(|s| s.to_string())
        } else {
            None
        };
        let ipc = if is_embedded {
            let client = embed.ipc_pipe.as_deref().and_then(platform::IpcClient::connect);
            if let Some(ref c) = client {
                c.send(&platform::IpcOutbound::Ready);
            }
            client
        } else {
            None
        };
        let tick = cx.spawn(async move |this, cx| {
            let mut step: u32 = 0;
            loop {
                let wait_ms = if is_embedded {
                    50
                } else if platform::is_taskbar_thumbnail_active() {
                    55
                } else {
                    80
                };
                cx.background_executor().timer(Duration::from_millis(wait_ms)).await;
                step = step.wrapping_add(1);
                let alive = this.update(cx, |this, cx| {
                    let had_ipc = this.poll_ipc(cx);
                    let cmds = if this.is_embedded() {
                        Vec::new()
                    } else {
                        platform::drain_media_commands()
                    };
                    let had_cmds = !cmds.is_empty();
                    for cmd in cmds {
                        this.state.apply_media_command(cmd);
                    }
                    let ticked = this.state.tick();
                    let playing = this.state.status() == PlaybackStatus::Playing;
                    let thumb_active = !this.is_embedded() && playing && platform::is_taskbar_thumbnail_active();
                    if thumb_active {
                        this.cassette.set_tape_progress(this.cassette_tape_progress());
                        this.cassette.advance_with_speed(
                            crate::ui::cassette::Motion::Playing,
                            std::time::Instant::now(),
                            this.state.speed,
                        );
                        this.sync_taskbar_cassette();
                    }
                    if step % 25 == 0 {
                        this.persist_window_session();
                    }
                    if this.is_embedded() {
                        this.sync_ipc_title();
                    }
                    if had_ipc || had_cmds || ticked || (!this.is_embedded() && platform::has_floating_exit_request()) {
                        this.sync_platform_media();
                        cx.notify();
                    } else if this.state.is_separating() {
                        if playing && step % 2 == 0 {
                            this.sync_platform_media();
                        }
                        cx.notify();
                    } else if playing && step % 2 == 0 {
                        this.sync_platform_media();
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let mut view = Self {
            state,
            theme,
            focus: cx.focus_handle(),
            list_scroll: UniformListScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            eq_scroll: ScrollHandle::new(),
            font_dropdown_scroll: ScrollHandle::new(),
            details_scroll: ScrollHandle::new(),
            list_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            settings_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            sidebar_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            eq_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            font_dropdown_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            details_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            scroll_drag: None,
            settings_category: SettingsCategory::Display,
            seek_bounds: Rc::new(Cell::new(Bounds::default())),
            volume_bounds: Rc::new(Cell::new(Bounds::default())),
            eq_band_bounds: (0..eq::BAND_COUNT).map(|_| Rc::new(Cell::new(Bounds::default()))).collect(),
            speed_bounds: Rc::new(Cell::new(Bounds::default())),
            pitch_bounds: Rc::new(Cell::new(Bounds::default())),
            dragging: None,
            slider_release_pending: false,
            settings_sidebar_drag: None,
            settings_sidebar_release_pending: false,
            settings_split_bounds: Rc::new(Cell::new(Bounds::default())),
            seek_preview: None,
            focused_once: false,
            settings_open: false,
            eq_open: false,
            eq_preset_menu_open: false,
            open_font_dropdown: None,
            animation_dropdown_open: false,
            system_fonts_cache: cx.text_system().all_font_names(),
            icon_applied: false,
            border_applied: None,
            cassette: crate::ui::cassette::CassetteWidget::default(),
            dancer: crate::ui::dancer::DancerWidget::default(),
            cassette_overlay: None,
            cassette_overlay_key: None,
            cassette_overlay_compact: None,
            cassette_overlay_mini: None,
            cassette_overlay_full_key: None,
            cassette_overlay_compact_key: None,
            cassette_overlay_mini_key: None,
            now_file_len: std::cell::RefCell::new(None),
            cassette_expanded: false,
            floating_cassette: false,
            cassette_area_bounds: Rc::new(Cell::new(Bounds::default())),
            context_menu: None,
            prompt: None,
            details: None,
            now_tags: None,
            now_tags_pending: None,
            integration_state: platform::IntegrationState::default(),
            integration_status: None,
            embed,
            embed_attached: false,
            vs_font_family,
            ipc,
            last_sent_title: String::new(),
            _tick: tick,
        };
        view.load_durations(cx);
        view
    }

    fn is_embedded(&self) -> bool {
        self.embed.is_embedded()
    }

    /// Active English UI font family: Visual Studio's Environment font in --embed mode,
    /// or the user's chosen English font in standalone mode.
    fn effective_english_font(&self) -> String {
        if self.is_embedded() {
            if let Some(ref f) = self.vs_font_family {
                let trimmed = f.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
            return "Segoe UI".to_string();
        }
        fonts::resolve_english_family(&self.state.font_family)
    }

    fn poll_ipc(&mut self, cx: &mut Context<Self>) -> bool {
        let mut cmds = Vec::new();
        if let Some(ref ipc) = self.ipc {
            while let Some(cmd) = ipc.try_recv() {
                cmds.push(cmd);
            }
        }
        if cmds.is_empty() {
            return false;
        }
        let mut changed = false;
        for cmd in cmds {
            match cmd {
                platform::IpcCommand::SetTheme { bg, fg, accent, font } => {
                    self.theme = Theme::from_vs_theme(&bg, &fg, &accent);
                    if let Some(f) = font {
                        let trimmed = f.trim();
                        if !trimmed.is_empty() {
                            self.vs_font_family = Some(trimmed.to_string());
                        }
                    }
                    changed = true;
                }
                platform::IpcCommand::SetFont { font } => {
                    let trimmed = font.trim();
                    if !trimmed.is_empty() {
                        self.vs_font_family = Some(trimmed.to_string());
                        changed = true;
                    }
                }
                platform::IpcCommand::Resize { width, height } => {
                    platform::resize_embedded_window(width, height);
                }
                platform::IpcCommand::Focus => {
                    platform::focus_embedded_window();
                }
                platform::IpcCommand::Shutdown => {
                    cx.quit();
                }
            }
        }
        changed
    }

    fn sync_ipc_title(&mut self) {
        let Some(ref ipc) = self.ipc else { return; };
        let title = if self.state.status() == PlaybackStatus::Stopped {
            String::new()
        } else {
            self.state.media_metadata().title
        };
        if title != self.last_sent_title {
            self.last_sent_title = title.clone();
            ipc.send(&platform::IpcOutbound::TitleChanged { title });
        }
    }

    /// Probes track lengths off the UI thread, one by one, and applies them if the folder is still shown.
    fn load_durations(&mut self, cx: &mut Context<Self>) {
        let generation = self.state.nav_generation;
        let paths = self.state.pending_durations();
        if paths.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for path in paths {
                let probe = path.clone();
                let duration = cx
                    .background_executor()
                    .spawn(async move { crate::audio::probe_duration(&probe) })
                    .await;
                let stale = this.update(cx, |this, cx| {
                    if this.state.nav_generation != generation {
                        return true;
                    }
                    this.state.apply_duration(generation, &path, duration);
                    cx.notify();
                    false
                });
                if stale.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Horizontal fraction of a pointer inside a slider. The thumb centre only travels between
    /// one radius and width - radius (so the thumb never sticks out past the slider ends), and the
    /// mapping uses the same travel, so the thumb centre follows the pointer.
    fn fraction_at(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
        let w: f32 = bounds.size.width.into();
        if w <= 0.0 {
            return 0.0;
        }
        // The slider is 1 rem tall, so the thumb radius is a fixed fraction of its height.
        let h: f32 = bounds.size.height.into();
        let r = h * SLIDER_THUMB_REM / 2.0;
        let dx: f32 = (x - bounds.origin.x).into();
        let travel = w - 2.0 * r;
        if travel <= 0.0 {
            return (dx / w).clamp(0.0, 1.0);
        }
        ((dx - r) / travel).clamp(0.0, 1.0)
    }

    /// Vertical fraction (0 at the bottom, 1 at the top) of a pointer inside bounds.
    fn fraction_y_at(bounds: Bounds<Pixels>, y: Pixels) -> f32 {
        let h: f32 = bounds.size.height.into();
        if h <= 0.0 {
            return 0.0;
        }
        let dy: f32 = (y - bounds.origin.y).into();
        (1.0 - dy / h).clamp(0.0, 1.0)
    }

    fn apply_drag(&mut self, slider: Slider, pos: Point<Pixels>, commit: bool) {
        let x = pos.x;
        match slider {
            Slider::Seek => {
                let f = Self::fraction_at(self.seek_bounds.get(), x);
                self.seek_preview = Some(f);
                if commit {
                    let total = self.state.duration();
                    if self.state.status() != PlaybackStatus::Stopped && !total.is_zero() {
                        self.state.seek_to(total.mul_f32(f));
                    }
                    self.seek_preview = None;
                }
            }
            Slider::Volume => {
                let f = Self::fraction_at(self.volume_bounds.get(), x);
                self.state.set_volume(f);
            }
            Slider::EqBand(b) => {
                let f = Self::fraction_y_at(self.eq_band_bounds[b].get(), pos.y);
                let db = eq::GAIN_MIN_DB + f * (eq::GAIN_MAX_DB - eq::GAIN_MIN_DB);
                // snap to whole dB, and to exactly 0 dB near the centre
                let mut db = db.round();
                if db.abs() < 0.5 {
                    db = 0.0;
                }
                self.state.set_eq_band(b, db);
                if commit {
                    self.state.persist();
                }
            }
            Slider::Speed => {
                let f = Self::fraction_at(self.speed_bounds.get(), x);
                let v = speed::SPEED_MIN + f * (speed::SPEED_MAX - speed::SPEED_MIN);
                // 0.05x steps; snap to 1.00x nearby
                let mut v = (v * 20.).round() / 20.;
                if (v - 1.0).abs() < 0.051 {
                    v = 1.0;
                }
                self.state.set_speed(v);
                if commit {
                    self.state.persist();
                }
            }
            Slider::Pitch => {
                let f = Self::fraction_at(self.pitch_bounds.get(), x);
                let v = speed::PITCH_MIN + f * (speed::PITCH_MAX - speed::PITCH_MIN);
                self.state.set_pitch(v.round());
                if commit {
                    self.state.persist();
                }
            }
        }
    }

    fn scroll_selection_into_view(&self) {
        if let Some(i) = self.state.selected {
            self.list_scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if self.prompt.is_some() {
            self.on_prompt_key(ev, cx);
            return;
        }
        if self.details.is_some() {
            if key == "escape" || key == "enter" {
                self.details = None;
                cx.notify();
            }
            return;
        }
        if self.context_menu.is_some() {
            if self.floating_cassette && key == "escape" {
            self.exit_floating_cassette(window, cx);
            return;
        }
        if key == "escape" {
                self.context_menu = None;
                cx.notify();
            }
            return;
        }
        if self.eq_open {
            if self.floating_cassette && key == "escape" {
            self.exit_floating_cassette(window, cx);
            return;
        }
        if key == "escape" {
                if self.eq_preset_menu_open {
                    self.eq_preset_menu_open = false;
                } else {
                    self.eq_open = false;
                }
                cx.notify();
            }
            return;
        }
        if self.settings_open {
            if self.floating_cassette && key == "escape" {
            self.exit_floating_cassette(window, cx);
            return;
        }
        if key == "escape" {
                if self.open_font_dropdown.is_some() || self.animation_dropdown_open {
                    self.open_font_dropdown = None;
                    self.animation_dropdown_open = false;
                } else {
                    self.settings_open = false;
                }
                cx.notify();
            }
            return;
        }
        if self.floating_cassette && key == "escape" {
            self.exit_floating_cassette(window, cx);
            return;
        }
        if key == "escape" {
            // Toggle between the list and the full-width cassette; scroll position and selection are untouched.
            self.cassette_expanded = !self.cassette_expanded;
            if self.cassette_expanded {
                self.cassette_area_bounds.set(Bounds::default());
            }
            self.sync_window_mode();
            cx.notify();
            return;
        }
        let before = self.state.nav_generation;
        match key {
            "up" => {
                self.state.move_selection(-1);
                self.scroll_selection_into_view();
            }
            "down" => {
                self.state.move_selection(1);
                self.scroll_selection_into_view();
            }
            "home" => {
                self.state.select_index(0);
                self.scroll_selection_into_view();
            }
            "end" => {
                let last = self.state.entries.len().saturating_sub(1);
                self.state.select_index(last);
                self.scroll_selection_into_view();
            }
            "enter" => self.state.activate_selected(),
            "backspace" => self.state.go_up(),
            "space" => self.state.toggle_play_pause(),
            "left" => self.state.seek_by(-5.0),
            "right" => self.state.seek_by(5.0),
            "pageup" => self.state.adjust_volume(0.05),
            "pagedown" => self.state.adjust_volume(-0.05),
            "m" => self.state.toggle_mute(),
            "r" => self.state.cycle_repeat(),
            "h" => self.state.toggle_shuffle(),
            "s" => self.state.stop(),
            "f2" => {
                self.open_rename_for_selection(cx);
                return;
            }
            _ => return,
        }
        if self.state.nav_generation != before {
            self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.load_durations(cx);
        }
        cx.notify();
    }

    fn activate_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let before = self.state.nav_generation;
        self.state.activate(ix);
        if self.state.nav_generation != before {
            self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.load_durations(cx);
        }
        cx.notify();
    }

    fn navigate(&mut self, path: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.state.navigate_to(path);
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load_durations(cx);
        cx.notify();
    }



    /// Settings -> Display: "Display zoom" stepper, [ - ] 100% [ + ] (no slider).
    fn render_zoom_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let zoom = fonts::clamp_zoom(self.state.ui_zoom);
        let pct = (zoom * 100.).round() as i32;
        let step_button = |id: &'static str, label: &'static str, delta: f32| {
            div()
                .id(id)
                .w(rems(1.25))
                .h(rems(1.25))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(rems(0.25))
                .text_size(rems(0.875))
                .hover(|s| s.bg(t.hover))
                .cursor_pointer()
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        // 5 % steps, same as the former slider; saved immediately.
                        let z = fonts::clamp_zoom(this.state.ui_zoom);
                        let next = fonts::clamp_zoom(((z * 20.).round() + delta) / 20.);
                        if next != this.state.ui_zoom {
                            this.state.ui_zoom = next;
                            this.state.persist();
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.375))
            .child(step_button("zoom-minus", "\u{2212}", -1.0))
            .child(
                div()
                    .w(rems(3.25))
                    .flex_shrink_0()
                    .text_center()
                    .text_size(rems(0.78125))
                    .opacity(0.85)
                    .child(format!("{pct}%")),
            )
            .child(step_button("zoom-plus", "+", 1.0))
            .child(
                div()
                    .id("zoom-reset")
                    .ml(rems(0.25))
                    .px(rems(0.5))
                    .py(rems(0.125))
                    .rounded(rems(0.25))
                    .text_size(rems(0.75))
                    .text_color(t.accent)
                    .hover(|s| s.bg(t.hover))
                    .cursor_pointer()
                    .child("Reset")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.state.ui_zoom != 1.0 {
                                this.state.ui_zoom = 1.0;
                                this.state.persist();
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
    }

    /// Settings -> Display: "Item height" stepper, [ - ] 100% [ + ] (list row height, 50 %..=200 % in 5 % steps).
    fn render_item_height_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::state::settings::{
            LIST_ITEM_HEIGHT_PCT_DEFAULT, LIST_ITEM_HEIGHT_PCT_MAX, LIST_ITEM_HEIGHT_PCT_MIN, clamp_list_item_height_pct,
        };
        let t = self.theme;
        let pct = clamp_list_item_height_pct(self.state.list_item_height_pct);
        let step_button = |id: &'static str, label: &'static str, target: u16| {
            div()
                .id(id)
                .w(rems(1.25))
                .h(rems(1.25))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(rems(0.25))
                .text_size(rems(0.875))
                .hover(|s| s.bg(t.hover))
                .cursor_pointer()
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        // set_list_item_height_pct persists immediately.
                        this.state.set_list_item_height_pct(target);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.375))
            .child(step_button("item-height-minus", "\u{2212}", pct.saturating_sub(5).max(LIST_ITEM_HEIGHT_PCT_MIN)))
            .child(
                div()
                    .w(rems(3.25))
                    .flex_shrink_0()
                    .text_center()
                    .text_size(rems(0.78125))
                    .opacity(0.85)
                    .child(format!("{pct}%")),
            )
            .child(step_button("item-height-plus", "+", (pct + 5).min(LIST_ITEM_HEIGHT_PCT_MAX)))
            .child(
                div()
                    .id("item-height-reset")
                    .ml(rems(0.25))
                    .px(rems(0.5))
                    .py(rems(0.125))
                    .rounded(rems(0.25))
                    .text_size(rems(0.75))
                    .text_color(t.accent)
                    .hover(|s| s.bg(t.hover))
                    .cursor_pointer()
                    .child("Reset")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.state.set_list_item_height_pct(LIST_ITEM_HEIGHT_PCT_DEFAULT);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
    }

    fn render_integration_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let st = &self.integration_state;

        let checkbox = |checked: bool| {
            div()
                .w(rems(0.875))
                .h(rems(0.875))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(rems(0.1875))
                .border_1()
                .border_color(if checked { t.accent } else { t.subtle })
                .when(checked, |d| d.bg(t.accent).text_color(rgb(0xFFFFFF)))
                .text_size(rems(0.625))
                .font_weight(FontWeight::BOLD)
                .child(if checked { "✓" } else { "" })
        };

        let small_btn = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .px(rems(0.4375))
                .py(rems(0.1875))
                .rounded(rems(0.25))
                .border_1()
                .border_color(t.subtle)
                .hover(|h| h.bg(t.hover))
                .text_size(rems(0.6875))
                .cursor_pointer()
                .child(text)
        };

        let mut grid = div().flex().flex_col().gap(rems(0.25)).w_full();
        let mut idx = 0usize;
        for chunk in crate::source::AUDIO_EXTENSIONS.chunks(4) {
            let mut row = div().flex().flex_row().gap(rems(0.25)).w_full();
            for &ext in chunk {
                let checked = st.formats.contains(ext);
                let ext_owned = ext.to_string();
                row = row.child(
                    div()
                        .id(("fmt-chk", idx))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rems(0.3125))
                        .px(rems(0.375))
                        .py(rems(0.25))
                        .rounded(rems(0.25))
                        .border_1()
                        .border_color(if checked { t.accent } else { t.subtle })
                        .when(checked, |d| d.bg(t.accent.opacity(0.14)))
                        .when(!checked, |d| d.hover(|h| h.bg(t.hover)))
                        .cursor_pointer()
                        .child(checkbox(checked))
                        .child(div().text_size(rems(0.75)).truncate().child(format!(".{ext}")))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                if !this.integration_state.formats.remove(&ext_owned) {
                                    this.integration_state.formats.insert(ext_owned.clone());
                                }
                                this.integration_status = None;
                                cx.notify();
                            }),
                        ),
                );
                idx += 1;
            }
            for _ in chunk.len()..4 {
                row = row.child(div().flex_1().min_w_0());
            }
            grid = grid.child(row);
        }

        let ctx_row = |id: &'static str,
                       title: &'static str,
                       hint: &'static str,
                       checked: bool,
                       toggle: fn(&mut platform::IntegrationState)| {
            div()
                .id(id)
                .flex()
                .flex_row()
                .items_center()
                .gap(rems(0.5))
                .px(rems(0.5))
                .py(rems(0.375))
                .rounded(rems(0.25))
                .border_1()
                .border_color(if checked { t.accent } else { t.subtle })
                .when(checked, |d| d.bg(t.accent.opacity(0.14)))
                .when(!checked, |d| d.hover(|h| h.bg(t.hover)))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_size(rems(0.78125)).truncate().child(title))
                        .child(div().text_size(rems(0.65625)).opacity(0.65).truncate().child(hint)),
                )
                .child(render_toggle_switch((id, 1usize), checked, t))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        toggle(&mut this.integration_state);
                        this.integration_status = None;
                        cx.notify();
                    }),
                )
        };

        let status_msg = self.integration_status.clone();

        div()
            .flex()
            .flex_col()
            .gap(rems(0.5))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(rems(0.78125)).opacity(0.7).child("File formats"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(rems(0.25))
                            .child(small_btn("fmt-select-all", "Select all").on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.integration_state.formats =
                                        crate::source::AUDIO_EXTENSIONS.iter().map(|s| (*s).to_string()).collect();
                                    this.integration_status = None;
                                    cx.notify();
                                }),
                            ))
                            .child(small_btn("fmt-clear-all", "Clear all").on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.integration_state.formats.clear();
                                    this.integration_status = None;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(grid)
            .child(div().text_size(rems(0.78125)).opacity(0.7).mt(rems(0.25)).child("Windows Context Menu"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(rems(0.3125))
                    .child(ctx_row(
                        "ctx-open-file",
                        "Open in 1by1",
                        "Right-click any file to play it in 1by1",
                        st.ctx_open_file,
                        |s| s.ctx_open_file = !s.ctx_open_file,
                    ))
                    .child(ctx_row(
                        "ctx-open-containing",
                        "Open containing folder in 1by1",
                        "Right-click a file to open its folder and select it",
                        st.ctx_open_containing_folder,
                        |s| s.ctx_open_containing_folder = !s.ctx_open_containing_folder,
                    ))
                    .child(ctx_row(
                        "ctx-open-folder",
                        "Open this folder in 1by1",
                        "Right-click a folder or folder background to open it",
                        st.ctx_open_folder,
                        |s| s.ctx_open_folder = !s.ctx_open_folder,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rems(0.625))
                    .mt(rems(0.25))
                    .child(
                        div()
                            .id("integration-apply")
                            .px(rems(0.875))
                            .py(rems(0.3125))
                            .rounded(rems(0.25))
                            .bg(t.accent)
                            .text_color(rgb(0xFFFFFF))
                            .hover(|h| h.bg(t.accent.opacity(0.85)))
                            .text_size(rems(0.78125))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .child("Apply")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    match platform::apply_integration_state(&this.integration_state) {
                                        Ok(()) => {
                                            this.integration_state = platform::read_integration_state();
                                            this.integration_status = Some("Integration updated".into());
                                        }
                                        Err(e) => {
                                            this.integration_status = Some(format!("Error: {e}"));
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    .when_some(status_msg, |d, msg| {
                        let is_err = msg.starts_with("Error:");
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(rems(0.75))
                                .when(!is_err, |s| s.text_color(t.accent))
                                .when(is_err, |s| s.text_color(rgb(0xE81123)))
                                .truncate()
                                .child(msg),
                        )
                    }),
            )
    }

    fn render_animation_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use crate::ui::dancer;
        let t = self.theme;
        let open = self.animation_dropdown_open;
        let current_id = dancer::sanitize_animation(&self.state.animation);
        let current_name = dancer::display_name(current_id);

        let trigger = div()
            .id("animation-dropdown-trigger")
            .h(rems(1.875))
            .w_full()
            .px(rems(0.625))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(rems(0.5))
            .rounded(rems(0.25))
            .border_1()
            .border_color(if open { t.accent } else { t.subtle })
            .text_size(rems(0.8125))
            .cursor_pointer()
            .hover(|h| h.bg(t.hover))
            .child(div().flex_1().min_w_0().truncate().child(current_name))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(rems(0.6875))
                    .opacity(0.65)
                    .child(if open { "▲" } else { "▼" }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.animation_dropdown_open = !this.animation_dropdown_open;
                    this.open_font_dropdown = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            );

        let mut dropdown_wrap = div()
            .relative()
            .w_full()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.animation_dropdown_open {
                    this.animation_dropdown_open = false;
                    cx.notify();
                }
            }))
            .child(trigger);

        if open {
            let mut items = div()
                .id("animation-dropdown-list")
                .max_h(rems(13.5))
                .overflow_y_scroll()
                .p(rems(0.25))
                .flex()
                .flex_col()
                .gap(rems(0.0625));

            for (idx, opt) in dancer::ANIMATION_OPTIONS.iter().enumerate() {
                let is_sel = current_id == opt.id;
                let pick_id = opt.id;
                items = items.child(
                    div()
                        .id(("animation-opt", idx))
                        .h(rems(1.625))
                        .px(rems(0.5))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .rounded(rems(0.1875))
                        .text_size(rems(0.78125))
                        .cursor_pointer()
                        .when(is_sel, |d| d.bg(t.accent.opacity(0.22)).text_color(t.accent))
                        .when(!is_sel, |d| d.hover(|h| h.bg(t.hover)))
                        .child(div().flex_1().min_w_0().truncate().child(opt.name))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.state.set_animation(pick_id);
                                if this.floating_cassette {
                                    platform::set_floating_aspect_ratio(floating_aspect_for(&this.state.animation));
                                    this.persist_window_session();
                                }
                                this.animation_dropdown_open = false;
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                );
            }

            let menu = div()
                .id("animation-dropdown-menu")
                .absolute()
                .top(rems(2.125))
                .left_0()
                .right_0()
                .rounded(rems(0.375))
                .border_1()
                .border_color(t.subtle)
                .bg(t.bg)
                .shadow(floating_shadow())
                .occlude()
                .child(items);
            dropdown_wrap = dropdown_wrap.child(deferred(menu).with_priority(10));
        }

        let mut section = div().flex().flex_col().gap(rems(0.375)).w_full().child(dropdown_wrap);

        const PREVIEW_DESC: &str = "Changes with each track · mini list & taskbar keep cassette";
        let preview_name = dancer::character_name(dancer::dancer_for_track(self.cassette.current_content_hash()));
        // Small preview directly underneath the dropdown when a dancer is selected.
        if dancer::is_dancer(current_id) {
            if let Some(preview_img) = self.dancer.preview_image() {
                section = section.child(
                    div()
                        .w_full()
                        .h(px(88.0))
                        .px(rems(0.625))
                        .py(rems(0.25))
                        .rounded(rems(0.375))
                        .border_1()
                        .border_color(t.subtle)
                        .bg(t.hover.opacity(0.45))
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rems(0.75))
                        .child(
                            img(preview_img)
                                .id("animation-preview-img")
                                .w(px(86.0))
                                .h(px(80.0))
                                .object_fit(gpui::ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .id("animation-preview-text")
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .gap(rems(0.125))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(rems(0.8125))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(preview_name),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(rems(0.6875))
                                        .opacity(0.65)
                                        .child(PREVIEW_DESC),
                                )
                                .tooltip({
                                    let tip_theme = t;
                                    let tip: SharedString = format!("{preview_name} — {PREVIEW_DESC}").into();
                                    move |_, cx| {
                                        let text = tip.clone();
                                        cx.new(|_| TitlebarTooltip { text, theme: tip_theme }).into()
                                    }
                                }),
                        ),
                );
            }
        }

        section
    }

    fn render_font_dropdown(
        &self,
        kind: FontDropdownKind,
        label: &'static str,
        current: &str,
        embedded: &'static [&'static str],
        sample: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let open = self.open_font_dropdown == Some(kind);
        let id_prefix = match kind {
            FontDropdownKind::English => "font-en",
            FontDropdownKind::Persian => "font-fa",
        };
        let current_owned = current.to_string();

        let trigger = div()
            .id((id_prefix, 1usize))
            .h(rems(1.875))
            .w_full()
            .px(rems(0.625))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(rems(0.5))
            .rounded(rems(0.25))
            .border_1()
            .border_color(if open { t.accent } else { t.subtle })
            .text_size(rems(0.8125))
            .cursor_pointer()
            .hover(|h| h.bg(t.hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(current_owned.clone())
                    .child(current_owned.clone()),
            )
            .child(icon_element(icon_path::CHEVRON_DOWN, 12., t.fg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.open_font_dropdown == Some(kind) {
                        this.open_font_dropdown = None;
                    } else {
                        this.open_font_dropdown = Some(kind);
                        scrollbar::set_handle_offset(&this.font_dropdown_scroll, 0.0);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );

        let mut wrapper = div()
            .id((id_prefix, 0usize))
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(rems(0.25))
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if this.open_font_dropdown == Some(kind) {
                    this.open_font_dropdown = None;
                    cx.notify();
                }
            }))
            .child(div().text_size(rems(0.75)).opacity(0.72).child(label))
            .child(trigger);

        if open {
            let sys_fonts = fonts::system_font_list(&self.system_fonts_cache, embedded);
            let mut items = div()
                .id((id_prefix, 2usize))
                .max_h(rems(13.5))
                .overflow_y_scroll()
                .track_scroll(&self.font_dropdown_scroll)
                .p(rems(0.25))
                .pr(rems(0.625))
                .flex()
                .flex_col()
                .gap(rems(0.0625));

            let make_row = |idx: usize, name: String, is_sel: bool| {
                let pick = name.clone();
                let preview_family = name.clone();
                div()
                    .id((id_prefix, 100usize + idx))
                    .h(rems(1.625))
                    .px(rems(0.5))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(rems(0.5))
                    .rounded(rems(0.1875))
                    .text_size(rems(0.78125))
                    .cursor_pointer()
                    .when(is_sel, |d| d.bg(t.accent.opacity(0.22)).text_color(t.accent))
                    .when(!is_sel, |d| d.hover(|h| h.bg(t.hover)))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_shrink_0()
                            .opacity(0.65)
                            .font_family(preview_family)
                            .child(sample),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            match kind {
                                FontDropdownKind::English => this.state.font_family = pick.clone(),
                                FontDropdownKind::Persian => this.state.persian_font_family = pick.clone(),
                            }
                            this.open_font_dropdown = None;
                            this.state.persist();
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
            };

            for (i, &name) in embedded.iter().enumerate() {
                let is_sel = current_owned.eq_ignore_ascii_case(name);
                items = items.child(make_row(i, name.to_string(), is_sel));
            }

            if !sys_fonts.is_empty() {
                items = items.child(
                    div()
                        .my(rems(0.25))
                        .px(rems(0.375))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rems(0.375))
                        .child(div().flex_1().h(px(1.)).bg(t.subtle))
                        .child(div().text_size(rems(0.65)).opacity(0.55).child("System fonts"))
                        .child(div().flex_1().h(px(1.)).bg(t.subtle)),
                );
                let base = embedded.len();
                for (j, name) in sys_fonts.into_iter().enumerate() {
                    let is_sel = current_owned.eq_ignore_ascii_case(&name);
                    items = items.child(make_row(base + j, name, is_sel));
                }
            }

            let menu = div()
                .id((id_prefix, 3usize))
                .absolute()
                .top(rems(3.15))
                .left_0()
                .right_0()
                .rounded(rems(0.375))
                .border_1()
                .border_color(t.subtle)
                .bg(t.bg)
                .shadow(floating_shadow())
                .occlude()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .child(items)
                        .children(self.scrollbar_for("font-dropdown-bar", ScrollTarget::FontDropdown, cx)),
                );
            wrapper = wrapper.child(deferred(menu).with_priority(10));
        }
        wrapper
    }

    fn render_font_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let eng = self.effective_english_font();
        let fa = fonts::resolve_persian_family(&self.state.persian_font_family);

        let toggle = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .h(rems(1.625))
                .px(rems(0.625))
                .flex()
                .items_center()
                .rounded(rems(0.25))
                .border_1()
                .border_color(if on { t.accent } else { t.subtle })
                .text_size(rems(0.8125))
                .cursor_pointer()
                .when(on, |s| s.bg(t.accent.opacity(0.25)).text_color(t.accent))
                .when(!on, |s| s.hover(|h| h.bg(t.hover)))
                .child(label)
        };

        let mut preview_font = gpui::font(eng.clone());
        preview_font.fallbacks = Some(gpui::FontFallbacks::from_fonts(fonts::fallbacks_for(&eng, &fa)));
        if self.state.font_bold {
            preview_font.weight = FontWeight::BOLD;
        }
        if self.state.font_italic {
            preview_font.style = gpui::FontStyle::Italic;
        }

        let mut fa_only_font = gpui::font(fa.clone());
        if self.state.font_bold {
            fa_only_font.weight = FontWeight::BOLD;
        }
        if self.state.font_italic {
            fa_only_font.style = gpui::FontStyle::Italic;
        }

        div()
            .flex()
            .flex_col()
            .gap(rems(0.625))
            .when(!self.is_embedded(), |s| {
                s.child(self.render_font_dropdown(
                    FontDropdownKind::English,
                    "English font",
                    &eng,
                    fonts::EMBEDDED_ENGLISH_FONTS,
                    "Aa 123",
                    cx,
                ))
            })
            .child(self.render_font_dropdown(
                FontDropdownKind::Persian,
                "Persian / Arabic font",
                &fa,
                fonts::EMBEDDED_PERSIAN_FONTS,
                "آهنگ",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(rems(0.5))
                    .child(toggle("font-bold", "Bold", self.state.font_bold).when(self.state.font_bold, |s| s.font_weight(FontWeight::BOLD)).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.state.font_bold = !this.state.font_bold;
                            this.state.persist();
                            cx.notify();
                        }),
                    ))
                    .child(toggle("font-italic", "Italic", self.state.font_italic).when(self.state.font_italic, |s| s.italic()).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.state.font_italic = !this.state.font_italic;
                            this.state.persist();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .p(rems(0.625))
                    .rounded(rems(0.25))
                    .border_1()
                    .border_color(t.subtle)
                    .bg(t.subtle.opacity(0.16))
                    .flex()
                    .flex_col()
                    .gap(rems(0.3))
                    .child(div().text_size(rems(0.6875)).opacity(0.6).child("Preview"))
                    .child(
                        div()
                            .font(preview_font)
                            .text_size(rems(0.875))
                            .child("1by1 Player — صدای موسیقی فارسی 123"),
                    )
                    .child(
                        div()
                            .font(fa_only_font)
                            .text_size(rems(0.8125))
                            .opacity(0.82)
                            .child("نمونه متن فارسی با فونت انتخابی: شب‌های تهران"),
                    ),
            )
    }

    /// SoundFont picker for MIDI playback: the discovered .sf2 files, with the one that is
    /// actually used marked. Choosing a font is saved to settings and applied live.
    fn render_soundfont_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let selection = self.state.sound_font.clone();
        let fonts = crate::audio::midi::discover(&selection);
        let active = crate::audio::midi::resolve_selection(&selection, &fonts);
        let mut list = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(rems(0.25))
            .border_1()
            .border_color(t.subtle)
            .p(rems(0.125))
            .gap(rems(0.125));
        if fonts.is_empty() {
            list = list.child(
                div()
                    .px(rems(0.625))
                    .py(rems(0.375))
                    .text_size(rems(0.78125))
                    .opacity(0.8)
                    .child(crate::audio::midi::missing_soundfont_message()),
            );
        }
        for (i, f) in fonts.iter().enumerate() {
            let selected = active.as_deref() == Some(f.path.as_path());
            let value = f.path.to_string_lossy().into_owned();
            let folder = f.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
            list = list.child(
                div()
                    .id(("soundfont-option", i))
                    .min_h(rems(1.75))
                    .px(rems(0.625))
                    .py(rems(0.125))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(rems(0.5))
                    .rounded(rems(0.1875))
                    .text_size(rems(0.8125))
                    .when(selected, |s| s.bg(t.accent.opacity(0.25)).text_color(t.accent))
                    .when(!selected, |s| s.hover(|h| h.bg(t.hover)))
                    .child(div().flex_shrink_0().child(crate::audio::midi::display_name(f)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(rems(0.6875))
                            .opacity(0.55)
                            .child(folder),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.state.set_sound_font(&value);
                            cx.notify();
                        }),
                    ),
            );
        }
        list
    }

    /// Preset selector: a button showing the current preset (or "Custom") with a chevron, and a
    /// shadowed menu of all presets. Closes on pick, outside click, or Esc.
    fn render_eq_preset_dropdown(&self, preset: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let open = self.eq_preset_menu_open;
        let label = if preset.is_empty() { eq::CUSTOM_PRESET.to_string() } else { preset.to_string() };

        let trigger = div()
            .id("eq-preset-trigger")
            .h(rems(1.625))
            .pl(rems(0.5))
            .pr(rems(0.375))
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.5))
            .rounded(rems(0.25))
            .border_1()
            .border_color(if open { t.accent } else { t.subtle })
            .text_size(rems(0.75))
            .w_full()
            .min_w_0()
            .cursor_pointer()
            .hover(|h| h.bg(t.hover))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon_element(icon_path::CHEVRON_DOWN, 12., t.fg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.eq_preset_menu_open = !this.eq_preset_menu_open;
                    cx.stop_propagation();
                    cx.notify();
                }),
            );

        let mut wrapper = div()
            .id("eq-preset-select")
            .relative()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.eq_preset_menu_open {
                    this.eq_preset_menu_open = false;
                    cx.notify();
                }
            }))
            // sits in the header row: preferred width, shrinks on narrow windows / large UI scales
            .w(rems(9.0))
            .min_w(rems(2.5))
            .flex_shrink_1()
            .child(trigger);

        if open {
            let mut menu = div()
                .id("eq-preset-menu")
                .absolute()
                // directly under the trigger, same width, right edges aligned so it stays inside the panel
                .top(rems(1.875))
                .right_0()
                .w_full()
                .min_w(rems(8.0))
                .p(rems(0.25))
                .flex()
                .flex_col()
                .rounded(rems(0.375))
                .border_1()
                .border_color(t.subtle)
                .bg(t.bg)
                .shadow(floating_shadow())
                .occlude();
            for (i, (name, _)) in eq::PRESETS.iter().enumerate() {
                let selected = preset == *name;
                menu = menu.child(
                    div()
                        .id(("eq-preset-item", i))
                        .h(rems(1.5))
                        .px(rems(0.5))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rems(0.375))
                        .rounded(rems(0.25))
                        .text_size(rems(0.75))
                        .when(selected, |d| d.text_color(t.accent).bg(t.accent.opacity(0.18)))
                        .when(!selected, |d| d.hover(|h| h.bg(t.hover)))
                        .child(
                            div()
                                .w(rems(0.5))
                                .h(rems(0.5))
                                .rounded_full()
                                .when(selected, |d| d.bg(t.accent)),
                        )
                        .child(*name)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.state.apply_eq_preset(name);
                                this.eq_preset_menu_open = false;
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                );
            }
            // deferred: paint the menu after the sliders that follow it in the panel,
            // so it is never hidden behind them
            wrapper = wrapper.child(deferred(menu).with_priority(10));
        }
        wrapper
    }

    // ---------------- equalizer panel ----------------

    /// Window-level mouse tracking for slider drags started inside the equalizer panel.
    ///
    /// GPUI only delivers `on_mouse_move` / `on_mouse_up` to elements whose hitbox is hovered, and an
    /// occluding element (the panel, or the scrim behind it) hides every hitbox behind it, including
    /// the root's. Listeners registered straight on the window are not hover-gated, so a drag keeps
    /// following the pointer even when it leaves the panel, and the release always ends the drag.
    /// While the pointer is over the panel the panel's own handlers run first and this is a no-op.
    fn eq_drag_tracker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let v = view.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _window, cx| {
                    if phase != gpui::DispatchPhase::Capture || ev.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    v.update(cx, |this, cx| {
                        if let Some(s) = this.dragging {
                            this.apply_drag(s, ev.position, false);
                            cx.notify();
                        }
                    });
                });
                let v = view.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                    if phase != gpui::DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    v.update(cx, |this, cx| {
                        if let Some(s) = this.dragging.take() {
                            this.apply_drag(s, ev.position, true);
                            this.slider_release_pending = true;
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// Horizontal slider for Speed / Pitch: label, track, readout.
    fn render_eq_hslider(
        &self,
        id: &'static str,
        label: &'static str,
        slider: Slider,
        fraction: f32,
        readout: String,
        bounds: Rc<Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.5))
            .child(div().w(rems(2.625)).text_size(rems(0.71875)).opacity(0.75).child(label))
            .child(div().flex_1().min_w_0().child(self.slider(id, slider, fraction, bounds, cx)))
            .child(div().w(rems(3.25)).text_size(rems(0.71875)).opacity(0.85).child(readout))
    }

    /// Equalizer panel, laid out like the original: title + Reset, vertical band sliders with
    /// dB readouts and +12/0/-12 scale, then Speed and Pitch. Adds an Enable switch, presets and a close icon.
    fn render_eq_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let st = &self.state;
        let enabled = st.eq_enabled;
        let gains = st.eq_gains;
        let preset = st.eq_preset.clone();
        let dim = if enabled { 1.0 } else { 0.45 };

        // preset dropdown lives in the header row (its menu is not clipped by the scrolling body)
        let presets = self.render_eq_preset_dropdown(&preset, cx);

        // header: Equalizer title, enable switch snug beside it, spacer, preset dropdown, Reset, close
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.375))
            .mb(rems(0.5))
            .child(
                div()
                    .flex_shrink_0()
                    .mr(rems(0.125))
                    .text_size(rems(0.8125))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Equalizer"),
            )
            .child(
                // pill switch: accent track when on, subtle when off; thumb right = on, left = off
                render_toggle_switch("eq-enable", enabled, t)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            let on = !this.state.eq_enabled;
                            this.state.set_eq_enabled(on);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
            .child(div().flex_1().min_w_0())
            .child(presets)
            .child(
                div()
                    .id("eq-reset")
                    .size(rems(1.5))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(rems(0.25))
                    .cursor_pointer()
                    .opacity(0.8)
                    .hover(|s| s.bg(t.hover).opacity(1.0))
                    .occlude()
                    // monochrome circular undo arrow, tinted like the close icon
                    .child(icon_element(icon_path::RESET, 13., t.fg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.state.reset_eq();
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("eq-close")
                    .size(rems(1.5))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(rems(0.25))
                    .cursor_pointer()
                    .opacity(0.8)
                    .hover(|s| s.bg(t.hover).opacity(1.0))
                    .occlude()
                    // same crisp x glyph as the window close button, tinted like the other icons
                    .child(icon_element(icon_path::WIN_CLOSE, 11., t.fg))
                    // Only closes the panel (and its preset dropdown); never touches EQ, speed or pitch.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.eq_open = false;
                            this.eq_preset_menu_open = false;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );


        // dB scale + band sliders
        let track_h = 7.0f32; // rem
        let scale = div()
            .w(rems(1.5))
            .mr(rems(0.25))
            .flex()
            .flex_col()
            .child(div().h(rems(0.9375)))
            .child(
                div()
                    .h(rems(track_h))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .items_end()
                    .pr(rems(0.25))
                    .text_size(rems(0.5625))
                    .opacity(0.4)
                    .child("+12")
                    .child("0")
                    .child("-12"),
            );
        let mut bands = div().flex_1().min_w_0().flex().flex_row().justify_between();
        for b in 0..eq::BAND_COUNT {
            let g = gains[b];
            let frac = ((g - eq::GAIN_MIN_DB) / (eq::GAIN_MAX_DB - eq::GAIN_MIN_DB)).clamp(0.0, 1.0);
            let bounds = self.eq_band_bounds[b].clone();
            let readout = if g.abs() < 0.05 { "0".to_string() } else { format!("{g:+.0}") };
            bands = bands.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .opacity(dim)
                    .child(
                        div()
                            .h(rems(0.9375))
                            .text_size(rems(0.59375))
                            .text_color(t.accent)
                            .child(readout),
                    )
                    .child(
                        div()
                            .id(("eq-band", b))
                            .relative()
                            .w_full()
                            .h(rems(track_h))
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            // 0 dB centre line
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(relative(0.5))
                                    .h(rems(0.0625))
                                    .bg(t.subtle),
                            )
                            .child(canvas(move |bb, _, _| bounds.set(bb), |_, _, _, _| {}).absolute().size_full())
                            // track
                            .child(div().w(rems(0.25)).h_full().rounded_full().bg(t.subtle))
                            // fill from the centre to the handle
                            .child(
                                div()
                                    .absolute()
                                    .w(rems(0.25))
                                    .top(relative((1.0 - frac).min(0.5)))
                                    .h(relative((frac - 0.5).abs()))
                                    .bg(t.accent),
                            )
                            // handle
                            .child(
                                div()
                                    .absolute()
                                    .top(relative(1.0 - frac))
                                    .mt(rems(-0.375))
                                    .size(rems(0.75))
                                    .rounded_full()
                                    .bg(t.accent)
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    this.dragging = Some(Slider::EqBand(b));
                                    this.apply_drag(Slider::EqBand(b), ev.position, false);
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .h(rems(1.0))
                            .flex()
                            .items_center()
                            .text_size(rems(0.625))
                            .opacity(0.8)
                            .child(eq::BAND_LABELS[b]),
                    ),
            );
        }

        let speed = st.speed;
        let pitch = st.pitch;
        let speed_fraction = (speed - speed::SPEED_MIN) / (speed::SPEED_MAX - speed::SPEED_MIN);
        let pitch_fraction = (pitch - speed::PITCH_MIN) / (speed::PITCH_MAX - speed::PITCH_MIN);

        let panel = div()
            .id("eq-panel")
            .absolute()
            .left(rems(0.375))
            .right(rems(0.375))
            .bottom(rems(6.25))
            // never taller than the space above the transport area; the body scrolls then
            .max_h(relative(0.8))
            .p(rems(0.75))
            .flex()
            .flex_col()
            .rounded(rems(0.625))
            .border_1()
            .border_color(t.subtle)
            .bg(t.bg)
            .text_color(t.fg)
            .shadow(floating_shadow())
            .occlude()
            // The panel (and the scrim behind it) occlude the pointer, so the root's mouse-move /
            // mouse-up handlers never see the pointer while it is over the panel. Track slider
            // drags (EQ bands, Speed, Pitch) here as well, otherwise they only react to the click.
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(s) = this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.apply_drag(s, ev.position, false);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    if let Some(s) = this.dragging.take() {
                        this.apply_drag(s, ev.position, true);
                        cx.notify();
                    }
                }),
            )
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("eq-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.eq_scroll)
                            .flex()
                            .flex_col()
                            .pr(rems(scrollbar::BAR_WIDTH_REM))
                            .child(div().flex().flex_row().child(scale).child(bands))
                            .child(
                div()
                    .mt(rems(0.5))
                    .flex()
                    .flex_col()
                    .gap(rems(0.375))
                    .child(self.render_eq_hslider(
                        "eq-speed",
                        "Speed",
                        Slider::Speed,
                        speed_fraction,
                        format!("{speed:.2}x"),
                        self.speed_bounds.clone(),
                        cx,
                    ))
                    .child(self.render_eq_hslider(
                        "eq-pitch",
                        "Pitch",
                        Slider::Pitch,
                        pitch_fraction,
                        format!("{pitch:+.0} st").replace("+0 st", "0 st"),
                        self.pitch_bounds.clone(),
                        cx,
                    )),
                            ),
                    )
                    .children(self.scrollbar_for("eq-scrollbar", ScrollTarget::EqPanel, cx)),
            );

        // click-outside scrim dismisses the panel (as in the original)
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(self.eq_drag_tracker(cx))
            .child(
                div()
                    .id("eq-scrim")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    // block clicks from reaching the UI underneath (including the EQ transport
                    // button, which would otherwise toggle the panel straight back open)
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.eq_open = false;
                            this.eq_preset_menu_open = false;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
            .child(panel)
    }


    // ---------------- scrollbars ----------------

    fn scroll_metrics(&self, target: ScrollTarget) -> ScrollMetrics {
        match target {
            ScrollTarget::List => ScrollMetrics::from_uniform(&self.list_scroll),
            ScrollTarget::SettingsContent => ScrollMetrics::from_handle(&self.settings_scroll),
            ScrollTarget::SettingsSidebar => ScrollMetrics::from_handle(&self.sidebar_scroll),
            ScrollTarget::EqPanel => ScrollMetrics::from_handle(&self.eq_scroll),
            ScrollTarget::FontDropdown => ScrollMetrics::from_handle(&self.font_dropdown_scroll),
            ScrollTarget::Details => ScrollMetrics::from_handle(&self.details_scroll),
        }
    }

    fn set_scroll_offset(&self, target: ScrollTarget, offset: f32) {
        match target {
            ScrollTarget::List => scrollbar::set_uniform_offset(&self.list_scroll, offset),
            ScrollTarget::SettingsContent => scrollbar::set_handle_offset(&self.settings_scroll, offset),
            ScrollTarget::SettingsSidebar => scrollbar::set_handle_offset(&self.sidebar_scroll, offset),
            ScrollTarget::EqPanel => scrollbar::set_handle_offset(&self.eq_scroll, offset),
            ScrollTarget::FontDropdown => scrollbar::set_handle_offset(&self.font_dropdown_scroll, offset),
            ScrollTarget::Details => scrollbar::set_handle_offset(&self.details_scroll, offset),
        }
    }

    fn scroll_bar_bounds(&self, target: ScrollTarget) -> Rc<Cell<Bounds<Pixels>>> {
        match target {
            ScrollTarget::List => self.list_bar_bounds.clone(),
            ScrollTarget::SettingsContent => self.settings_bar_bounds.clone(),
            ScrollTarget::SettingsSidebar => self.sidebar_bar_bounds.clone(),
            ScrollTarget::EqPanel => self.eq_bar_bounds.clone(),
            ScrollTarget::FontDropdown => self.font_dropdown_bar_bounds.clone(),
            ScrollTarget::Details => self.details_bar_bounds.clone(),
        }
    }

    /// Scrollbar overlay for a container (None when its content fits).
    fn scrollbar_for(&self, id: &'static str, target: ScrollTarget, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let metrics = self.scroll_metrics(target);
        let dragging = self.scroll_drag.map(|d| d.target == target).unwrap_or(false);
        scrollbar::vertical_scrollbar(id, metrics, self.scroll_bar_bounds(target), self.theme, dragging, cx, move |this, y, min_thumb, _cx| {
            let m = this.scroll_metrics(target);
            let grab = m.grab_offset(y, min_thumb);
            this.scroll_drag = Some(ScrollDrag { target, grab });
            this.dragging = None;
            // Track click outside the thumb: centre the thumb on the click right away.
            let top = m.thumb_top(min_thumb);
            let h = m.thumb_height(min_thumb);
            if y < top || y > top + h {
                this.set_scroll_offset(target, m.offset_for_thumb_top(y - grab, min_thumb));
            }
        })
    }

    fn drag_scrollbar(&mut self, pointer_y: Pixels, rem: f32) {
        let Some(drag) = self.scroll_drag else { return };
        let b = self.scroll_bar_bounds(drag.target).get();
        let y: f32 = (pointer_y - b.origin.y).into();
        let m = self.scroll_metrics(drag.target);
        self.set_scroll_offset(drag.target, m.offset_for_thumb_top(y - drag.grab, scrollbar::min_thumb_px(rem)));
    }

    /// Window-level mouse tracking for scrollbar thumb drags.
    ///
    /// The scrollbar strips call .occlude(), and GPUI's hit test stops at an occluding hitbox,
    /// so the root (and the Settings overlay) are not "hovered" while the pointer is over a
    /// scrollbar. Their \`on_mouse_move\` / \`on_mouse_up\` handlers therefore never ran during a
    /// thumb drag. Window mouse listeners are not subject to hit testing, so this invisible
    /// canvas registers them and keeps the drag following the pointer anywhere in the window,
    /// ending it on mouse-up anywhere (or when the button is no longer held).
    fn scroll_drag_tracker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on_move = cx.listener(|this, ev: &MouseMoveEvent, window: &mut Window, cx| {
            if this.scroll_drag.is_none() {
                return;
            }
            if ev.pressed_button == Some(MouseButton::Left) {
                let rem: f32 = window.rem_size().into();
                this.drag_scrollbar(ev.position.y, rem);
            } else {
                this.scroll_drag = None;
            }
            cx.notify();
        });
        let on_up = cx.listener(|this, _ev: &MouseUpEvent, _window: &mut Window, cx| {
            if this.scroll_drag.take().is_some() {
                cx.notify();
            }
        });
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        on_move(ev, window, cx);
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble && ev.button == MouseButton::Left {
                        on_up(ev, window, cx);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    // ---------------- settings page ----------------


    fn set_theme_preference(&mut self, pref: &str) {
        self.state.theme = pref.to_string();
        self.theme = Theme::resolve(pref);
        self.state.persist();
    }

    /// Width (rem) of the Settings body row as measured on the previous frame (0 before the first).
    fn settings_body_width_rem(&self, rem: f32) -> f32 {
        if rem <= 0.0 {
            return 0.0;
        }
        let w: f32 = self.settings_split_bounds.get().size.width.into();
        w / rem
    }

    /// Sidebar width (rem) currently shown, clamped to the measured Settings body.
    fn shown_settings_sidebar_width(&self, rem: f32) -> f32 {
        crate::state::settings::effective_settings_sidebar_width(
            self.state.settings_sidebar_width,
            self.settings_body_width_rem(rem),
        )
    }

    /// Moves the Settings sidebar divider with the pointer. Updates the live width only; the
    /// result is written to settings.json once, when the drag is released.
    fn drag_settings_sidebar(&mut self, x: Pixels, rem: f32) {
        let Some(drag) = self.settings_sidebar_drag else { return };
        let rem = rem.max(1.0);
        let dx: f32 = (x - drag.start_x).into();
        let wanted = drag.start_width_rem + dx / rem;
        let next = crate::state::settings::effective_settings_sidebar_width(wanted, self.settings_body_width_rem(rem));
        self.state.set_settings_sidebar_width_live(next);
    }

    /// Ends a Settings sidebar divider drag and saves the chosen width. Returns true if a drag was active.
    fn finish_settings_sidebar_drag(&mut self) -> bool {
        if self.settings_sidebar_drag.take().is_some() {
            self.state.persist();
            true
        } else {
            false
        }
    }

    /// Window-level mouse tracking for the Settings sidebar divider drag.
    ///
    /// The Settings page is an occluding overlay, so element handlers only see the pointer while it
    /// is over them; listeners registered straight on the window are not hover-gated, so the drag
    /// keeps following a fast pointer anywhere in the window and the release always ends it.
    fn settings_sidebar_drag_tracker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let v = view.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let rem: f32 = window.rem_size().into();
                    v.update(cx, |this, cx| {
                        if this.settings_sidebar_drag.is_none() {
                            return;
                        }
                        if ev.pressed_button == Some(MouseButton::Left) {
                            this.drag_settings_sidebar(ev.position.x, rem);
                            cx.notify();
                        }
                        cx.notify();
                    });
                });
                let v = view.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                    if phase != gpui::DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    v.update(cx, |this, cx| {
                        if this.finish_settings_sidebar_drag() {
                            this.settings_sidebar_release_pending = true;
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// Draggable divider between the Settings sidebar and the content pane: an invisible ~8 px
    /// hit strip with the crisp 1 px divider line centred in it.
    fn render_settings_sidebar_divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let active = self.settings_sidebar_drag.is_some();
        let group = "settings-sidebar-divider";
        div()
            .id("settings-sidebar-divider")
            .group(group)
            .relative()
            .w(rems(crate::state::settings::SETTINGS_SIDEBAR_DIVIDER_REM))
            .flex_shrink_0()
            .h_full()
            .cursor_col_resize()
            .when(!active, |s| s.hover(|h| h.bg(t.hover.opacity(0.6))))
            .when(active, |s| s.bg(t.accent.opacity(0.12)))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(0.5))
                    .when(!active, |s| {
                        s.w(px(1.)).ml(px(-0.5)).bg(t.subtle).group_hover(group, |g| g.bg(t.accent.opacity(0.7)))
                    })
                    .when(active, |s| s.w(px(2.)).ml(px(-1.)).bg(t.accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    let rem: f32 = window.rem_size().into();
                    let start_width_rem = this.shown_settings_sidebar_width(rem);
                    this.settings_sidebar_drag = Some(SettingsSidebarDrag { start_x: ev.position.x, start_width_rem });
                    this.settings_sidebar_release_pending = false;
                    this.scroll_drag = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    /// Full-content settings page: back button + title, a category sidebar on the left and the
    /// selected category's controls on the right (scrollable, with a scrollbar when needed).
    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let current = self.state.theme.clone();
        let mut theme_row = div()
            .flex()
            .flex_row()
            .w_full()
            .rounded(rems(0.25))
            .border_1()
            .border_color(t.subtle)
            .p(rems(0.125))
            .gap(rems(0.125));
        for (i, (value, label, icon)) in [
            ("System", "System", None),
            ("Dark", "Dark", Some(icon_path::MOON)),
            ("Light", "Light", Some(icon_path::SUN)),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = current == value;
            let color = if selected { t.accent } else { t.fg };
            theme_row = theme_row.child(
                div()
                    .id(("theme-option", i))
                    .flex_1()
                    .min_w_0()
                    .h(rems(1.75))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(rems(0.25))
                    .rounded(rems(0.1875))
                    .text_size(rems(0.8125))
                    .text_color(color)
                    .when(selected, |s| s.bg(t.accent.opacity(0.25)))
                    .when(!selected, |s| s.hover(|h| h.bg(t.hover)))
                    .when_some(icon, |s, p| s.child(icon_element(p, 14., color)))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_theme_preference(value);
                            cx.notify();
                        }),
                    ),
            );
        }


        // named colour themes (RoslynPad catalog), two columns of swatch cards
        let mut theme_grid = div().flex().flex_col().gap(rems(0.375)).w_full();
        let named: Vec<&'static theme::ThemeEntry> = theme::THEMES.iter().skip(3).collect();
        let mut gi = 0usize;
        for pair in named.chunks(2) {
            let mut row = div().flex().flex_row().gap(rems(0.375)).w_full();
            for entry in pair {
                let name = entry.name;
                let selected = theme::sanitize_theme_name(&current) == name;
                let p = theme::preview_theme(entry);
                let swatch = div()
                    .w(rems(2.25))
                    .h(rems(1.375))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rems(0.1875))
                    .px(rems(0.25))
                    .rounded(rems(0.1875))
                    .border_1()
                    .border_color(p.subtle)
                    .bg(p.bg)
                    .child(div().w(rems(0.5)).h(rems(0.5)).rounded_full().bg(p.accent))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(rems(0.125))
                            .child(div().h(rems(0.125)).w_full().rounded(rems(0.0625)).bg(p.fg))
                            .child(div().h(rems(0.125)).w(relative(0.6)).rounded(rems(0.0625)).bg(p.fg.opacity(0.55))),
                    );
                row = row.child(
                    div()
                        .id(("theme-card", gi))
                        .flex_1()
                        .min_w_0()
                        .h(rems(2.125))
                        .px(rems(0.375))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(rems(0.375))
                        .rounded(rems(0.25))
                        .border_1()
                        .border_color(if selected { t.accent } else { t.subtle })
                        .cursor_pointer()
                        .when(selected, |d| d.bg(t.accent.opacity(0.18)))
                        .when(!selected, |d| d.hover(|h| h.bg(t.hover)))
                        .child(swatch)
                        .child(div().flex_1().min_w_0().text_size(rems(0.75)).truncate().child(name))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.set_theme_preference(name);
                                cx.notify();
                            }),
                        ),
                );
                gi += 1;
            }
            if pair.len() == 1 {
                row = row.child(div().flex_1().min_w_0());
            }
            theme_grid = theme_grid.child(row);
        }

        let category = self.settings_category.normalize(self.is_embedded());
        let label = |text: &'static str| div().text_size(rems(0.78125)).opacity(0.7).child(text);
        let mut content = div()
            .id("settings-content")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .flex()
            .flex_col()
            .gap(rems(0.5))
            .pr(rems(scrollbar::BAR_WIDTH_REM + 0.25))
            .child(div().text_size(rems(0.9375)).font_weight(FontWeight::SEMIBOLD).mb(rems(0.25)).child(category.title()));
        content = match category {
            SettingsCategory::Display => {
                let tb_on = self.state.taskbar_progress;
                let taskbar_row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(rems(0.5))
                    .rounded(rems(0.25))
                    .border_1()
                    .border_color(t.subtle)
                    .px(rems(0.5))
                    .py(rems(0.375))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(rems(0.8125)).child("Taskbar progress"))
                            .child(
                                div()
                                    .text_size(rems(0.6875))
                                    .opacity(0.65)
                                    .child("Show playback progress on the taskbar button"),
                            ),
                    )
                    .child(
                        render_toggle_switch("taskbar-progress-toggle", tb_on, t)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    let next = !this.state.taskbar_progress;
                                    this.state.set_taskbar_progress(next);
                                    this.sync_platform_media();
                                    cx.notify();
                                }),
                            ),
                    );
                let embedded = self.is_embedded();
                content
                    .when(!embedded, |s| {
                        s.child(label("Theme"))
                            .child(theme_row)
                            .child(label("Colour themes").mt(rems(0.25)))
                            .child(theme_grid)
                    })
                    .child(label("Animation").when(!embedded, |l| l.mt(rems(0.5))))
                    .child(self.render_animation_section(cx))
                    .child(label("Display zoom").mt(rems(0.5)))
                    .child(self.render_zoom_row(cx))
                    .child(label("Item height").mt(rems(0.5)))
                    .child(self.render_item_height_row(cx))
                    .when(!embedded, |s| {
                        s.child(label("Taskbar").mt(rems(0.5)))
                            .child(taskbar_row)
                    })
            }
            SettingsCategory::Font => content.child(self.render_font_section(cx)),
            SettingsCategory::Integration => content.child(self.render_integration_section(cx)),
            SettingsCategory::AudioMidi => {
                let st = &self.state;
                let eq_state = if st.eq_enabled { "On" } else { "Off" };
                let summary = format!(
                    "Equalizer: {eq_state} · {} · Speed {:.2}x · Pitch {:+.0} st",
                    st.eq_preset, st.speed, st.pitch
                )
                .replace("+0 st", "0 st");
                content
                    .child(label("SoundFont (MIDI)"))
                    .child(self.render_soundfont_section(cx))
                    .child(label("Equalizer, speed & pitch").mt(rems(0.5)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(rems(0.5))
                            .rounded(rems(0.25))
                            .border_1()
                            .border_color(t.subtle)
                            .px(rems(0.625))
                            .py(rems(0.375))
                            .child(div().flex_1().min_w_0().text_size(rems(0.78125)).child(summary))
                            .child(
                                div()
                                    .id("settings-eq-reset")
                                    .px(rems(0.5))
                                    .py(rems(0.125))
                                    .rounded(rems(0.25))
                                    .text_size(rems(0.75))
                                    .text_color(t.accent)
                                    .hover(|s| s.bg(t.hover))
                                    .child("Reset")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.state.reset_eq();
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(rems(0.75))
                            .opacity(0.5)
                            .child("Bands, presets, speed and pitch are adjusted from the EQ button in the player."),
                    )
            }
        };

        // sidebar (width is user-resizable via the divider, stored in rem so it follows UI zoom)
        let sidebar_width = self.shown_settings_sidebar_width(16. * fonts::clamp_zoom(self.state.ui_zoom));
        let mut sidebar_items = div()
            .id("settings-sidebar-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.sidebar_scroll)
            .flex()
            .flex_col()
            .gap(rems(0.125))
            .pr(rems(0.25));
        for (i, &cat) in SettingsCategory::visible(self.is_embedded()).iter().enumerate() {
            let selected = cat == category;
            let color = if selected { t.accent } else { t.fg };
            sidebar_items = sidebar_items.child(
                div()
                    .id(("settings-category", i))
                    .h(rems(1.875))
                    .px(rems(0.5))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rems(0.375))
                    .rounded(rems(0.25))
                    .text_size(rems(0.78125))
                    .text_color(color)
                    .when(selected, |s| s.bg(t.accent.opacity(0.22)).font_weight(FontWeight::SEMIBOLD))
                    .when(!selected, |s| s.hover(|h| h.bg(t.hover)))
                    .child(icon_element(cat.icon(), 15., color))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(cat.sidebar_label()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if this.settings_category != cat {
                                this.settings_category = cat;
                                this.settings_scroll.set_offset(gpui::point(px(0.), px(0.)));
                                if cat == SettingsCategory::Integration {
                                    this.integration_state = platform::read_integration_state();
                                    this.integration_status = None;
                                }
                            }
                            cx.notify();
                        }),
                    ),
            );
        }

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.fg)
            .p(rems(0.625))
            // swallow clicks so nothing underneath reacts
            .occlude()
            .child(self.settings_sidebar_drag_tracker(cx))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if this.scroll_drag.is_some() {
                    let rem: f32 = window.rem_size().into();
                    this.drag_scrollbar(ev.position.y, rem);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _, cx| {
                    if this.settings_sidebar_drag.is_some() || std::mem::take(&mut this.settings_sidebar_release_pending) {
                        // Ends the divider drag: keep the release from clicking whatever is underneath.
                        this.finish_settings_sidebar_drag();
                        cx.stop_propagation();
                        cx.notify();
                    }
                    if this.scroll_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .mb(rems(0.75))
                    .child(
                        div()
                            .id("settings-back")
                            .size(rems(1.75))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(rems(0.25))
                            .hover(|s| s.bg(t.hover))
                            .child(icon_element(icon_path::BACK, 16., t.fg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.finish_settings_sidebar_drag();
                                    this.settings_open = false;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .ml(rems(0.375))
                            .text_size(rems(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Options"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .flex()
                    .flex_row()
                    .child({
                        let bounds = self.settings_split_bounds.clone();
                        canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                    })
                    .child(
                        div()
                            .relative()
                            .w(rems(sidebar_width))
                            .flex_shrink_0()
                            .h_full()
                            .pr(rems(0.375))
                            .child(sidebar_items)
                            .children(self.scrollbar_for("settings-sidebar-bar", ScrollTarget::SettingsSidebar, cx)),
                    )
                    .child(self.render_settings_sidebar_divider(cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pl(rems(0.25))
                            .child(content)
                            .children(self.scrollbar_for("settings-content-bar", ScrollTarget::SettingsContent, cx)),
                    ),
            )
    }

    // ---------------- rendering ----------------

    fn render_breadcrumb(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut bar = div().flex().flex_row().items_center().whitespace_nowrap();
        bar = bar.child(
            div()
                .id("crumb-home")
                .px_1()
                .rounded_sm()
                .text_color(t.fg)
                .hover(|s| s.bg(t.hover))
                .child("This PC")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.navigate(None, cx))),
        );
        for (i, seg) in self.state.breadcrumb().into_iter().enumerate() {
            let path = seg.path.clone();
            bar = bar
                .child(div().px_1().text_color(t.fg.opacity(0.55)).child("›"))
                .child(
                    div()
                        .id(("crumb", i))
                        .px_1()
                        .rounded_sm()
                        .text_color(t.fg)
                        .hover(|s| s.bg(t.hover))
                        .child(seg.label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| this.navigate(path.clone(), cx)),
                        ),
                );
        }
        div()
            .flex()
            .flex_row()
            .items_stretch()
            .gap_1()
            .mb(rems(0.3125))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .id("breadcrumb")
                    .overflow_x_scroll()
                    .px(rems(0.3125))
                    .py(rems(0.125))
                    .rounded(rems(0.25))
                    .border_1()
                    .border_color(t.subtle)
                    .text_size(rems(0.78125))
                    .child(bar),
            )
            .child(
                div()
                    .id("settings-button")
                    .w(rems(1.75))
                    .flex_shrink_0()
                    .rounded(rems(0.25))
                    .hover(|s| s.bg(t.hover))
                    .flex().items_center().justify_center()
                    .child(icon_element(icon_path::SETTINGS, 17., t.fg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus, cx);
                            this.settings_open = true;
                            this.eq_open = false;
                            this.integration_state = platform::read_integration_state();
                            this.integration_status = None;
                            cx.notify();
                        }),
                    ),
            )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let count = self.state.entries.len();
        let playing_ix = self.state.now_playing_index_in_list();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(rems(0.25))
            .border_1()
            .border_color(t.subtle)
            .px(rems(0.125)).py(rems(0.125))
            .children(self.scrollbar_for("list-scrollbar", ScrollTarget::List, cx))
            .child(
                uniform_list(
                    "browser",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                        let t = this.theme;
                        range
                            .map(|ix| {
                                let entry = &this.state.entries[ix];
                                let selected = this.state.selected == Some(ix);
                                let is_playing_row = playing_ix == Some(ix);
                                let (icon, icon_color) = match entry.kind {
                                    EntryKind::ParentUp => (icon_path::UP, t.fg.opacity(0.7)),
                                    EntryKind::Drive => (icon_path::DRIVE, t.accent),
                                    EntryKind::Directory => (icon_path::FOLDER, t.accent),
                                    EntryKind::AudioFile => {
                                        if is_playing_row { (icon_path::AUDIO, t.accent) } else { (icon_path::AUDIO, t.fg.opacity(0.55)) }
                                    }
                                };
                                let duration = entry
                                    .duration
                                    .filter(|d| !d.is_zero())
                                    .map(fmt_time)
                                    .unwrap_or_default();
                                let name: SharedString = entry.display_name.clone().into();
                                div()
                                    .id(("row", ix))
                                    .w_full()
                                    .h(rems(crate::state::settings::list_row_height_rem(this.state.list_item_height_pct)))
                                    .pl(rems(0.375))
                                    .pr(rems(scrollbar::BAR_WIDTH_REM + 0.25))
                                    .rounded(rems(0.25))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .text_size(rems(0.78125))
                                    .when(selected, |s| s.bg(t.accent.opacity(0.4)))
                                    .when(!selected, |s| s.hover(|h| h.bg(t.accent.opacity(0.16))))
                                    .child(div().w(rems(1.125)).flex_shrink_0().flex().items_center().child(icon_element(icon, 15., icon_color)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .when(is_playing_row, |s| s.text_color(t.accent).font_weight(FontWeight::SEMIBOLD))
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .min_w(rems(2.75))
                                            .pl(rems(0.375))
                                            .text_right()
                                            .text_size(rems(0.75))
                                            .opacity(0.55)
                                            .child(duration),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            this.context_menu = None;
                                            this.state.select_index(ix);
                                            if ev.click_count >= 2 {
                                                this.activate_row(ix, cx);
                                            } else {
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                            this.open_context_menu(ix, ev.position, window, cx);
                                        }),
                                    )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.list_scroll)
                .w_full()
                .h_full(),
            )
    }

    fn slider(
        &self,
        id: &'static str,
        slider: Slider,
        fraction: f32,
        bounds: Rc<Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let fraction = fraction.clamp(0.0, 1.0);
        div()
            .id(id)
            .relative()
            .h(rems(1.0))
            .w_full()
            .flex()
            .items_center()
            .child(
                canvas(
                    move |b, _, _| bounds.set(b),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(Self::slider_lane(
                t,
                fraction,
                // track
                div()
                    .w_full()
                    .h(rems(0.25))
                    .rounded_full()
                    .bg(t.subtle)
                    .child(div().h_full().rounded_full().bg(t.accent).w(relative(fraction))),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.dragging = Some(slider);
                    this.apply_drag(slider, ev.position, false);
                    cx.notify();
                }),
            )
    }

    /// Track lane of a horizontal slider, inset by the thumb radius on both sides, holding the
    /// track and the thumb. Because the lane is inset, the thumb's left edge is flush with the
    /// slider's left edge at 0 % and its right edge is flush with the slider's right edge at 100 %,
    /// instead of half the thumb sticking out past the ends.
    fn slider_lane(t: Theme, fraction: f32, track: impl IntoElement) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(rems(SLIDER_THUMB_REM / 2.0))
            .right(rems(SLIDER_THUMB_REM / 2.0))
            .flex()
            .items_center()
            .child(track)
            .child(
                div()
                    .absolute()
                    .top(rems(0.125))
                    .left(relative(fraction))
                    .ml(rems(-SLIDER_THUMB_REM / 2.0))
                    .size(rems(SLIDER_THUMB_REM))
                    .rounded_full()
                    .bg(t.accent),
            )
    }

    /// Icon for a repeat/shuffle toggle: accent when on, with a subtle underline beneath it.
    fn toggle_glyph(&self, icon: &'static str, on: bool) -> impl IntoElement {
        let t = self.theme;
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(rems(1.))
            .child(icon_element(icon, 14., if on { t.accent } else { t.fg }))
            .when(on, |s| {
                s.child(
                    div()
                        .absolute()
                        .bottom(rems(-0.1875))
                        .left(rems(0.1875))
                        .w(rems(0.625))
                        .h(rems(0.09375))
                        .rounded_full()
                        .bg(t.accent.opacity(0.8)),
                )
            })
    }

    fn transport_button(
        &self,
        id: &'static str,
        glyph: impl IntoElement,
        side: f32,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut PlayerView) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(rems(side / 16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rems(0.25))
            .when(active, |s| s.text_color(t.accent))
            .hover(|s| s.bg(t.hover))
            .child(glyph)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    action(this);
                    cx.notify();
                }),
            )
    }

    // ---------------- custom titlebar ----------------

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let maximized = window.is_maximized();

        let caption_btn = |id: &'static str, icon: &'static str, area: WindowControlArea, close: bool| {
            let hover_bg: gpui::Hsla = if close { rgb(0xE81123).into() } else { t.hover.into() };
            let glyph = svg()
                .path(icon)
                .size(px(11.0))
                .flex_shrink_0()
                .text_color(t.fg)
                .when(close, |s| s.group_hover(id, |g| g.text_color(rgb(0xFFFFFF))));
            div()
                .id(id)
                .group(id)
                .w(px(34.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(hover_bg))
                .window_control_area(area)
                .occlude()
                .child(glyph)
        };


        // Independent button to enter frameless floating cassette-only mode.
        let float_theme = t;
        let float_tip: SharedString = "Floating cassette".into();
        let floating_btn = div()
            .id("titlebar-floating-cassette")
            .w(px(34.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |s| s.bg(t.hover))
            .occlude()
            .tooltip(move |_, cx| {
                let text = float_tip.clone();
                cx.new(|_| TitlebarTooltip { text, theme: float_theme }).into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.enter_floating_cassette(window, cx);
            }))
            .child(
                svg()
                    .path(icon_path::CASSETTE)
                    .size(px(13.0))
                    .flex_shrink_0()
                    .text_color(t.fg),
            );

        // Pin to top (always on top): two-state toggle. Off = outline pin in the normal
        // titlebar colour; on = filled pin in the accent colour on a subtle accent tint.
        let pinned = self.state.always_on_top;
        let pin_theme = t;
        let pin_tip: SharedString = if pinned { "Unpin from top".into() } else { "Always on top".into() };
        let pin_btn = div()
            .id("titlebar-pin")
            .w(px(34.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .when(pinned, |s| s.bg(t.accent.opacity(0.22)))
            .hover(move |s| s.bg(if pinned { t.accent.opacity(0.32) } else { t.hover }))
            .occlude()
            .tooltip(move |_, cx| {
                let text = pin_tip.clone();
                cx.new(|_| TitlebarTooltip { text, theme: pin_theme }).into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                let next = !this.state.always_on_top;
                this.state.set_always_on_top(next);
                platform::set_always_on_top(next);
                cx.notify();
            }))
            .child(
                svg()
                    .path(if pinned { icon_path::PIN_FILLED } else { icon_path::PIN })
                    .size(px(12.0))
                    .flex_shrink_0()
                    .text_color(if pinned { t.accent } else { t.fg }),
            );

        div()
            .id("custom-titlebar")
            .w_full()
            .h(px(32.0))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .bg(t.bg)
            .border_b_1()
            .border_color(t.subtle.opacity(0.45))
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .pl(px(10.0))
                    .pr(px(4.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img("app-icon.png").w(px(16.0)).h(px(16.0)).flex_shrink_0())
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.fg)
                            .truncate()
                            .child("1by1 Player"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h_full()
                    .flex_shrink_0()
                    .child(floating_btn)
                    .child(pin_btn)
                    .child(caption_btn("titlebar-min", icon_path::WIN_MIN, WindowControlArea::Min, false))
                    .child(caption_btn(
                        "titlebar-max",
                        if maximized { icon_path::WIN_RESTORE } else { icon_path::WIN_MAX },
                        WindowControlArea::Max,
                        false,
                    ))
                    .child(caption_btn("titlebar-close", icon_path::WIN_CLOSE, WindowControlArea::Close, true)),
            )
    }

    // ---------------- taskbar progress, thumbnail toolbar & SMTC ----------------

    /// Status-bar file info ("MP3 · 320 kbps · 04:12") with the file size cached per track.
    /// The previous code called std::fs::metadata on every redraw; while scrolling, every wheel
    /// step redraws, and a disk stat (often hooked by antivirus) on each frame made scrolling lag.
    fn cached_current_file_info(&self) -> String {
        let Some(path) = self.state.now_playing_file() else {
            *self.now_file_len.borrow_mut() = None;
            return String::new();
        };
        let cached = self.now_file_len.borrow().as_ref().filter(|(p, _)| p == path).map(|(_, len)| *len);
        let len = match cached {
            Some(len) => len,
            None => {
                let len = std::fs::metadata(path).ok().map(|m| m.len());
                *self.now_file_len.borrow_mut() = Some((path.to_path_buf(), len));
                len
            }
        };
        self.state.current_file_info_with_len(len)
    }

    fn sync_platform_media(&self) {
        if self.is_embedded() {
            return;
        }
        let status = self.state.status();
        let total = self.state.duration().as_secs_f32();
        let fraction = if total > 0.0 { self.state.position().as_secs_f32() / total } else { 0.0 };
        let tb_state = if !self.state.taskbar_progress {
            TaskbarState::None
        } else {
            match status {
                PlaybackStatus::Playing => TaskbarState::Normal,
                PlaybackStatus::Paused => TaskbarState::Paused,
                PlaybackStatus::Stopped => TaskbarState::None,
            }
        };
        platform::set_taskbar_progress(tb_state, fraction);
        platform::update_media_controls(&self.state.media_metadata());
        self.sync_taskbar_cassette();
    }

    fn sync_taskbar_cassette(&self) {
        debug_assert!(!crate::ui::dancer::stage_uses_dancer(
            &self.state.animation,
            crate::ui::dancer::RenderSurface::TaskbarThumbnail,
        ));
        let status = self.state.status();
        let total = self.state.duration();
        let total_secs = total.as_secs();
        let pos = self.state.position();
        let elapsed_secs = if status == PlaybackStatus::Stopped { 0 } else { pos.as_secs() };
        let progress = if let Some(p) = self.seek_preview {
            p
        } else if total.is_zero() || status == PlaybackStatus::Stopped {
            0.0
        } else {
            (pos.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
        };
        let has_track = self.state.now_playing_path().is_some() && status != PlaybackStatus::Stopped;
        let cover = self
            .state
            .now_playing_path()
            .and_then(|p| self.now_tags.as_ref().filter(|tg| tg.path == p))
            .and_then(|t| t.cover_thumb.clone());
        let (title, subtitle) = self
            .state
            .now_playing_path()
            .filter(|_| status != PlaybackStatus::Stopped)
            .and_then(|p| {
                let tags = self.now_tags.as_ref().filter(|tg| tg.path == p);
                crate::ui::cassette::label_lines(
                    Some(p),
                    tags.and_then(|t| t.info.title.as_deref()),
                    tags.and_then(|t| t.info.artist.as_deref()),
                )
            })
            .unwrap_or_default();
        platform::update_taskbar_cassette(crate::ui::cassette::TaskbarCassetteSnapshot {
            shell: self.cassette.current_shell(),
            model: self.cassette.current_model(),
            label_hue: self.cassette.current_hue(),
            tape: self.cassette.current_tape(),
            hub: self.cassette.current_hub(),
            progress,
            reel_angle_deg: self.cassette.reel_angles().left,
            reel_angle_right_deg: self.cassette.reel_angles().right,
            playing: status == PlaybackStatus::Playing,
            has_track,
            elapsed_secs,
            total_secs,
            cover,
            title,
            subtitle,
        });
    }

    fn persist_window_session(&mut self) {
        if self.is_embedded() {
            return;
        }
        if !self.icon_applied {
            // The initial window has not restored the saved session yet.
            self.state.sync_persisted_session(None, None);
        } else if self.floating_cassette {
            self.state.record_window_geometry(true, platform::current_window_rect(), false);
        } else if let Some((cur, maximized)) = platform::current_normal_window_state() {
            self.state.record_window_geometry(false, Some(cur), maximized);
        } else {
            self.state.sync_persisted_session(None, None);
        }
    }

    fn sync_window_mode(&mut self) {
        use crate::state::settings::WindowMode;
        let mode = if self.floating_cassette {
            WindowMode::FloatingCassette
        } else if self.cassette_expanded {
            WindowMode::ExpandedCassette
        } else {
            WindowMode::Normal
        };
        self.state.set_window_mode(mode);
    }

    // ---------------- row context menu ----------------

    fn open_context_menu(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.state.entries.get(ix).cloned() else { return };
        let menu = row_menu::menu_for(&entry);
        if !menu.any() {
            // "[..]", drives and folders get no menu at all.
            self.context_menu = None;
            cx.notify();
            return;
        }
        window.focus(&self.focus, cx);
        self.eq_open = false;
        self.eq_preset_menu_open = false;
        self.state.select_index(ix);
        self.context_menu = Some(ContextMenu { entry, menu, position });
        cx.notify();
    }

    fn render_context_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let cm = self.context_menu.as_ref().expect("context menu");
        let zoom = fonts::clamp_zoom(self.state.ui_zoom);
        let show_separate = cm.menu.separate_stems && !self.state.is_separating();
        let items = cm.menu.open_containing_folder as usize as f32
            + show_separate as usize as f32
            + cm.menu.rename as usize as f32
            + cm.menu.delete as usize as f32
            + cm.menu.info as usize as f32;
        let menu_w = 200. * zoom;
        let menu_h = (items * 28. + 8.) * zoom;
        let vw: f32 = window.viewport_size().width.into();
        let vh: f32 = window.viewport_size().height.into();
        let x: f32 = cm.position.x.into();
        let y: f32 = cm.position.y.into();
        let left = x.min(vw - menu_w - 4.).max(4.);
        let top = if y + menu_h > vh - 4. { (y - menu_h).max(4.) } else { y };
        let path = cm.entry.path.clone();

        let item = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .h(rems(1.75))
                .px(rems(0.625))
                .flex()
                .items_center()
                .rounded(rems(0.1875))
                .text_size(rems(0.8125))
                .hover(|s| s.bg(t.accent.opacity(0.25)))
                .child(label)
        };

        let mut panel = div()
            .id("context-menu")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(menu_w))
            .p(rems(0.25))
            .flex()
            .flex_col()
            .rounded(rems(0.25))
            .border_1()
            .border_color(t.subtle)
            .bg(t.bg)
            .shadow(floating_shadow())
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.context_menu.take().is_some() {
                    cx.notify();
                }
            }));
        if cm.menu.open_containing_folder {
            let p = path.clone();
            panel = panel.child(item("cm-reveal", "Open containing folder").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    if let Err(e) = platform::open_containing_folder(&p) {
                        this.state.set_notice_text(format!("⚠ {e}"));
                    }
                    cx.notify();
                }),
            ));
        }
        if show_separate {
            panel = panel.child(item("cm-separate", "Separate to stems…").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(cm) = this.context_menu.take() {
                        this.prompt = Some(Prompt {
                            kind: PromptKind::SeparateStems,
                            entry: cm.entry,
                            input: String::new(),
                            select_all: false,
                            error: None,
                            stem_selection: crate::audio::separation::StemSelection::Both,
                        });
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }),
            ));
        }
        if cm.menu.info {
            panel = panel.child(item("cm-info", "Track Details…").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(cm) = this.context_menu.take() {
                        this.open_details(cm.entry.path.clone(), cx);
                    }
                    cx.notify();
                }),
            ));
        }
        if cm.menu.rename {
            panel = panel.child(item("cm-rename", "Rename…").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(cm) = this.context_menu.take() {
                        let name = cm.entry.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        this.prompt = Some(Prompt {
                            kind: PromptKind::Rename,
                            entry: cm.entry,
                            input: name,
                            select_all: true,
                            error: None,
                            stem_selection: crate::audio::separation::StemSelection::Both,
                        });
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }),
            ));
        }
        if cm.menu.delete {
            panel = panel.child(item("cm-delete", "Delete…").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(cm) = this.context_menu.take() {
                        this.prompt = Some(Prompt {
                            kind: PromptKind::Delete,
                            entry: cm.entry,
                            input: String::new(),
                            select_all: false,
                            error: None,
                            stem_selection: crate::audio::separation::StemSelection::Both,
                        });
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }),
            ));
        }

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(panel)
    }

    // ---------------- rename / delete prompt ----------------

    fn on_prompt_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        match key {
            "escape" => {
                self.prompt = None;
            }
            "enter" => {
                self.confirm_prompt(cx);
                self.load_durations(cx);
            }
            _ => {
                let Some(prompt) = self.prompt.as_mut() else { return };
                if prompt.kind == PromptKind::SeparateStems {
                    use crate::audio::separation::StemSelection;
                    match key {
                        "1" => prompt.stem_selection = StemSelection::Both,
                        "2" => prompt.stem_selection = StemSelection::VocalsOnly,
                        "3" => prompt.stem_selection = StemSelection::InstrumentalOnly,
                        "up" | "left" => {
                            prompt.stem_selection = match prompt.stem_selection {
                                StemSelection::Both => StemSelection::InstrumentalOnly,
                                StemSelection::VocalsOnly => StemSelection::Both,
                                StemSelection::InstrumentalOnly => StemSelection::VocalsOnly,
                            };
                        }
                        "down" | "right" => {
                            prompt.stem_selection = match prompt.stem_selection {
                                StemSelection::Both => StemSelection::VocalsOnly,
                                StemSelection::VocalsOnly => StemSelection::InstrumentalOnly,
                                StemSelection::InstrumentalOnly => StemSelection::Both,
                            };
                        }
                        _ => {}
                    }
                    cx.notify();
                    return;
                }
                if prompt.kind != PromptKind::Rename {
                    return;
                }
                if key == "backspace" {
                    if prompt.select_all {
                        prompt.input.clear();
                    } else {
                        prompt.input.pop();
                    }
                    prompt.select_all = false;
                    prompt.error = None;
                } else if key == "delete" && prompt.select_all {
                    prompt.input.clear();
                    prompt.select_all = false;
                } else if !(mods.control || mods.platform || mods.alt) {
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        if !ch.is_empty() && !ch.chars().any(char::is_control) {
                            if prompt.select_all {
                                prompt.input.clear();
                                prompt.select_all = false;
                            }
                            prompt.input.push_str(ch);
                            prompt.error = None;
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    fn confirm_prompt(&mut self, _cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.as_ref() else { return };
        let path = prompt.entry.path.clone();
        match prompt.kind {
            PromptKind::Rename => {
                let typed = prompt.input.clone();
                if let Err(e) = row_menu::rename_target_path(&path, &typed) {
                    if let Some(p) = self.prompt.as_mut() {
                        p.error = Some(e);
                    }
                    return;
                }
                if self.state.rename_entry(&path, &typed) {
                    self.prompt = None;
                    self.now_tags = None;
                } else if let Some(p) = self.prompt.as_mut() {
                    p.error = self.state.notice().map(|n| n.trim_start_matches("⚠ ").to_string());
                }
            }
            PromptKind::Delete => {
                self.state.delete_entry(&path);
                self.prompt = None;
                self.now_tags = None;
            }
            PromptKind::SeparateStems => {
                let sel = prompt.stem_selection;
                self.prompt = None;
                self.state.start_separation(path, sel);
            }
        }
    }

    fn render_prompt(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let prompt = self.prompt.as_ref().expect("prompt");
        let name = prompt.entry.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let recoverable = row_menu::delete_is_recoverable();
        let title = match prompt.kind {
            PromptKind::Rename => "Rename".to_string(),
            PromptKind::SeparateStems => "Separate to stems".to_string(),
            PromptKind::Delete if recoverable => "Move to Recycle Bin".to_string(),
            PromptKind::Delete => "Delete permanently".to_string(),
        };
        let ok_text = match prompt.kind {
            PromptKind::Rename => "Rename",
            PromptKind::SeparateStems => "Export",
            PromptKind::Delete if recoverable => "Move to Recycle Bin",
            PromptKind::Delete => "Delete permanently",
        };

        let mut card = div()
            .id("row-prompt")
            .w(rems(22.))
            .max_w_full()
            .p(rems(0.875))
            .flex()
            .flex_col()
            .gap(rems(0.625))
            .rounded(rems(0.375))
            .border_1()
            .border_color(t.subtle)
            .bg(t.bg)
            .shadow_lg()
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(rems(0.5))
                    .child(div().flex_1().min_w_0().text_size(rems(0.9375)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(self.dialog_close_button("prompt-close", cx, |this| this.prompt = None)),
            );
        match prompt.kind {
            PromptKind::Rename => {
                let text: SharedString = prompt.input.clone().into();
                card = card.child(
                    div()
                        .w_full()
                        .h(rems(1.875))
                        .px(rems(0.5))
                        .flex()
                        .items_center()
                        .rounded(rems(0.25))
                        .border_1()
                        .border_color(t.accent)
                        .text_size(rems(0.8125))
                        .overflow_hidden()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .when(prompt.select_all, |s| s.bg(t.accent.opacity(0.4)))
                                .child(text),
                        )
                        .child(div().w(rems(0.0625)).h(rems(1.)).bg(t.fg)),
                );
                let ext = prompt.entry.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                if !ext.is_empty() {
                    card = card.child(
                        div()
                            .text_size(rems(0.71875))
                            .opacity(0.65)
                            .child(format!("The .{ext} extension is kept unless you type a different one.")),
                    );
                }
            }
            PromptKind::SeparateStems => {
                use crate::audio::separation::{preferred_extension, stem_output_paths, StemSelection};
                let ext = preferred_extension();
                let choices = [
                    ("stem-opt-both", StemSelection::Both),
                    ("stem-opt-vocals", StemSelection::VocalsOnly),
                    ("stem-opt-inst", StemSelection::InstrumentalOnly),
                ];
                card = card.child(
                    div()
                        .text_size(rems(0.75))
                        .opacity(0.72)
                        .truncate()
                        .child(format!("Track: {name}")),
                );
                let mut opts = div().flex().flex_col().gap(rems(0.375));
                for (id, choice) in choices {
                    let selected = prompt.stem_selection == choice;
                    let (v_path, i_path) = stem_output_paths(&prompt.entry.path, choice, ext == "mp3");
                    let files_preview = [v_path, i_path]
                        .into_iter()
                        .flatten()
                        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    opts = opts.child(
                        div()
                            .id(id)
                            .px(rems(0.625))
                            .py(rems(0.45))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(rems(0.55))
                            .rounded(rems(0.25))
                            .border_1()
                            .border_color(if selected { t.accent } else { t.subtle })
                            .when(selected, |s| s.bg(t.accent.opacity(0.14)))
                            .hover(|s| s.bg(if selected { t.accent.opacity(0.18) } else { t.hover }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(p) = this.prompt.as_mut() {
                                        p.stem_selection = choice;
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .size(rems(0.75))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(if selected { t.accent } else { t.subtle })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(selected, |s| {
                                        s.child(div().size(rems(0.375)).rounded_full().bg(t.accent))
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(rems(0.1))
                                    .child(
                                        div()
                                            .text_size(rems(0.8125))
                                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                            .child(choice.label()),
                                    )
                                    .child(
                                        div()
                                            .text_size(rems(0.6875))
                                            .opacity(0.62)
                                            .truncate()
                                            .child(files_preview),
                                    ),
                            ),
                    );
                }
                card = card.child(opts);
            }
            PromptKind::Delete => {
                let msg = if recoverable {
                    format!("\"{name}\" goes to the Recycle Bin — you can restore it from there.")
                } else {
                    format!("\"{name}\" is deleted for good. This cannot be undone.")
                };
                card = card.child(div().text_size(rems(0.8125)).child(msg));
            }
        }
        if let Some(err) = prompt.error.as_ref() {
            card = card.child(div().text_size(rems(0.75)).text_color(t.accent).child(format!("⚠ {err}")));
        }
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .h(rems(1.75))
                .px(rems(0.75))
                .flex()
                .items_center()
                .rounded(rems(0.25))
                .border_1()
                .border_color(if primary { t.accent } else { t.subtle })
                .text_size(rems(0.8125))
                .when(primary, |s| s.text_color(t.accent))
                .hover(|s| s.bg(t.hover))
                .child(label)
        };
        card = card.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(rems(0.5))
                .mt(rems(0.25))
                .child(button("prompt-cancel", "Cancel", false).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.prompt = None;
                        cx.notify();
                    }),
                ))
                .child(button("prompt-ok", ok_text, true).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.confirm_prompt(cx);
                        this.load_durations(cx);
                        cx.notify();
                    }),
                )),
        );

        div()
            .id("row-prompt-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.prompt = None;
                    cx.notify();
                }),
            )
            .child(card)
    }


    // ---------------- rename (F2) ----------------

    fn open_rename_for_selection(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.state.selected.and_then(|i| self.state.entries.get(i)).cloned() else { return };
        if !row_menu::menu_for(&entry).rename {
            return;
        }
        let name = entry.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.context_menu = None;
        self.prompt = Some(Prompt {
            kind: PromptKind::Rename,
            entry,
            input: name,
            select_all: true,
            error: None,
            stem_selection: crate::audio::separation::StemSelection::Both,
        });
        cx.notify();
    }

    // ---------------- track details / tags ----------------

    /// Keeps the now-playing tags in sync with the loaded track, reading them off the UI thread.
    fn sync_now_playing_tags(&mut self, cx: &mut Context<Self>) {
        let current = self.state.now_playing_path().map(|p| p.to_path_buf());
        let Some(path) = current else {
            self.now_tags = None;
            return;
        };
        if self.now_tags.as_ref().is_some_and(|t| t.path == path) || self.now_tags_pending.as_ref() == Some(&path) {
            return;
        }
        if self.now_tags.as_ref().is_some_and(|t| t.path != path) {
            self.now_tags = None;
        }
        self.now_tags_pending = Some(path.clone());
        cx.spawn(async move |this, cx| {
            let probe = path.clone();
            let loaded = cx.background_executor().spawn(async move { tags_ui::load_tags(&probe) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.now_tags_pending.as_ref() == Some(&path) {
                    this.now_tags_pending = None;
                }
                if this.state.now_playing_path() == Some(path.as_path()) {
                    this.now_tags = Some(loaded);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_details(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.context_menu = None;
        // Reuse the already loaded now-playing tags when they belong to this file.
        let ready = self.now_tags.as_ref().filter(|t| t.path == path).map(|t| tags_ui::LoadedTags {
            path: t.path.clone(),
            info: t.info.clone(),
            cover: t.cover.clone(), cover_thumb: t.cover_thumb.clone(),
        });
        let needs_load = ready.is_none();
        self.details = Some(tags_ui::DetailsDialog { path: path.clone(), loaded: ready });
        scrollbar::set_handle_offset(&self.details_scroll, 0.0);
        cx.notify();
        if !needs_load {
            return;
        }
        cx.spawn(async move |this, cx| {
            let probe = path.clone();
            let loaded = cx.background_executor().spawn(async move { tags_ui::load_tags(&probe) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(d) = this.details.as_mut() {
                    if d.path == path {
                        d.loaded = Some(loaded);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Small crisp close button using the same glyph as the window close button.
    fn dialog_close_button(&self, id: &'static str, cx: &mut Context<Self>, on_close: fn(&mut Self)) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(rems(1.5))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(rems(0.25))
            .cursor_pointer()
            .opacity(0.8)
            .hover(|s| s.bg(t.hover).opacity(1.0))
            .occlude()
            .child(icon_element(icon_path::WIN_CLOSE, 11., t.fg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    on_close(this);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    /// Full-content Track Details page (same in-place pattern as the Options page): back button +
    /// two-line title, fixed cover art at the top-left and a scrollable TAGS/FILE column.
    fn render_details(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let d = self.details.as_ref().expect("details");
        let file_name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

        // Square cover: 25% of the Track Details panel width (= window width, the page is
        // size_full), recomputed every frame so it resizes live with the window and never
        // exceeds 25% of the panel width.
        let panel_w: f32 = window.viewport_size().width.into();
        let art_side = tags_ui::details_cover_side(panel_w);
        let art_size = px(art_side);
        // Placeholder icon scales with the cover (40px at the old fixed 9rem size).
        let placeholder_icon = (art_side * 40.0 / 144.0).clamp(8.0, 40.0);
        let art: gpui::AnyElement = match d.loaded.as_ref().and_then(|l| l.cover.clone()) {
            Some(cover) => img(cover)
                .size(art_size)
                .flex_shrink_0()
                .rounded(rems(0.25))
                .overflow_hidden()
                .border_1()
                .border_color(t.subtle)
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
            None => div()
                .size(art_size)
                .flex_shrink_0()
                .rounded(rems(0.25))
                .border_1()
                .border_color(t.subtle.opacity(0.6))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(icon_element(icon_path::AUDIO, placeholder_icon, t.fg.opacity(0.45)))
                .into_any_element(),
        };

        let mut info_col = div().w_full().min_w_0().flex().flex_col().gap(rems(0.5));
        match d.loaded.as_ref() {
            None => {
                info_col = info_col.child(div().text_size(rems(0.8125)).opacity(0.7).child("Reading tags…"));
            }
            Some(loaded) => {
                for (section, rows) in tags_ui::detail_rows(&d.path, &loaded.info) {
                    if section.is_empty() {
                        // File rows follow the tags without a heading: just a thin hairline separator.
                        info_col = info_col.child(
                            div().w_full().h(px(1.)).flex_shrink_0().my(rems(0.25)).bg(t.subtle.opacity(0.6)),
                        );
                    } else {
                        info_col = info_col.child(
                            div()
                                .text_size(rems(0.6875))
                                .opacity(0.6)
                                .mt(rems(0.125))
                                .child(section.to_uppercase()),
                        );
                    }
                    for (label, value) in rows {
                        info_col = info_col.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_start()
                                .gap(rems(0.5))
                                .text_size(rems(0.8125))
                                .child(div().w(rems(5.25)).flex_shrink_0().opacity(0.65).child(label))
                                .child(div().flex_1().min_w_0().child(value)),
                        );
                    }
                }
            }
        }

        div()
            .id("track-details")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.fg)
            .p(rems(0.625))
            // swallow clicks so nothing underneath reacts
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(rems(0.375))
                    .flex_shrink_0()
                    .min_w_0()
                    .pb(rems(0.5))
                    .mb(rems(0.75))
                    .border_b_1()
                    .border_color(t.subtle)
                    .child(
                        div()
                            .id("details-back")
                            .size(rems(1.75))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(rems(0.25))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icon_element(icon_path::BACK, 16., t.fg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.details = None;
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(rems(1.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Track Details"),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rems(0.8125))
                                    .font_weight(FontWeight::NORMAL)
                                    .child(file_name),
                            ),
                    ),
            )
            .child(
                div()
                    .id("track-details-body")
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(rems(0.875))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    // cover art: fixed at the top-left, never scrolls
                    .child(div().flex_shrink_0().flex().flex_col().items_start().child(art))
                    // metadata: scrolls vertically when it is taller than the available height
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("track-details-scroll")
                                    .h_full()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.details_scroll)
                                    .flex()
                                    .flex_col()
                                    .pr(rems(scrollbar::BAR_WIDTH_REM))
                                    .child(info_col),
                            )
                            .children(self.scrollbar_for("track-details-scrollbar", ScrollTarget::Details, cx)),
                    ),
            )
    }

    /// Now-playing title line: optional cover thumbnail + title, with an "Artist — Album"
    /// subtitle when the tags are known. Clicking it opens Track Details.
    fn render_now_playing_line(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let title = self.state.now_playing_title();
        let loaded = self
            .state
            .now_playing_path()
            .and_then(|p| self.now_tags.as_ref().filter(|tg| tg.path == p));
        let cover = loaded.and_then(|l| l.cover.clone());
        let subtitle = loaded.and_then(|l| l.info.subtitle());
        let path = self.state.now_playing_path().map(|p| p.to_path_buf());

        if cover.is_none() && subtitle.is_none() {
            return div()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .truncate()
                .text_size(rems(0.8125))
                .child(title)
                .into_any_element();
        }

        let mut text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(div().w_full().min_w_0().overflow_hidden().whitespace_nowrap().truncate().text_size(rems(0.8125)).child(title));
        if let Some(sub) = subtitle {
            text = text.child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(rems(0.71875))
                    .opacity(0.65)
                    .child(sub),
            );
        }
        let mut row = div()
            .id("now-playing-line")
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .gap(rems(0.5));
        if let Some(cover) = cover {
            row = row.child(
                img(cover)
                    .size(rems(2.))
                    .flex_shrink_0()
                    .rounded(rems(0.25))
                    .overflow_hidden()
                    .border_1()
                    .border_color(self.theme.subtle)
                    .object_fit(gpui::ObjectFit::Cover),
            );
        }
        row = row.child(text);
        if let Some(path) = path {
            row = row.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.open_details(path.clone(), cx);
                }),
            );
        }
        row.into_any_element()
    }

    /// Decodes the cassette GIF once, keeps its label colour tied to the loaded track and
    /// advances (or freezes) the animation according to the playback state.
    fn sync_cassette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::cassette::{CassetteArt, Motion};
        if self.cassette.take_decode_slot() {
            cx.spawn(async move |this, cx| {
                let art = cx.background_executor().spawn(async move { CassetteArt::decode_embedded() }).await;
                if let Some(art) = art {
                    let art = std::sync::Arc::new(art);
                    // Tint for whatever track is current by now, off the UI thread.
                    let hue = this.update(cx, |this, _| {
                        this.cassette.set_art(art.clone());
                        platform::set_taskbar_cassette_art(art.clone());
                        this.cassette.mark_requested();
                        (this.cassette.current_hue(), this.cassette.current_shell(), this.cassette.current_model())
                    });
                    let Ok((hue, shell, model)) = hue else { return };
                    let images = cx.background_executor().spawn({
                        let art = art.clone();
                        async move { art.render_model_sets(hue, shell, model) }
                    }).await;
                    let _ = this.update(cx, |this, cx| {
                        for img in this.cassette.install_model_images(hue, shell, model, images) {
                            cx.drop_image(img, None);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        let path = self.state.now_playing_path().map(|p| p.to_path_buf());
        self.cassette.sync_track(path.as_deref());
        if self.cassette.art.is_some() && self.cassette.needs_rebuild()
            && let Some(art) = self.cassette.art.clone()
        {
            self.cassette.mark_requested();
            let hue = self.cassette.current_hue();
            let shell = self.cassette.current_shell();
            let model = self.cassette.current_model();
            // Build the recoloured frames in the background; the previous colour stays
            // visible until they are ready, so changing tracks never stalls the UI.
            cx.spawn(async move |this, cx| {
                let images = cx.background_executor().spawn(async move { art.render_model_sets(hue, shell, model) }).await;
                let _ = this.update(cx, |this, cx| {
                    for img in this.cassette.install_model_images(hue, shell, model, images) {
                        cx.drop_image(img, None);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        let motion = match self.state.status() {
            PlaybackStatus::Playing => Motion::Playing,
            PlaybackStatus::Paused => Motion::Paused,
            PlaybackStatus::Stopped => Motion::Stopped,
        };
        let now = std::time::Instant::now();
        let speed = self.state.speed;
        self.cassette.set_tape_progress(self.cassette_tape_progress());
        self.cassette.advance_with_speed(motion, now, speed);
        self.sync_cassette_overlay(window, cx);

        // Lazily decode ONLY the current track's dancer off the UI thread.
        // The previous visible frame (or the cassette) remains until the new dancer is ready.
        let current_dancer = crate::ui::dancer::dancer_for_track(self.cassette.current_content_hash());
        let need_dancer_frames = (self.cassette_expanded || self.floating_cassette)
            && crate::ui::dancer::is_dancer(&self.state.animation);
        let evicted = if need_dancer_frames {
            let (evicted, request) = self.dancer.request_load(current_dancer);
            if let Some(id) = request {
                cx.spawn(async move |this, cx| {
                    let decoded = cx
                        .background_executor()
                        .spawn(async move { crate::ui::dancer::decode_dancer(id) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        for old in this.dancer.finish_load(id, decoded) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            evicted
        } else {
            self.dancer.unload_frames()
        };
        for old in evicted {
            cx.drop_image(old, None);
        }
        if self.settings_open && self.settings_category == SettingsCategory::Display {
            if let Some(old_preview) = self.dancer.ensure_preview(
                if crate::ui::dancer::is_dancer(&self.state.animation) { current_dancer } else { crate::ui::dancer::CASSETTE_ID },
            ) {
                cx.drop_image(old_preview, None);
            }
        }
        if (need_dancer_frames || (self.settings_open && crate::ui::dancer::is_dancer(&self.state.animation)))
            && self.dancer.ground_shadow_image().is_none()
        {
            self.dancer.ensure_ground_shadow();
        }
        self.dancer.advance(motion, now, speed);

        if motion == Motion::Playing
            && (self.cassette.current_image().is_some() || self.dancer.current_image().is_some())
        {
            // Redraw at display refresh while playing so cassette reels and 30-frame dancer advance smoothly.
            window.request_animation_frame();
        }
    }

    /// Tape progress [0, 1] shown by the cassette (a seek preview wins over the live position).
    fn cassette_tape_progress(&self) -> f32 {
        let total = self.state.duration();
        if let Some(p) = self.seek_preview {
            p
        } else if total.is_zero() || self.state.status() == PlaybackStatus::Stopped {
            0.0
        } else {
            (self.state.position().as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
        }
    }

    /// Rebuilds the tape/reel overlay when the playback progress or either reel angle changed.
    fn sync_cassette_overlay(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(art) = self.cassette.art.clone() else { return };
        let progress = self.cassette_tape_progress();
        let angle = self.cassette.reel_angles();
        let tape = self.cassette.current_tape();
        let model = self.cassette.current_model();
        let hub = self.cassette.current_hub();
        let key = ((progress.clamp(0.0, 1.0) * 2000.0).round() as u32, (angle.left * 10.0).round() as u32, (angle.right * 10.0).round() as u32, tape, model.index(), hub);
        self.cassette_overlay_key = Some(key);
        // Only rebuild the overlay variants that are actually on screen. Each variant costs
        // milliseconds of vector rasterisation per animation frame, and rebuilding hidden ones
        // stole time from scrolling while music played.
        let dancer = crate::ui::dancer::is_dancer(&self.state.animation);
        let need_mini = !self.cassette_expanded && !self.floating_cassette;
        let need_cassette_stage = (!dancer || self.dancer.current_image().is_none())
            && (self.cassette_expanded || self.floating_cassette);
        let vp = window.viewport_size();
        let floating_compact = self.floating_cassette
            && crate::ui::cassette::floating_cassette_rect(vp.width.into(), vp.height.into()).w <= 360.0;
        let need_compact = need_cassette_stage && floating_compact;
        // Large floating cassette and the expanded cassette draw the full-resolution overlay;
        // the compact floating overlay falls back to the full one only if compact is missing.
        let need_full = need_cassette_stage && !floating_compact;

        if need_full && (self.cassette_overlay_full_key != Some(key) || self.cassette_overlay.is_none()) {
            let img = art.overlay_model_image(progress, angle, tape, model, hub);
            if let Some(old) = self.cassette_overlay.replace(img) {
                cx.drop_image(old, None);
            }
            self.cassette_overlay_full_key = Some(key);
        }
        if need_compact && (self.cassette_overlay_compact_key != Some(key) || self.cassette_overlay_compact.is_none()) {
            let compact = art.overlay_model_compact_image(progress, angle, tape, model, hub);
            if let Some(old) = self.cassette_overlay_compact.replace(compact) {
                cx.drop_image(old, None);
            }
            self.cassette_overlay_compact_key = Some(key);
        }
        if need_mini && (self.cassette_overlay_mini_key != Some(key) || self.cassette_overlay_mini.is_none()) {
            let mini = art.overlay_model_mini_image(progress, angle, tape, model, hub);
            if let Some(old) = self.cassette_overlay_mini.replace(mini) {
                cx.drop_image(old, None);
            }
            self.cassette_overlay_mini_key = Some(key);
        }
    }

    /// Cassette image: far right of the now-playing row, directly above the track time.
    /// Clicking it expands the cassette to the full window width.
    fn render_cassette(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        debug_assert!(!crate::ui::dancer::stage_uses_dancer(
            &self.state.animation,
            crate::ui::dancer::RenderSurface::MiniList,
        ));
        let image = self.cassette.current_mini_image()?;
        const HEIGHT_REM: f32 = 2.5;
        let overlay = self.cassette_overlay_mini.clone();
        Some(
            div()
                .id("cassette")
                .relative()
                .flex_shrink_0()
                .h(rems(HEIGHT_REM))
                .w(rems(HEIGHT_REM * crate::ui::cassette::ASPECT))
                .child(
                    img(image)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .children(overlay.map(|ov| cassette_overlay_canvas(ov, self.cassette.current_model())))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.cassette_expanded = true;
                        this.sync_window_mode();
                        this.context_menu = None;
                        this.details = None;
                        this.settings_open = false;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    /// Full-width animated cassette above the seek slider. Double-clicking it returns to the list.
    /// The playing track's title and filename are written on the cassette's cream label.
    fn render_expanded_cassette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::cassette as cas;
        let image = self.cassette.current_image();
        let bounds_cell = self.cassette_area_bounds.clone();
        let area = bounds_cell.get();
        let avail_w: f32 = area.size.width.into();
        let avail_h: f32 = area.size.height.into();
        let fitted = cas::fitted_cassette_rect(avail_w, avail_h);

        let label_text = self.state.now_playing_path().and_then(|p| {
            let tags = self.now_tags.as_ref().filter(|tg| tg.path == p);
            cas::label_lines(
                Some(p),
                tags.and_then(|t| t.info.title.as_deref()),
                tags.and_then(|t| t.info.artist.as_deref()),
            )
        });
        // The playing track's embedded cover art (same image as the now-playing row / Track Details).
        let label_cover = self
            .state
            .now_playing_path()
            .and_then(|p| self.now_tags.as_ref().filter(|tg| tg.path == p))
            .and_then(|t| t.cover.clone())
            .filter(|_| label_text.is_some());

        let mut stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_hidden();
        stage = stage.child(
            canvas(
                move |b, window, _| {
                    if bounds_cell.get() != b {
                        bounds_cell.set(b);
                        // Re-render once with the measured size so the label overlay lines up.
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );

        if crate::ui::dancer::stage_uses_dancer(&self.state.animation, crate::ui::dancer::RenderSurface::Expanded)
            && self.dancer.current_image().is_some()
        {
            let layout = crate::ui::dancer::dancer_stage_layout(avail_w, avail_h);
            let drect = layout.dancer;
            if drect.w > 0.0 {
                // Soft elliptical ground shadow right under the dancer's feet (behind the figure).
                if let Some(shadow) = self.dancer.ground_shadow_image() {
                        let sr = layout.shadow;
                        stage = stage.child(
                            img(shadow)
                                .absolute()
                                .left(px(sr.x))
                                .top(px(sr.y))
                                .w(px(sr.w))
                                .h(px(sr.h))
                                .object_fit(gpui::ObjectFit::Fill),
                        );
                    }
                    if let Some(frame_img) = self.dancer.current_image() {
                    stage = stage.child(
                        div()
                            .absolute()
                            .left(px(drect.x))
                            .top(px(drect.y))
                            .w(px(drect.w))
                            .h(px(drect.h))
                            .child(
                                img(frame_img)
                                    .id("dancer-expanded-image")
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Contain),
                            ),
                    );
                }
            }
        } else if fitted.w > 0.0 {
            let mut cassette_box = div()
                .absolute()
                .left(px(fitted.x))
                .top(px(fitted.y))
                .w(px(fitted.w))
                .h(px(fitted.h));
            // Soft drop shadow behind the cassette, following its silhouette.
            if let Some(shadow) = self.cassette.art.as_ref().map(|a| a.shadow_image()) {
                let pad_x = fitted.w * cas::SHADOW_PAD / cas::SRC_SIZE.0;
                let pad_y = fitted.h * cas::SHADOW_PAD / cas::SRC_SIZE.1;
                cassette_box = cassette_box.child(
                    img(shadow)
                        .absolute()
                        .left(px(-pad_x))
                        .top(px(-pad_y))
                        .w(px(fitted.w + 2.0 * pad_x))
                        .h(px(fitted.h + 2.0 * pad_y))
                        .object_fit(gpui::ObjectFit::Fill),
                );
            }
            if let Some(image) = image.clone() {
                cassette_box = cassette_box.child(
                    img(image)
                        .id("cassette-expanded-image")
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                );
            }
            if let Some(ov) = self.cassette_overlay.clone() {
                cassette_box = cassette_box.child(cassette_overlay_canvas(ov, self.cassette.current_model()));
            }
            if let Some((line1, line2)) = label_text {
                let ink = rgb(0x111111);
                let has_cover = label_cover.is_some();
                if let Some(cover) = label_cover {
                    // Square thumbnail on the left of the label, before the title and filename.
                    let cr = cas::label_cover_rect(fitted);
                    let radius = px(cas::label_cover_radius_px(fitted.h));
                    cassette_box = cassette_box.child(
                        div()
                            .absolute()
                            .left(px(cr.x - fitted.x))
                            .top(px(cr.y - fitted.y))
                            .w(px(cr.w))
                            .h(px(cr.h))
                            .rounded(radius)
                            .overflow_hidden()
                            .border_1()
                            .border_color(hsla(30.0 / 360.0, 0.25, 0.35, 0.45))
                            .child(
                                img(cover)
                                    .size_full()
                                    .rounded(radius)
                                    .object_fit(gpui::ObjectFit::Cover),
                            ),
                    );
                }
                for (ix, text) in [line1, line2].into_iter().enumerate() {
                    if text.trim().is_empty() {
                        continue;
                    }
                    let r = cas::label_line_rect_for(fitted, ix, has_cover);
                    // label_line_rect is relative to the fitted rect's origin, which is this box.
                    let font_px = cas::label_font_px(fitted.h, ix);
                    let mut line = div()
                        .absolute()
                        .left(px(r.x - fitted.x))
                        .top(px(r.y - fitted.y))
                        .w(px(r.w))
                        .h(px(r.h))
                        .flex()
                        .items_end()
                        .overflow_hidden()
                        .text_size(px(font_px))
                        .line_height(px(font_px * 1.25))
                        .font_family(if cas::contains_rtl(&text) { "Vazirmatn" } else { "Segoe UI" })
                        .font_weight(if ix == 0 { FontWeight::BOLD } else { FontWeight::MEDIUM })
                        .text_color(if ix == 0 { ink } else { rgb(0x202020) })
                        .child(
                            div()
                                .min_w_0()
                                .max_w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .child(text),
                        );
                    // With cover art the lines start right after the thumbnail; otherwise centred.
                    line = if has_cover { line.justify_start() } else { line.justify_center() };
                    cassette_box = cassette_box.child(line);
                }
            }
            stage = stage.child(cassette_box);
        } else if let Some(image) = image {
            // First frame before the area is measured: show the fitted image without text.
            stage = stage.child(
                img(image)
                    .id("cassette-expanded-image")
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain),
            );
        }

        div()
            .id("cassette-expanded")
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .p(rems(0.5))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    // A single click keeps the animation open; only a double-click returns to the list
                    // (same as the floating cassette view and Android). Esc still toggles the view.
                    if expanded_cassette_exits_on_click(ev.click_count) {
                        this.cassette_expanded = false;
                        this.sync_window_mode();
                        cx.notify();
                    }
                }),
            )
            .child(stage)
    }

    fn enter_floating_cassette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_embedded() {
            return;
        }
        if self.floating_cassette {
            return;
        }
        use crate::ui::cassette as cas;
        self.settings_open = false;
        self.eq_open = false;
        self.eq_preset_menu_open = false;
        self.open_font_dropdown = None;
        self.animation_dropdown_open = false;
        self.context_menu = None;
        self.details = None;
        self.prompt = None;
        self.dragging = None;
        self.persist_window_session();
        self.floating_cassette = true;
        self.sync_window_mode();
        self.border_applied = None;
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
        platform::enter_floating_cassette(
            floating_aspect_for(&self.state.animation),
            cas::FLOATING_DEFAULT_W,
            cas::FLOATING_MIN_W,
            cas::FLOATING_MAX_W,
            self.state.floating_rect,
        );
        self.persist_window_session();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn exit_floating_cassette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.floating_cassette {
            return;
        }
        self.persist_window_session();
        self.floating_cassette = false;
        self.dragging = None;
        self.cassette_expanded = true;
        self.sync_window_mode();
        self.cassette_area_bounds.set(Bounds::default());
        self.border_applied = None;
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
        platform::exit_floating_cassette();
        self.persist_window_session();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Frameless, transparent, always-on-top floating cassette-only view with proportional
    /// seek slider on the lower label band and transport controls on the bottom trapezoid.
    #[allow(clippy::too_many_arguments)]
    fn render_floating_cassette(
        &self,
        window: &Window,
        ui_font: gpui::Font,
        seek_fraction: f32,
        status: PlaybackStatus,
        repeat: RepeatMode,
        repeat_icon: &'static str,
        shuffle: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use crate::ui::cassette as cas;
        let vp = window.viewport_size();
        let win_w: f32 = vp.width.into();
        let win_h: f32 = vp.height.into();
        let fitted = cas::floating_cassette_rect(win_w, win_h);
        let use_compact = fitted.w <= 360.0;
        let image = if use_compact {
            self.cassette.current_compact_image()
        } else {
            self.cassette.current_image()
        };

        let label_text = self.state.now_playing_path().and_then(|p| {
            let tags = self.now_tags.as_ref().filter(|tg| tg.path == p);
            cas::label_lines(
                Some(p),
                tags.and_then(|t| t.info.title.as_deref()),
                tags.and_then(|t| t.info.artist.as_deref()),
            )
        });
        let label_cover = self
            .state
            .now_playing_path()
            .and_then(|p| self.now_tags.as_ref().filter(|tg| tg.path == p))
            .and_then(|t| t.cover.clone())
            .filter(|_| label_text.is_some());

        let mut stage = div().relative().size_full().overflow_hidden();

        if fitted.w > 0.0 {
            let use_dancer = crate::ui::dancer::stage_uses_dancer(
                &self.state.animation,
                crate::ui::dancer::RenderSurface::Floating,
            );
            // Dancers use the whole transparent window: the figure stands above the seek slider
            // and the transport pill sits underneath it. The cassette keeps its own body rect.
            let dancer_layout = crate::ui::dancer::floating_dancer_layout(win_w, win_h);
            let mut cassette_box = if use_dancer {
                div().absolute().left_0().top_0().w(px(win_w)).h(px(win_h))
            } else {
                div()
                    .absolute()
                    .left(px(fitted.x))
                    .top(px(fitted.y))
                    .w(px(fitted.w))
                    .h(px(fitted.h))
            };

            if use_dancer {
                let drect = dancer_layout.dancer;
                if drect.w > 0.0 {
                    if let Some(shadow) = self.dancer.ground_shadow_image().filter(|_| self.dancer.current_image().is_some()) {
                        let sh = dancer_layout.shadow;
                        cassette_box = cassette_box.child(
                            img(shadow)
                                .absolute()
                                .left(px(sh.x))
                                .top(px(sh.y))
                                .w(px(sh.w))
                                .h(px(sh.h))
                                .object_fit(gpui::ObjectFit::Fill),
                        );
                    }
                    if let Some(frame_img) = self.dancer.current_image() {
                        cassette_box = cassette_box.child(
                            div()
                                .absolute()
                                .left(px(drect.x))
                                .top(px(drect.y))
                                .w(px(drect.w))
                                .h(px(drect.h))
                                .child(
                                    img(frame_img)
                                        .id("dancer-floating-image")
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Contain),
                                ),
                        );
                    } else if let Some(fallback) = self.cassette.current_image() {
                        // First load: show the cassette until the dancer has been decoded.
                        cassette_box = cassette_box.child(
                            div()
                                .absolute()
                                .left(px(drect.x))
                                .top(px(drect.y))
                                .w(px(drect.w))
                                .h(px(drect.h))
                                .child(
                                    img(fallback)
                                        .id("dancer-floating-fallback")
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Contain),
                                ),
                        );
                    }
                }
            } else {
                // Soft silhouette drop shadow behind the cassette.
                if let Some(shadow) = self.cassette.art.as_ref().map(|a| a.shadow_image()) {
                    let pad_x = fitted.w * cas::SHADOW_PAD / cas::SRC_SIZE.0;
                    let pad_y = fitted.h * cas::SHADOW_PAD / cas::SRC_SIZE.1;
                    cassette_box = cassette_box.child(
                        img(shadow)
                            .absolute()
                            .left(px(-pad_x))
                            .top(px(-pad_y))
                            .w(px(fitted.w + 2.0 * pad_x))
                            .h(px(fitted.h + 2.0 * pad_y))
                            .object_fit(gpui::ObjectFit::Fill),
                    );
                }
                if let Some(image) = image {
                    cassette_box = cassette_box.child(
                        img(image)
                            .id("cassette-floating-image")
                            .size_full()
                            .object_fit(gpui::ObjectFit::Fill),
                    );
                }
                let floating_ov = if use_compact {
                    self.cassette_overlay_compact.clone().or_else(|| self.cassette_overlay.clone())
                } else {
                    self.cassette_overlay.clone()
                };
                if let Some(ov) = floating_ov {
                    cassette_box = cassette_box.child(cassette_overlay_canvas(ov, self.cassette.current_model()));
                }
            }
            // Cover art thumbnail + 2-line label text on the cream band.
            if !use_dancer {
            if let Some((line1, line2)) = label_text {
                let ink = rgb(0x111111);
                let has_cover = label_cover.is_some();
                if let Some(cover) = label_cover {
                    let cr = cas::label_cover_rect(fitted);
                    let radius = px(cas::label_cover_radius_px(fitted.h));
                    cassette_box = cassette_box.child(
                        div()
                            .absolute()
                            .left(px(cr.x - fitted.x))
                            .top(px(cr.y - fitted.y))
                            .w(px(cr.w))
                            .h(px(cr.h))
                            .rounded(radius)
                            .overflow_hidden()
                            .border_1()
                            .border_color(hsla(30.0 / 360.0, 0.25, 0.35, 0.45))
                            .child(img(cover).size_full().rounded(radius).object_fit(gpui::ObjectFit::Cover)),
                    );
                }
                for (ix, text) in [line1, line2].into_iter().enumerate() {
                    if text.trim().is_empty() {
                        continue;
                    }
                    let r = cas::floating_label_line_rect(fitted, ix, has_cover);
                    let font_px = cas::floating_label_font_px(fitted.h, ix);
                    let mut line = div()
                        .absolute()
                        .left(px((r.x - fitted.x).round()))
                        .top(px((r.y - fitted.y).round()))
                        .w(px(r.w.round()))
                        .h(px(r.h.ceil()))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .text_size(px(font_px))
                        .line_height(px((font_px * 1.12).round()))
                        .font_family(if cas::contains_rtl(&text) { "Vazirmatn" } else { "Segoe UI" })
                        .font_weight(if ix == 0 { FontWeight::BOLD } else { FontWeight::MEDIUM })
                        .text_color(if ix == 0 { ink } else { rgb(0x202020) })
                        .child(
                            div()
                                .min_w_0()
                                .max_w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .child(text),
                        );
                    line = if has_cover { line.justify_start() } else { line.justify_center() };
                    cassette_box = cassette_box.child(line);
                }
            }

            }

            // Red-line zone: proportional track seek slider on the lower coloured label band.
            let sr = if use_dancer { dancer_layout.seek } else { cas::floating_seek_rect(fitted) };
            let frac = seek_fraction.clamp(0.0, 1.0);
            let (track_h, thumb_px) = cas::floating_seek_metrics(fitted.h);
            let seek_bounds = self.seek_bounds.clone();
            let seek_ink = if use_dancer { rgb(0xF5F7FA) } else { rgb(0x1E1B2E) };
            let seek_bar = div()
                .when(use_dancer, |d| {
                    d.px(px(6.0))
                        .rounded_full()
                        .bg(gpui::Rgba { r: 0.08, g: 0.09, b: 0.12, a: 0.72 })
                })
                .id("floating-seek")
                .absolute()
                .left(px(sr.x))
                .top(px(sr.y))
                .w(px(sr.w))
                .h(px(sr.h))
                .flex()
                .items_center()
                .cursor_pointer()
                .child(
                    canvas(move |b, _, _| seek_bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(thumb_px * 0.5))
                        .right(px(thumb_px * 0.5))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .w_full()
                                .h(px(track_h))
                                .rounded_full()
                                .bg(seek_ink.opacity(0.28))
                                .child(div().h_full().rounded_full().bg(seek_ink.opacity(0.88)).w(relative(frac))),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px((sr.h - thumb_px) * 0.5))
                                .left(relative(frac))
                                .ml(px(-thumb_px * 0.5))
                                .w(px(thumb_px))
                                .h(px(thumb_px))
                                .rounded_full()
                                .bg(seek_ink),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        this.dragging = Some(Slider::Seek);
                        this.apply_drag(Slider::Seek, ev.position, false);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                        if let Some(s) = this.dragging.take() {
                            this.apply_drag(s, ev.position, true);
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }),
                );
            cassette_box = cassette_box.child(seek_bar);

            // Blue-line zone: proportional transport controls on the upper ribbed bottom trapezoid
            // (no volume slider). Adaptive contrast for all 8 cassette shell colours.
            let tr = if use_dancer { dancer_layout.transport } else { cas::floating_transport_rect(fitted) };
            let pal = cas::floating_controls_palette(self.cassette.current_shell());
            let (icon_color, active_color, pill_bg, hover_bg) = if use_dancer {
                (
                    rgb(0xF5F7FA),
                    rgb(0x60A5FA),
                    gpui::Rgba { r: 0.08, g: 0.09, b: 0.12, a: 0.78 },
                    gpui::Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.18 },
                )
            } else {
                (
                    rgb(pal.icon_rgb),
                    rgb(pal.active_rgb),
                    gpui::Rgba { r: pal.pill_rgba.0, g: pal.pill_rgba.1, b: pal.pill_rgba.2, a: pal.pill_rgba.3 },
                    gpui::Rgba { r: pal.hover_rgba.0, g: pal.hover_rgba.1, b: pal.hover_rgba.2, a: pal.hover_rgba.3 },
                )
            };
            let cas::FloatingTransportMetrics { btn_w, btn_h, icon_sz, play_sz, pill_r, btn_r, dot_w, dot_h } =
                cas::floating_transport_metrics(tr.w, tr.h);

            let make_btn = |id: &'static str,
                            path: &'static str,
                            sz: f32,
                            active: bool,
                            cx: &mut Context<Self>,
                            action: fn(&mut PlayerView)| {
                let col = if active { active_color } else { icon_color };
                div()
                    .id(id)
                    .w(px(btn_w))
                    .h(px(btn_h))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(btn_r))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .child(svg().path(path).size(px(sz)).flex_shrink_0().text_color(col))
                    .when(active, |s| {
                        s.child(
                            div()
                                .absolute()
                                .bottom(px(btn_h * 0.08))
                                .w(px(dot_w))
                                .h(px(dot_h))
                                .rounded_full()
                                .bg(active_color.opacity(0.9)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            action(this);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            };

            let play_icon = if status == PlaybackStatus::Playing { icon_path::PAUSE } else { icon_path::PLAY };
            let transport_row = div()
                .id("floating-transport")
                .absolute()
                .left(px(tr.x))
                .top(px(tr.y))
                .w(px(tr.w))
                .h(px(tr.h))
                .px(px(tr.w * 0.03))
                .rounded(px(pill_r))
                .bg(pill_bg)
                .flex()
                .flex_row()
                .items_center()
                .justify_around()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(make_btn("fl-prev", icon_path::PREV, icon_sz, false, cx, |v| v.state.prev()))
                .child(make_btn("fl-play", play_icon, play_sz, false, cx, |v| v.state.toggle_play_pause()))
                .child(make_btn("fl-stop", icon_path::STOP, icon_sz, false, cx, |v| v.state.stop()))
                .child(make_btn("fl-next", icon_path::NEXT, icon_sz, false, cx, |v| v.state.next()))
                .child(make_btn("fl-shuffle", icon_path::SHUFFLE, icon_sz, shuffle, cx, |v| v.state.toggle_shuffle()))
                .child(make_btn("fl-repeat", repeat_icon, icon_sz, repeat != RepeatMode::None, cx, |v| v.state.cycle_repeat()));
            cassette_box = cassette_box.child(transport_row);

            stage = stage.child(cassette_box);
        }

        div()
            .id("floating-cassette-root")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .font(ui_font)
            .cursor_pointer()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(s) = this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.apply_drag(s, ev.position, false);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    if let Some(s) = this.dragging.take() {
                        this.apply_drag(s, ev.position, true);
                        cx.notify();
                    }
                }),
            )
            .child(stage)
    }

    /// Pushes the active theme's border colour (t.subtle) to the Windows 11 window border.
    fn sync_window_border(&mut self) {
        let c = self.theme.subtle;
        let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        let (r, g, b) = (to8(c.r), to8(c.g), to8(c.b));
        let bg = self.theme.bg;
        let dark = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b < 0.5;
        let key = ((r << 16) | (g << 8) | b, dark);
        if self.border_applied != Some(key) {
            platform::set_window_border_color(r as u8, g as u8, b as u8, dark);
            self.border_applied = Some(key);
        }

    }
}


/// Paints the tape/reel overlay crop over a cassette image that fills its parent.
/// Floating window aspect ratio: portrait 1:2 while a dancer is shown, landscape for the cassette.
fn floating_aspect_for(animation: &str) -> f64 {
    if crate::ui::dancer::stage_uses_dancer(animation, crate::ui::dancer::RenderSurface::Floating) {
        crate::ui::dancer::FLOATING_DANCER_ASPECT as f64
    } else {
        crate::ui::cassette::FLOATING_ASPECT as f64
    }
}
fn cassette_overlay_canvas(overlay: std::sync::Arc<gpui::RenderImage>, model: crate::ui::cassette::CassetteModel) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let bw: f32 = bounds.size.width.into();
            let bh: f32 = bounds.size.height.into();
            let fitted = crate::ui::cassette::fitted_cassette_rect(bw, bh);
            if fitted.w <= 0.0 || fitted.h <= 0.0 {
                return;
            }
            let (ox0, oy0, ox1, oy1) = crate::ui::cassette::overlay_src_for(model);
            let sx = fitted.w / crate::ui::cassette::SRC_SIZE.0;
            let sy = fitted.h / crate::ui::cassette::SRC_SIZE.1;
            let ob = Bounds {
                origin: gpui::point(
                    bounds.origin.x + px(fitted.x + ox0 * sx),
                    bounds.origin.y + px(fitted.y + oy0 * sy),
                ),
                size: gpui::size(px((ox1 - ox0) * sx), px((oy1 - oy0) * sy)),
            };
            let _ = window.paint_image(ob, ob, gpui::Corners::default(), overlay.clone(), 0, false);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused_once {
            self.focused_once = true;
            window.focus(&self.focus, cx);
        }
        if self.is_embedded() {
            if !self.embed_attached {
                if let Some(parent) = self.embed.parent_hwnd {
                    self.embed_attached = platform::reparent_into_container(parent);
                }
            }
        } else {
            if !self.icon_applied {
                // GPUI does not apply the exe's embedded icon to the window; set it explicitly.
                platform::set_window_icon();
                platform::init_media_controls();
                self.icon_applied = platform::main_window_ready();
                if self.icon_applied {
                    if self.state.always_on_top {
                        // Restore the saved "Pin to top" state once the main window exists.
                        platform::set_always_on_top(true);
                    }
                    use crate::state::settings::WindowMode;
                    match self.state.window_mode {
                        WindowMode::Normal => {
                            if let Some(r) = self.state.window_rect {
                                platform::restore_normal_window_rect(r);
                                if self.state.window_maximized {
                                    platform::maximize_normal_window();
                                }
                            }
                        }
                        WindowMode::ExpandedCassette => {
                            if let Some(r) = self.state.window_rect {
                                platform::restore_normal_window_rect(r);
                                if self.state.window_maximized {
                                    platform::maximize_normal_window();
                                }
                            }
                            self.cassette_expanded = true;
                            self.cassette_area_bounds.set(Bounds::default());
                        }
                        WindowMode::FloatingCassette => {
                            use crate::ui::cassette as cas;
                            self.floating_cassette = true;
                            self.sync_window_mode();
                            self.border_applied = None;
                            window.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
                            platform::restore_floating_cassette(
                                floating_aspect_for(&self.state.animation),
                                cas::FLOATING_DEFAULT_W,
                                cas::FLOATING_MIN_W,
                                cas::FLOATING_MAX_W,
                                self.state.floating_rect,
                                self.state.window_rect,
                                self.state.window_maximized,
                            );
                            if self.state.window_rect.is_none() {
                                if let Some((r, maximized)) = platform::current_normal_window_state() {
                                    self.state.record_window_geometry(false, Some(r), maximized);
                                }
                            }
                            self.persist_window_session();
                        }
                    }
                }
            }
            if self.icon_applied {
                // Follows theme changes (Settings -> Display) and live system theme changes.
                if self.state.theme == "System" {
                    self.theme = Theme::resolve("System");
                }
                if !self.floating_cassette {
                    self.sync_window_border();
                }
            }
            self.sync_platform_media();
        }
        self.sync_now_playing_tags(cx);
        self.sync_cassette(window, cx);
        let zoom = fonts::clamp_zoom(self.state.ui_zoom);
        if window.rem_size() != px(16. * zoom) {
            window.set_rem_size(px(16. * zoom));
        }
        let eng_family = self.effective_english_font();
        let fa_family = fonts::resolve_persian_family(&self.state.persian_font_family);
        let mut ui_font = gpui::font(eng_family.clone());
        ui_font.fallbacks = Some(gpui::FontFallbacks::from_fonts(fonts::fallbacks_for(&eng_family, &fa_family)));
        if self.state.font_bold {
            ui_font.weight = FontWeight::BOLD;
        }
        if self.state.font_italic {
            ui_font.style = gpui::FontStyle::Italic;
        }
        let t = self.theme;
        let status = self.state.status();
        let total = self.state.duration();
        let position = self.state.position();
        let seek_fraction = if let Some(p) = self.seek_preview {
            p
        } else if total.is_zero() {
            0.0
        } else {
            (position.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
        };
        let shown_position = match self.seek_preview {
            Some(p) if !total.is_zero() => total.mul_f32(p),
            _ => position,
        };
        let repeat = self.state.repeat_mode;
        let repeat_icon = match repeat {
            RepeatMode::RepeatOne => icon_path::REPEAT_ONE,
            // Off and All share the same clean loop; colour (and the underline) shows the state.
            _ => icon_path::REPEAT_ALL,
        };
        let shuffle = self.state.shuffle;
        if self.floating_cassette {
            if platform::take_floating_exit_request() {
                cx.defer_in(window, |this, window, cx| {
                    this.exit_floating_cassette(window, cx);
                });
            }
            return self.render_floating_cassette(window, ui_font, seek_fraction, status, repeat, repeat_icon, shuffle, cx).into_any_element();
        }

        div()
            .id("root")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.fg)
            .font(ui_font)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if this.scroll_drag.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        let rem: f32 = window.rem_size().into();
                        this.drag_scrollbar(ev.position.y, rem);
                        cx.notify();
                    }
                } else if let Some(s) = this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.apply_drag(s, ev.position, false);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    if this.dragging.is_some() || std::mem::take(&mut this.slider_release_pending) {
                        // Ends a slider drag that started inside an occluding panel (EQ): keep the
                        // release from reaching click handlers underneath, e.g. a file row.
                        cx.stop_propagation();
                    }
                    if this.scroll_drag.take().is_some() {
                        cx.notify();
                    } else if let Some(s) = this.dragging.take() {
                        this.apply_drag(s, ev.position, true);
                        cx.notify();
                    }
                }),
            )
            .when(!self.is_embedded(), |s| s.child(self.render_titlebar(window, cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .p(rems(0.625))
                    .when(!self.cassette_expanded, |s| {
                        s.child(self.render_breadcrumb(cx)).child(self.render_list(cx))
                    })
                    .when(self.cassette_expanded, |s| s.child(self.render_expanded_cassette(cx)))
            // now playing + seek
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .overflow_hidden()
                    .ml(rems(0.1875))
                    .mt(rems(0.5))
                    .when(!self.cassette_expanded, |s| {
                        s.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(rems(0.5))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .truncate()
                                        .text_size(rems(0.8125))
                                        .child(self.render_now_playing_line(cx)),
                                )
                                .children(self.render_cassette(cx)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .mt(rems(0.3125))
                            .child(div().flex_1().min_w_0().child(self.slider(
                                "seek",
                                Slider::Seek,
                                seek_fraction,
                                self.seek_bounds.clone(),
                                cx,
                            )))
                            .child(
                                div()
                                    .ml(rems(0.5))
                                    .text_size(rems(0.78125))
                                    .opacity(0.8)
                                    .child(format!("{} / {}", fmt_time(shown_position), fmt_time(total))),
                            ),
                    ),
            )
            // transport + volume
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mt(rems(0.25))
                    .mb(rems(0.125))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(rems(0.25))
                            .child(self.transport_button("prev", icon_element(icon_path::PREV, 14., t.fg), 24., false, cx, |v| v.state.prev()))
                            .child(self.transport_button(
                                "play",
                                icon_element(if status == PlaybackStatus::Playing { icon_path::PAUSE } else { icon_path::PLAY }, 14., t.fg),
                                24.,
                                false,
                                cx,
                                |v| v.state.toggle_play_pause(),
                            ))
                            .child(self.transport_button("next", icon_element(icon_path::NEXT, 14., t.fg), 24., false, cx, |v| v.state.next()))
                            .child(self.transport_button("stop", icon_element(icon_path::STOP, 14., t.fg), 24., false, cx, |v| v.state.stop()))
                            .child(self.transport_button(
                                "repeat",
                                self.toggle_glyph(repeat_icon, repeat != RepeatMode::None),
                                24.,
                                repeat != RepeatMode::None,
                                cx,
                                |v| v.state.cycle_repeat(),
                            ))
                            .child(self.transport_button(
                                "shuffle",
                                self.toggle_glyph(icon_path::SHUFFLE, shuffle),
                                24.,
                                shuffle,
                                cx,
                                |v| v.state.toggle_shuffle(),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                    .gap(rems(0.25))
                    .child({
                        // The EQ button always uses the neutral icon colour, like the other transport buttons.
                        self.transport_button(
                            "eq",
                            icon_element(icon_path::EQ, 15., t.fg),
                            24.,
                            false,
                            cx,
                            |v| {
                                v.eq_open = !v.eq_open;
                                v.eq_preset_menu_open = false;
                            },
                        )
                    })
                    .child(self.transport_button(
                        "mute",
                                icon_element(if self.state.muted || self.state.volume <= 0.0 { icon_path::VOLUME_MUTE } else { icon_path::VOLUME }, 16., t.fg),
                                28.,
                                false,
                                cx,
                                |v| v.state.toggle_mute(),
                            ))
                            .child(div().w(rems(6.5)).child(self.slider(
                                "volume",
                                Slider::Volume,
                                if self.state.muted { 0.0 } else { self.state.volume },
                                self.volume_bounds.clone(),
                                cx,
                            ))),
                    ),
            )
            // non-blocking stem separation progress strip
            .when_some(self.state.separation_job.as_ref(), |s, job| {
                let pct = (job.progress().clamp(0.0, 1.0) * 100.0).round() as u32;
                let stage = format!("{} ({}) · {}", job.track_name, job.selection.label(), job.stage());
                let cancelling = job.is_cancelled();
                s.child(
                    div()
                        .mx(rems(0.1875))
                        .mt(rems(0.375))
                        .min_w_0()
                        .overflow_hidden()
                        .px(rems(0.5))
                        .py(rems(0.35))
                        .flex()
                        .flex_col()
                        .gap(rems(0.3))
                        .rounded(rems(0.25))
                        .border_1()
                        .border_color(t.subtle)
                        .bg(t.subtle.opacity(0.22))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(rems(0.5))
                                .text_size(rems(0.75))
                                .child(div().truncate().flex_1().min_w_0().child(stage))
                                .child(div().opacity(0.75).child(format!("{pct}%")))
                                .child(
                                    div()
                                        .id("sep-cancel")
                                        .px(rems(0.45))
                                        .py(rems(0.125))
                                        .rounded(rems(0.1875))
                                        .border_1()
                                        .border_color(t.subtle)
                                        .text_size(rems(0.6875))
                                        .hover(|s| s.bg(t.hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.state.cancel_separation();
                                                cx.notify();
                                            }),
                                        )
                                        .child(if cancelling { "Cancelling…" } else { "Cancel" }),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(rems(0.25))
                                .rounded_full()
                                .bg(t.subtle.opacity(0.55))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(job.progress().clamp(0.0, 1.0)))
                                        .rounded_full()
                                        .bg(t.accent),
                                ),
                        ),
                )
            })
            // status bar (hidden in the expanded cassette view; the window size stays the same and
            // the expanded cassette simply takes the freed vertical space)
            .when(!self.cassette_expanded, |s| s.child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .gap(rems(0.5))
                    .mx(rems(0.1875))
                    .mt(rems(0.375))
                    .min_w_0()
                    .overflow_hidden()
                    .pt(rems(0.25))
                    .border_t_1()
                    .border_color(t.subtle)
                    .text_size(rems(0.75))
                    .child(div().opacity(0.6).flex_shrink_0().child(self.state.folder_status()))
                    .child(
                        div()
                            .opacity(0.6)
                            .min_w_0()
                            .overflow_hidden()
                            .truncate()
                            .child(
                                self.state
                                    .notice()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| self.cached_current_file_info()),
                            ),
                    ),
            ))
            .when(self.eq_open && !self.settings_open, |s| s.child(self.render_eq_panel(cx)))
            .when(self.settings_open, |s| s.child(self.render_settings(cx)))
            .when(self.details.is_some(), |s| s.child(self.render_details(window, cx))),
            )
            .when_some(self.context_menu.as_ref(), |s, _| s.child(self.render_context_menu(window, cx)))
            .when(self.prompt.is_some(), |s| s.child(self.render_prompt(cx)))
            .child(self.scroll_drag_tracker(cx))
            .into_any_element()
    }
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        self.persist_window_session();
    }
}


/// Whether a left click on the expanded cassette/animation view returns to the track list:
/// only the second (or later) press of a double-click does; a single click does nothing.
fn expanded_cassette_exits_on_click(click_count: usize) -> bool {
    click_count >= 2
}

#[cfg(test)]
mod expanded_cassette_exit_tests {
    use super::expanded_cassette_exits_on_click;

    #[test]
    fn single_click_keeps_expanded_view_open() {
        assert!(!expanded_cassette_exits_on_click(0));
        assert!(!expanded_cassette_exits_on_click(1));
    }

    #[test]
    fn double_click_returns_to_track_list() {
        assert!(expanded_cassette_exits_on_click(2));
        assert!(expanded_cassette_exits_on_click(3));
    }
}