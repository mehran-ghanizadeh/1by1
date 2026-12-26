//! Win32 & WinRT integration: window/taskbar icon, taskbar progress (ITaskbarList3),
//! taskbar thumbnail toolbar (Prev / Play-Pause / Next), Windows SMTC media keys,
//! Explorer reveal, and Recycle Bin delete.

use super::{MediaCommand, MediaMetadata, MediaPlaybackState, TaskbarState, push_media_command};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Foundation::TypedEventHandler;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HGDIOBJ,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON,
    THB_TOOLTIP, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetClientRect, HICON, ICONINFO, IsIconic, PostMessageW,
    HWND_NOTOPMOST, HWND_TOPMOST, RegisterWindowMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos, WM_COMMAND, WM_NCDESTROY, WM_SIZE,
};
use windows::core::{HSTRING, PCWSTR, w};

type Hwnd = *mut c_void;

const WM_SETICON: u32 = 0x0080;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const IMAGE_ICON: u32 = 1;
const LR_DEFAULTCOLOR: u32 = 0;

// System metric indices.
const SM_CXICON: i32 = 11;
const SM_CYICON: i32 = 12;
const SM_CXSMICON: i32 = 49;
const SM_CYSMICON: i32 = 50;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> i32, lparam: isize) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
    fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn LoadImageW(inst: *mut c_void, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> *mut c_void;
    fn GetSystemMetrics(index: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHFileOperationW(op: *mut SHFileOpStructW) -> i32;
}

#[repr(C)]
struct SHFileOpStructW {
    hwnd: Hwnd,
    w_func: u32,
    p_from: *const u16,
    p_to: *const u16,
    f_flags: u16,
    f_any_operations_aborted: i32,
    h_name_mappings: *mut c_void,
    lpsz_progress_title: *const u16,
}

struct FindState {
    pid: u32,
    hwnd: Hwnd,
}

unsafe extern "system" fn enum_cb(hwnd: Hwnd, lparam: isize) -> i32 {
    let state = unsafe { &mut *(lparam as *mut FindState) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    const GW_OWNER: u32 = 4;
    if pid == state.pid && unsafe { IsWindowVisible(hwnd) } != 0 && unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
        state.hwnd = hwnd;
        return 0;
    }
    1
}

/// Visible, unowned top-level window of this process (null if not created yet).
pub fn main_window() -> Hwnd {
    let mut state = FindState { pid: unsafe { GetCurrentProcessId() }, hwnd: std::ptr::null_mut() };
    unsafe { EnumWindows(enum_cb, &mut state as *mut FindState as isize) };
    state.hwnd
}

/// Resource id of the icon embedded by build.rs.
const APP_ICON_ID: usize = 1;

/// True once the main window exists.
pub fn main_window_ready() -> bool {
    !main_window().is_null()
}

/// Colours the Windows 11 window border from the active app theme (COLORREF 0x00BBGGRR).
/// Also sets immersive dark mode so the caption area matches. Silently ignored before Windows 11.
pub fn set_window_border_color(r: u8, g: u8, b: u8, dark: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    let hwnd = main_window();
    if hwnd.is_null() {
        return;
    }
    let hwnd = HWND(hwnd);
    let dark_flag: i32 = if dark { 1 } else { 0 };
    let color: u32 = ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_flag as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Sets the title-bar and taskbar icons from the icon embedded in the exe.
pub fn set_window_icon() {
    let hwnd = main_window();
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let name = APP_ICON_ID as *const u16; // MAKEINTRESOURCE
        let big = LoadImageW(inst, name, IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR);
        let small =
            LoadImageW(inst, name, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR);
        if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as isize);
        }
        if !small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as isize);
        }
    }
}

// ---------------------------------------------------------------- taskbar progress & thumbnail toolbar

const THUMB_ID_PREV: u32 = 1001;
const THUMB_ID_PLAY_PAUSE: u32 = 1002;
const THUMB_ID_NEXT: u32 = 1003;
const SUBCLASS_ID: usize = 0x1B71;

// ---------------------------------------------------------------- swap chain resync after restore
//
// GPUI 0.3 (gpui_platform_windows events.rs, handle_size_msg) does not resize the DirectX
// swap chain on the first WM_SIZE after the window was minimized: it assumes the restored
// size equals the pre-minimize size. When the restored client size differs (snap/maximize
// from the taskbar, DPI or display change while minimized, ...), GPUI lays out at the new
// size but the composition swap chain keeps the old width/height, so the right (and/or
// bottom) strip of the window is not painted and shows whatever is behind the window.
// A second WM_SIZE carrying the real client size is an ordinary resize for GPUI, so it
// resizes the swap chain to match. Posted (not sent) so it runs after the restore settles.

const SIZE_MINIMIZED: usize = 1;
/// Private message: re-deliver the current client size to GPUI as a normal WM_SIZE.
const WM_APP_RESYNC_SWAPCHAIN: u32 = 0x8000 + 0x1B71;

static WAS_MINIMIZED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// ---------------------------------------------------------------- always on top (pin to top)

/// Desired "always on top" state (titlebar pin toggle). Kept so it can be re-applied after
/// the window is restored from minimized and once the HWND exists at startup.
static ALWAYS_ON_TOP: AtomicBool = AtomicBool::new(false);

/// Applies the stored always-on-top state to the main window.
/// Never touches a minimized window, so minimizing stays completely normal.
fn apply_always_on_top(hwnd: HWND) {
    unsafe {
        if hwnd.0.is_null() || IsIconic(hwnd).as_bool() {
            return;
        }
        let after = if ALWAYS_ON_TOP.load(Ordering::Relaxed) { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Pins the main window above other windows (or releases it). The requested state is
/// remembered even if the window does not exist yet, and applied as soon as it does.
pub fn set_always_on_top(enabled: bool) {
    ALWAYS_ON_TOP.store(enabled, Ordering::Relaxed);
    apply_always_on_top(HWND(main_window()));
}

/// Tracks WM_SIZE transitions. Returns true when this WM_SIZE is the first non-minimized
/// size message after a minimize, i.e. when GPUI may have skipped the swap-chain resize.
fn note_size_message(was_minimized: &mut bool, size_kind: usize) -> bool {
    if size_kind == SIZE_MINIMIZED {
        *was_minimized = true;
        return false;
    }
    if *was_minimized {
        *was_minimized = false;
        return true;
    }
    false
}

/// lparam of WM_SIZE: client width in the low word, client height in the high word.
fn size_lparam(width: i32, height: i32) -> isize {
    (((height as u32 & 0xFFFF) << 16) | (width as u32 & 0xFFFF)) as isize
}

fn resync_swapchain_to_client(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return;
        }
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return;
        }
        // SIZE_RESTORED (0): GPUI treats it as a normal resize and calls renderer.resize,
        // which is a no-op when the swap chain already has this size.
        SendMessageW(hwnd.0, WM_SIZE, 0, size_lparam(width, height));
    }
}

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

struct ThumbIcons {
    prev: HICON,
    play: HICON,
    pause: HICON,
    next: HICON,
}

impl ThumbIcons {
    fn create() -> Option<Self> {
        let prev = create_rgba_hicon(&render_prev_glyph())?;
        let play = create_rgba_hicon(&render_play_glyph())?;
        let pause = create_rgba_hicon(&render_pause_glyph())?;
        let next = create_rgba_hicon(&render_next_glyph())?;
        Some(Self { prev, play, pause, next })
    }

    fn destroy(&mut self) {
        unsafe {
            for h in [self.prev, self.play, self.pause, self.next] {
                if !h.is_invalid() {
                    let _ = DestroyIcon(h);
                }
            }
        }
        self.prev = HICON::default();
        self.play = HICON::default();
        self.pause = HICON::default();
        self.next = HICON::default();
    }
}

struct Taskbar {
    list: Option<ITaskbarList3>,
    tried: bool,
    last: Option<(TaskbarState, u64)>,
    hwnd: Hwnd,
    icons: Option<ThumbIcons>,
    thumb_added: bool,
    subclass_installed: bool,
    last_playing: Option<bool>,
}
// Only touched from the UI thread (and cleanup on WM_NCDESTROY on the UI thread).
unsafe impl Send for Taskbar {}

static TASKBAR: Mutex<Taskbar> = Mutex::new(Taskbar {
    list: None,
    tried: false,
    last: None,
    hwnd: std::ptr::null_mut(),
    icons: None,
    thumb_added: false,
    subclass_installed: false,
    last_playing: None,
});

fn ensure_taskbar_list(tb: &mut Taskbar) -> Option<ITaskbarList3> {
    if tb.list.is_some() {
        return tb.list.clone();
    }
    if tb.tried {
        return None;
    }
    tb.tried = true;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(list) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
            let _ = list.HrInit();
            tb.list = Some(list);
        }
    }
    tb.list.clone()
}

fn fill_tooltip(dst: &mut [u16; 260], text: &str) {
    dst.fill(0);
    for (i, u) in text.encode_utf16().take(259).enumerate() {
        dst[i] = u;
    }
}

fn make_thumb_button(id: u32, icon: HICON, tooltip: &str) -> THUMBBUTTON {
    let mut tip = [0u16; 260];
    fill_tooltip(&mut tip, tooltip);
    THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        iBitmap: 0,
        hIcon: icon,
        szTip: tip,
        dwFlags: THBF_ENABLED,
    }
}

fn add_or_update_thumb_buttons(tb: &mut Taskbar, playing: bool, force_add: bool) {
    if tb.hwnd.is_null() {
        tb.hwnd = main_window();
    }
    let hwnd = tb.hwnd;
    if hwnd.is_null() {
        return;
    }
    let Some(list) = ensure_taskbar_list(tb) else { return };
    if tb.icons.is_none() {
        tb.icons = ThumbIcons::create();
    }
    let Some(icons) = tb.icons.as_ref() else { return };

    let play_icon = if playing { icons.pause } else { icons.play };
    let play_tip = if playing { "Pause" } else { "Play" };
    let buttons = [
        make_thumb_button(THUMB_ID_PREV, icons.prev, "Previous"),
        make_thumb_button(THUMB_ID_PLAY_PAUSE, play_icon, play_tip),
        make_thumb_button(THUMB_ID_NEXT, icons.next, "Next"),
    ];
    let win_hwnd = HWND(hwnd);
    unsafe {
        if force_add || !tb.thumb_added {
            if list.ThumbBarAddButtons(win_hwnd, &buttons).is_ok() {
                tb.thumb_added = true;
                tb.last_playing = Some(playing);
            }
        } else if tb.last_playing != Some(playing) {
            let single = [buttons[1]];
            if list.ThumbBarUpdateButtons(win_hwnd, &single).is_ok() {
                tb.last_playing = Some(playing);
            }
        }
    }
}

unsafe extern "system" fn taskbar_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    _ref_data: usize,
) -> LRESULT {
    let created_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if msg == WM_SIZE {
        let mut was = WAS_MINIMIZED.load(Ordering::Relaxed);
        let resync = note_size_message(&mut was, wparam.0);
        WAS_MINIMIZED.store(was, Ordering::Relaxed);
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if resync {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_RESYNC_SWAPCHAIN, WPARAM(0), LPARAM(0));
            }
            // Restored from minimized: make sure a pinned window is still topmost.
            if wparam.0 != SIZE_MINIMIZED && ALWAYS_ON_TOP.load(Ordering::Relaxed) {
                apply_always_on_top(hwnd);
            }
        }
        return result;
    } else if msg == WM_APP_RESYNC_SWAPCHAIN {
        resync_swapchain_to_client(hwnd);
        if ALWAYS_ON_TOP.load(Ordering::Relaxed) {
            apply_always_on_top(hwnd);
        }
        return LRESULT(0);
    } else if msg == WM_COMMAND {
        let hi = ((wparam.0 >> 16) & 0xFFFF) as u32;
        let lo = (wparam.0 & 0xFFFF) as u32;
        if hi == THBN_CLICKED {
            match lo {
                THUMB_ID_PREV => push_media_command(MediaCommand::Previous),
                THUMB_ID_PLAY_PAUSE => push_media_command(MediaCommand::TogglePlayPause),
                THUMB_ID_NEXT => push_media_command(MediaCommand::Next),
                _ => {}
            }
            return LRESULT(0);
        }
    } else if created_msg != 0 && msg == created_msg {
        if let Ok(mut tb) = TASKBAR.lock() {
            tb.hwnd = hwnd.0;
            tb.thumb_added = false;
            tb.last = None;
            let playing = tb.last_playing.unwrap_or(false);
            add_or_update_thumb_buttons(&mut tb, playing, true);
        }
    } else if msg == WM_NCDESTROY {
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(taskbar_subclass_proc), uid);
        }
        if let Ok(mut tb) = TASKBAR.lock() {
            if let Some(mut icons) = tb.icons.take() {
                icons.destroy();
            }
            tb.subclass_installed = false;
            tb.thumb_added = false;
            tb.list = None;
            tb.hwnd = std::ptr::null_mut();
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Shows playback progress on the taskbar button: green while playing, yellow while paused,
/// cleared when stopped or disabled. "fraction" is 0..=1.
pub fn set_taskbar_progress(state: TaskbarState, fraction: f32) {
    let Ok(mut tb) = TASKBAR.lock() else { return };
    let value = (fraction.clamp(0.0, 1.0) * 1000.0).round() as u64;
    let key = (state, if state == TaskbarState::None { 0 } else { value });
    if tb.last == Some(key) {
        return;
    }
    if tb.hwnd.is_null() {
        tb.hwnd = main_window();
    }
    let hwnd = tb.hwnd;
    if hwnd.is_null() {
        return;
    }
    let Some(list) = ensure_taskbar_list(&mut tb) else {
        tb.last = Some(key);
        return;
    };
    let win_hwnd = HWND(hwnd);
    unsafe {
        use windows::Win32::UI::Shell::{TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED};
        match state {
            TaskbarState::None => {
                let _ = list.SetProgressState(win_hwnd, TBPF_NOPROGRESS);
            }
            TaskbarState::Normal | TaskbarState::Paused => {
                let _ = list.SetProgressState(
                    win_hwnd,
                    if state == TaskbarState::Paused { TBPF_PAUSED } else { TBPF_NORMAL },
                );
                let _ = list.SetProgressValue(win_hwnd, value, 1000);
            }
        }
    }
    tb.last = Some(key);
}

// ---------------------------------------------------------------- programmatic 16x16 HICONs

/// Converts a 16x16 premultiplied-alpha BGRA buffer into a Win32 HICON.
fn create_rgba_hicon(rgba: &[u8; 16 * 16 * 4]) -> Option<HICON> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 16,
            biHeight: -16, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color_bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, 16 * 16 * 4);
        for px in 0..(16 * 16) {
            let i = px * 4;
            let (r, g, b, a) = (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]);
            // DIB expects BGRA
            dst[i] = b;
            dst[i + 1] = g;
            dst[i + 2] = r;
            dst[i + 3] = a;
        }
        let mask_bmp = CreateBitmap(16, 16, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        icon
    }
}

fn set_px(buf: &mut [u8; 16 * 16 * 4], x: usize, y: usize, alpha: u8) {
    if x < 16 && y < 16 {
        let i = (y * 16 + x) * 4;
        buf[i] = 245;
        buf[i + 1] = 245;
        buf[i + 2] = 245;
        buf[i + 3] = alpha;
    }
}

fn fill_rect(buf: &mut [u8; 16 * 16 * 4], x0: usize, y0: usize, x1: usize, y1: usize) {
    for y in y0..y1 {
        for x in x0..x1 {
            set_px(buf, x, y, 255);
        }
    }
}

fn render_play_glyph() -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    // Crisp right-pointing triangle centered in 16x16: x in 4..13, y in 2..14
    for y in 2..14 {
        let dy = ((y as f32) - 7.5).abs();
        let width = (9.0 * (1.0 - dy / 6.0)).max(0.0);
        let max_x = 4.0 + width;
        for x in 4..14 {
            let cov = (max_x - (x as f32)).clamp(0.0, 1.0);
            if cov > 0.05 {
                set_px(&mut b, x, y, (cov * 255.0).round() as u8);
            }
        }
    }
    b
}

fn render_pause_glyph() -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    fill_rect(&mut b, 3, 2, 7, 14);
    fill_rect(&mut b, 9, 2, 13, 14);
    b
}

fn render_prev_glyph() -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    // Left vertical bar
    fill_rect(&mut b, 2, 3, 4, 13);
    // Left-pointing triangle: tip at x=5, base at x=13, y in 3..13
    for y in 3..13 {
        let dy = ((y as f32) - 7.5).abs();
        let width = (8.0 * (1.0 - dy / 5.0)).max(0.0);
        let min_x = 13.0 - width;
        for x in 5..14 {
            let cov = ((x as f32) + 1.0 - min_x).clamp(0.0, 1.0);
            if cov > 0.05 {
                set_px(&mut b, x, y, (cov * 255.0).round() as u8);
            }
        }
    }
    b
}

fn render_next_glyph() -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    // Right-pointing triangle: base at x=2, tip at x=10, y in 3..13
    for y in 3..13 {
        let dy = ((y as f32) - 7.5).abs();
        let width = (8.0 * (1.0 - dy / 5.0)).max(0.0);
        let max_x = 2.0 + width;
        for x in 2..11 {
            let cov = (max_x - (x as f32)).clamp(0.0, 1.0);
            if cov > 0.05 {
                set_px(&mut b, x, y, (cov * 255.0).round() as u8);
            }
        }
    }
    // Right vertical bar
    fill_rect(&mut b, 12, 3, 14, 13);
    b
}

// ---------------------------------------------------------------- Windows SMTC

struct SmtcState {
    controls: Option<SystemMediaTransportControls>,
    tried: bool,
    last_meta: Option<MediaMetadata>,
}
unsafe impl Send for SmtcState {}

static SMTC: Mutex<SmtcState> = Mutex::new(SmtcState {
    controls: None,
    tried: false,
    last_meta: None,
});

fn init_smtc_for_hwnd(hwnd: HWND) {
    let Ok(mut smtc) = SMTC.lock() else { return };
    if smtc.tried {
        return;
    }
    smtc.tried = true;

    let init = || -> windows::core::Result<SystemMediaTransportControls> {
        let interop: ISystemMediaTransportControlsInterop =
            windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;

        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(|_, args| {
            if let Some(args) = args.as_ref() {
                if let Ok(btn) = args.Button() {
                    match btn {
                        SystemMediaTransportControlsButton::Play => push_media_command(MediaCommand::Play),
                        SystemMediaTransportControlsButton::Pause => push_media_command(MediaCommand::Pause),
                        SystemMediaTransportControlsButton::Stop => push_media_command(MediaCommand::Stop),
                        SystemMediaTransportControlsButton::Next => push_media_command(MediaCommand::Next),
                        SystemMediaTransportControlsButton::Previous => push_media_command(MediaCommand::Previous),
                        _ => {}
                    }
                }
            }
            Ok(())
        });
        let _ = controls.ButtonPressed(&handler)?;
        Ok(controls)
    };

    if let Ok(controls) = init() {
        smtc.controls = Some(controls);
    }
}

/// Initializes Windows SMTC + Taskbar Thumbnail Toolbar + HWND subclass once the main window exists.
/// Safe to call repeatedly; silently does nothing if the window is not ready or an API is unavailable.
pub fn init_media_controls() {
    let hwnd = main_window();
    if hwnd.is_null() {
        return;
    }
    let win_hwnd = HWND(hwnd);

    // 1. Register TaskbarButtonCreated + install window subclass + add thumbnail toolbar buttons.
    if TASKBAR_CREATED_MSG.load(Ordering::Relaxed) == 0 {
        let msg = unsafe { RegisterWindowMessageW(PCWSTR(w!("TaskbarButtonCreated").as_ptr())) };
        TASKBAR_CREATED_MSG.store(msg, Ordering::Relaxed);
    }
    if let Ok(mut tb) = TASKBAR.lock() {
        tb.hwnd = hwnd;
        if !tb.subclass_installed {
            let ok = unsafe { SetWindowSubclass(win_hwnd, Some(taskbar_subclass_proc), SUBCLASS_ID, 0) };
            tb.subclass_installed = ok.as_bool();
        }
        if !tb.thumb_added {
            add_or_update_thumb_buttons(&mut tb, false, true);
        }
    }

    // 2. Initialize Windows SMTC.
    init_smtc_for_hwnd(win_hwnd);

    // 3. Apply a saved "always on top" state requested before the HWND existed.
    if ALWAYS_ON_TOP.load(Ordering::Relaxed) {
        apply_always_on_top(win_hwnd);
    }
}

/// Syncs track metadata and playback status to Windows SMTC and the Taskbar Thumbnail Toolbar.
pub fn update_media_controls(meta: &MediaMetadata) {
    let playing = meta.status == MediaPlaybackState::Playing;

    // Update Thumbnail Toolbar Play/Pause icon & tooltip when playback state changes.
    if let Ok(mut tb) = TASKBAR.lock() {
        if tb.thumb_added && tb.last_playing != Some(playing) {
            add_or_update_thumb_buttons(&mut tb, playing, false);
        }
    }

    // Update SMTC PlaybackStatus & DisplayUpdater when metadata or status changes.
    let Ok(mut smtc) = SMTC.lock() else { return };
    if smtc.last_meta.as_ref() == Some(meta) {
        return;
    }
    let Some(controls) = smtc.controls.as_ref() else {
        smtc.last_meta = Some(meta.clone());
        return;
    };

    let status = match meta.status {
        MediaPlaybackState::Playing => MediaPlaybackStatus::Playing,
        MediaPlaybackState::Paused => MediaPlaybackStatus::Paused,
        MediaPlaybackState::Stopped => MediaPlaybackStatus::Stopped,
    };
    let _ = controls.SetPlaybackStatus(status);
    if let Ok(updater) = controls.DisplayUpdater() {
        if meta.status == MediaPlaybackState::Stopped {
            let _ = updater.ClearAll();
            let _ = updater.Update();
        } else {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(props) = updater.MusicProperties() {
                let _ = props.SetTitle(&HSTRING::from(&meta.title));
                let _ = props.SetArtist(&HSTRING::from(&meta.subtitle));
            }
            let _ = updater.Update();
        }
    }
    smtc.last_meta = Some(meta.clone());
}

// ---------------------------------------------------------------- file operations

/// Opens Explorer with the file selected (DesktopFileOperations.OpenContainingFolder).
pub fn open_containing_folder(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("there is no file to show".into());
    }
    let mut cmd = std::process::Command::new("explorer.exe");
    if path.exists() {
        cmd.raw_arg(format!("/select,\"{}\"", path.display()));
    } else {
        let dir = path.parent().unwrap_or(Path::new(""));
        cmd.raw_arg(format!("\"{}\"", dir.display()));
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub const DELETE_IS_RECOVERABLE: bool = true;

const FO_DELETE: u32 = 0x0003;
const FOF_NOCONFIRMATION: u16 = 0x0010;
const FOF_ALLOWUNDO: u16 = 0x0040;
const FOF_NOERRORUI: u16 = 0x0400;
const FOF_WANTNUKEWARNING: u16 = 0x4000;

/// Moves a file to the Recycle Bin. If the bin cannot take it, Windows shows its own
/// permanent-delete warning (FOF_WANTNUKEWARNING).
pub fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("there is no file to delete".into());
    }
    if !path.is_file() {
        return Err("the file is no longer there".into());
    }
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0);
    let mut op = SHFileOpStructW {
        hwnd: main_window(),
        w_func: FO_DELETE,
        p_from: from.as_ptr(),
        p_to: std::ptr::null(),
        f_flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_WANTNUKEWARNING,
        f_any_operations_aborted: 0,
        h_name_mappings: std::ptr::null_mut(),
        lpsz_progress_title: std::ptr::null(),
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        return Err(format!("Windows refused to recycle it (shell error 0x{rc:X})"));
    }
    if op.f_any_operations_aborted != 0 {
        return Err("cancelled".into());
    }
    if path.exists() {
        return Err("the file is still there".into());
    }
    Ok(())
}

#[cfg(test)]
mod restore_resync_tests {
    use super::{note_size_message, size_lparam};

    const SIZE_RESTORED: usize = 0;
    const SIZE_MINIMIZED: usize = 1;
    const SIZE_MAXIMIZED: usize = 2;

    #[test]
    fn restore_after_minimize_requests_resync() {
        let mut was = false;
        assert!(!note_size_message(&mut was, SIZE_MINIMIZED));
        assert!(was);
        assert!(note_size_message(&mut was, SIZE_RESTORED));
        assert!(!was);
    }

    #[test]
    fn maximize_from_minimized_requests_resync() {
        let mut was = false;
        assert!(!note_size_message(&mut was, SIZE_MINIMIZED));
        assert!(note_size_message(&mut was, SIZE_MAXIMIZED));
    }

    #[test]
    fn repeated_minimize_still_resyncs_once_on_restore() {
        let mut was = false;
        assert!(!note_size_message(&mut was, SIZE_MINIMIZED));
        assert!(!note_size_message(&mut was, SIZE_MINIMIZED));
        assert!(note_size_message(&mut was, SIZE_RESTORED));
        // Later ordinary resizes are left alone.
        assert!(!note_size_message(&mut was, SIZE_RESTORED));
        assert!(!note_size_message(&mut was, SIZE_MAXIMIZED));
    }

    #[test]
    fn ordinary_resize_does_not_request_resync() {
        let mut was = false;
        assert!(!note_size_message(&mut was, SIZE_RESTORED));
        assert!(!note_size_message(&mut was, SIZE_MAXIMIZED));
    }

    #[test]
    fn size_lparam_packs_client_width_and_height() {
        assert_eq!(size_lparam(483, 580), ((580 << 16) | 483) as isize);
        assert_eq!(size_lparam(0x1234, 0x0ABC), ((0x0ABC << 16) | 0x1234) as isize);
    }
}