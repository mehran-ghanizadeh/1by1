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
    fn SetCapture(hwnd: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn GetDoubleClickTime() -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetTickCount64() -> u64;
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
        let topmost = FLOATING_MODE.load(Ordering::Relaxed) || ALWAYS_ON_TOP.load(Ordering::Relaxed); let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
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
    if let Some(res) = handle_floating_subclass_msg(hwnd, msg, wparam, lparam) {
        return res;
    }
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
// ---------------------------------------------------------------- frameless floating cassette window

const WM_NCCALCSIZE: u32 = 0x0083;
const WM_NCHITTEST: u32 = 0x0084;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const SM_CXDOUBLECLK: i32 = 36;
const SM_CYDOUBLECLK: i32 = 37;
/// Minimum cursor movement in physical pixels before a press on the floating cassette becomes
/// a window drag rather than a click.
const FLOATING_DRAG_THRESHOLD_PX: i32 = 4;

const HTCLIENT: isize = 1;
const HTLEFT: isize = 10;
const HTRIGHT: isize = 11;
const HTTOP: isize = 12;
const HTTOPLEFT: isize = 13;
const HTTOPRIGHT: isize = 14;
const HTBOTTOM: isize = 15;
const HTBOTTOMLEFT: isize = 16;
const HTBOTTOMRIGHT: isize = 17;

/// Lock-free flag read on every Win32 message in taskbar_subclass_proc.
static FLOATING_MODE: AtomicBool = AtomicBool::new(false);
/// Set by the Win32 subclass when the user double-clicks on the floating cassette body.
static FLOATING_EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn has_floating_exit_request() -> bool {
    FLOATING_EXIT_REQUESTED.load(Ordering::Acquire)
}

pub fn take_floating_exit_request() -> bool {
    FLOATING_EXIT_REQUESTED.swap(false, Ordering::AcqRel)
}

#[derive(Clone, Copy)]
struct FloatingResizeDrag {
    edge: isize,
    start_x: i32,
    start_y: i32,
    start_rect: RECT,
    min_w: i32,
    max_w: i32,
    aspect: f64,
}

#[derive(Clone, Copy)]
struct FloatingMoveDrag {
    start_x: i32,
    start_y: i32,
    start_rect: RECT,
    moved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FloatingClickRecord {
    at_ms: u64,
    x: i32,
    y: i32,
}

fn is_floating_double_click(
    prev: Option<FloatingClickRecord>,
    now_ms: u64,
    x: i32,
    y: i32,
    max_dt_ms: u64,
    max_dx: i32,
    max_dy: i32,
) -> bool {
    let Some(p) = prev else { return false };
    now_ms.saturating_sub(p.at_ms) <= max_dt_ms
        && (x - p.x).abs() <= max_dx
        && (y - p.y).abs() <= max_dy
}

fn request_floating_exit(hwnd: HWND) {
    FLOATING_EXIT_REQUESTED.store(true, Ordering::Release);
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), None, false);
    }
}

struct FloatingWindowState {
    saved_normal_style: isize,
    saved_normal_rect: RECT,
    saved_normal_maximized: bool,
    last_floating_rect: Option<RECT>,
    aspect_ratio: f64,
    min_logical_w: i32,
    max_logical_w: i32,
    resize_drag: Option<FloatingResizeDrag>,
    move_drag: Option<FloatingMoveDrag>,
    last_body_click: Option<FloatingClickRecord>,
}

static FLOATING_STATE: Mutex<FloatingWindowState> = Mutex::new(FloatingWindowState {
    saved_normal_style: 0,
    saved_normal_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
    saved_normal_maximized: false,
    last_floating_rect: None,
    aspect_ratio: 1090.0 / 748.0,
    min_logical_w: 310,
    max_logical_w: 1200,
    resize_drag: None,
    move_drag: None,
    last_body_click: None,
});

fn ensure_window_subclass(hwnd: HWND) {
    if let Ok(mut tb) = TASKBAR.lock() {
        if tb.hwnd.is_null() {
            tb.hwnd = hwnd.0;
        }
        if !tb.subclass_installed {
            let installed = unsafe { SetWindowSubclass(hwnd, Some(taskbar_subclass_proc), SUBCLASS_ID, 0).as_bool() };
            if installed {
                tb.subclass_installed = true;
            }
        }
    }
}

fn window_dpi_scale(hwnd: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd.0) };
    if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 }
}

fn monitor_work_area(hwnd: HWND) -> Option<RECT> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return None;
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            Some(info.rcWork)
        } else {
            None
        }
    }
}

fn clamp_rect_to_work_area(mut r: RECT, work: RECT) -> RECT {
    let w = (r.right - r.left).max(1);
    let h = (r.bottom - r.top).max(1);
    if r.left < work.left {
        r.left = work.left;
        r.right = r.left + w;
    }
    if r.top < work.top {
        r.top = work.top;
        r.bottom = r.top + h;
    }
    if r.right > work.right {
        r.right = work.right;
        r.left = (r.right - w).max(work.left);
    }
    if r.bottom > work.bottom {
        r.bottom = work.bottom;
        r.top = (r.bottom - h).max(work.top);
    }
    r
}

/// Hit-tests window-relative coordinates against a thin invisible resize rim along the outer
/// edge of the cassette silhouette, keeping almost the entire cassette body as HTCLIENT (draggable).
fn floating_hit_test(rx: i32, ry: i32, win_w: i32, win_h: i32, dpi_scale: f64) -> isize {
    if win_w <= 0 || win_h <= 0 {
        return HTCLIENT;
    }
    let pad_x = (win_w as f64) * (56.0 / 1090.0);
    let pad_y = (win_h as f64) * (56.0 / 748.0);
    let rim_in = (5.0 * dpi_scale).clamp(4.0, 8.0);
    let mx = (pad_x + rim_in).round() as i32;
    let my = (pad_y + rim_in).round() as i32;
    let left = rx < mx;
    let right = rx >= win_w - mx;
    let top = ry < my;
    let bottom = ry >= win_h - my;
    match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

/// Computes the new top-left position during a floating cassette move drag.
fn compute_move_position(start: RECT, dx: i32, dy: i32) -> (i32, i32) {
    (start.left + dx, start.top + dy)
}

/// Returns true when a client-pixel point in the floating cassette window falls on an interactive
/// control (the track seek slider or the 6-button transport bar) and must pass through to GPUI
/// instead of starting a Win32 window drag.
fn floating_point_is_interactive(cx: i32, cy: i32, client_w: i32, client_h: i32) -> bool {
    if client_w <= 0 || client_h <= 0 {
        return false;
    }
    let fitted = crate::ui::cassette::floating_cassette_rect(client_w as f32, client_h as f32);
    let seek = crate::ui::cassette::floating_seek_rect(fitted);
    let transport = crate::ui::cassette::floating_transport_rect(fitted);
    let x = cx as f32;
    let y = cy as f32;
    let in_rect = |r: crate::ui::cassette::Rect, pad: f32| {
        let rx = fitted.x + r.x;
        let ry = fitted.y + r.y;
        x >= rx - pad && x <= rx + r.w + pad && y >= ry - pad && y <= ry + r.h + pad
    };
    in_rect(seek, 4.0) || in_rect(transport, 2.0)
}

/// Computes the floating cassette window rectangle when entering floating mode from current_rect:
/// preserves the current window's position and width (clamped to [min_w, max_w] and monitor work
/// area) with height locked to the cassette aspect ratio.
fn compute_floating_entry_rect(
    current_rect: RECT,
    aspect: f64,
    min_w: i32,
    max_w: i32,
    work: Option<RECT>,
) -> RECT {
    let cur_w = (current_rect.right - current_rect.left).max(1);
    let mut max_w_eff = max_w.max(min_w);
    if let Some(w) = work {
        let max_by_mon_w = (((w.right - w.left) as f64) * 0.92).round() as i32;
        let max_by_mon_h = ((((w.bottom - w.top) as f64) * 0.92) * aspect).round() as i32;
        max_w_eff = max_w_eff.min(max_by_mon_w).min(max_by_mon_h).max(min_w);
    }
    let target_w = cur_w.clamp(min_w, max_w_eff);
    let target_h = ((target_w as f64) / aspect).round().max(1.0) as i32;
    let r = RECT {
        left: current_rect.left,
        top: current_rect.top,
        right: current_rect.left + target_w,
        bottom: current_rect.top + target_h,
    };
    if let Some(w) = work { clamp_rect_to_work_area(r, w) } else { r }
}

/// Computes the restored normal window rectangle when exiting floating cassette mode:
/// respects the floating window's current position and width (clamped to normal min width and
/// monitor work area), adding room for the titlebar and playback controls so the expanded cassette
/// stays right in place without jumping back to an older location.
fn compute_floating_exit_rect(floating_rect: RECT, dpi_scale: f64, work: Option<RECT>) -> RECT {
    let min_w = (380.0 * dpi_scale).round() as i32;
    let min_h = (320.0 * dpi_scale).round() as i32;
    let chrome_h = (130.0 * dpi_scale).round() as i32;
    let cur_w = (floating_rect.right - floating_rect.left).max(1);
    let cur_h = (floating_rect.bottom - floating_rect.top).max(1);
    let mut target_w = cur_w.max(min_w);
    let mut target_h = (cur_h + chrome_h).max(min_h);
    if let Some(w) = work {
        let mon_w = (w.right - w.left).max(min_w);
        let mon_h = (w.bottom - w.top).max(min_h);
        target_w = target_w.min(mon_w);
        target_h = target_h.min(mon_h);
    }
    let r = RECT {
        left: floating_rect.left,
        top: floating_rect.top,
        right: floating_rect.left + target_w,
        bottom: floating_rect.top + target_h,
    };
    if let Some(w) = work { clamp_rect_to_work_area(r, w) } else { r }
}

/// Computes the new aspect-ratio-locked window rectangle while dragging any edge or corner.
fn compute_aspect_resize_rect(
    edge: isize,
    start: RECT,
    dx: i32,
    dy: i32,
    aspect: f64,
    min_w: i32,
    max_w: i32,
) -> RECT {
    let start_w = (start.right - start.left).max(1);
    let start_h = (start.bottom - start.top).max(1);
    let max_w = max_w.max(min_w);
    let clamp_w = |w: f64| (w.round() as i32).clamp(min_w, max_w);
    let height_for = |w: i32| ((w as f64) / aspect).round().max(1.0) as i32;

    let pick_corner_w = |wx: f64, wy: f64| -> i32 {
        if (wx - start_w as f64).abs() >= (wy - start_w as f64).abs() {
            clamp_w(wx)
        } else {
            clamp_w(wy)
        }
    };

    match edge {
        HTRIGHT => {
            let w = clamp_w((start_w + dx) as f64);
            let h = height_for(w);
            RECT { left: start.left, top: start.top, right: start.left + w, bottom: start.top + h }
        }
        HTLEFT => {
            let w = clamp_w((start_w - dx) as f64);
            let h = height_for(w);
            RECT { left: start.right - w, top: start.top, right: start.right, bottom: start.top + h }
        }
        HTBOTTOM => {
            let w = clamp_w(((start_h + dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.left, top: start.top, right: start.left + w, bottom: start.top + h }
        }
        HTTOP => {
            let w = clamp_w(((start_h - dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.left, top: start.bottom - h, right: start.left + w, bottom: start.bottom }
        }
        HTBOTTOMRIGHT => {
            let w = pick_corner_w((start_w + dx) as f64, ((start_h + dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.left, top: start.top, right: start.left + w, bottom: start.top + h }
        }
        HTBOTTOMLEFT => {
            let w = pick_corner_w((start_w - dx) as f64, ((start_h + dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.right - w, top: start.top, right: start.right, bottom: start.top + h }
        }
        HTTOPRIGHT => {
            let w = pick_corner_w((start_w + dx) as f64, ((start_h - dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.left, top: start.bottom - h, right: start.left + w, bottom: start.bottom }
        }
        HTTOPLEFT => {
            let w = pick_corner_w((start_w - dx) as f64, ((start_h - dy) as f64) * aspect);
            let h = height_for(w);
            RECT { left: start.right - w, top: start.bottom - h, right: start.right, bottom: start.bottom }
        }
        _ => start,
    }
}

fn handle_floating_subclass_msg(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !FLOATING_MODE.load(Ordering::Acquire) {
        return None;
    }
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, MINMAXINFO};

    match msg {
        WM_NCCALCSIZE => Some(LRESULT(0)),
        WM_GETMINMAXINFO => {
            if lparam.0 != 0 {
                if let Ok(st) = FLOATING_STATE.lock() {
                    let scale = window_dpi_scale(hwnd);
                    let min_w = ((st.min_logical_w as f64) * scale).round() as i32;
                    let min_h = ((min_w as f64) / st.aspect_ratio).round() as i32;
                    unsafe {
                        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                        mmi.ptMinTrackSize.x = min_w;
                        mmi.ptMinTrackSize.y = min_h;
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_NCHITTEST => {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let scale = window_dpi_scale(hwnd);
                let hit = floating_hit_test(sx - rect.left, sy - rect.top, rect.right - rect.left, rect.bottom - rect.top, scale);
                return Some(LRESULT(hit));
            }
            Some(LRESULT(HTCLIENT))
        }
        WM_LBUTTONDBLCLK => {
            let cx = (lparam.0 & 0xFFFF) as i16 as i32;
            let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut crect = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut crect) }.is_ok() {
                let cw = crect.right - crect.left;
                let ch = crect.bottom - crect.top;
                if floating_point_is_interactive(cx, cy, cw, ch) {
                    if let Ok(mut st) = FLOATING_STATE.lock() {
                        st.last_body_click = None;
                    }
                    return None;
                }
            }
            if let Ok(mut st) = FLOATING_STATE.lock() {
                st.move_drag = None;
                st.resize_drag = None;
                st.last_body_click = None;
            }
            request_floating_exit(hwnd);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let cx = (lparam.0 & 0xFFFF) as i16 as i32;
            let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut crect = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut crect) }.is_ok() {
                let cw = crect.right - crect.left;
                let ch = crect.bottom - crect.top;
                if floating_point_is_interactive(cx, cy, cw, ch) {
                    if let Ok(mut st) = FLOATING_STATE.lock() {
                        st.last_body_click = None;
                    }
                    // Pass clicks on the seek slider or 6 transport buttons straight to GPUI.
                    return None;
                }
            }
            let mut pt = POINT::default();
            let mut rect = RECT::default();
            if unsafe { GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rect).is_ok() } {
                if let Ok(mut st) = FLOATING_STATE.lock() {
                    st.resize_drag = None;
                    st.move_drag = Some(FloatingMoveDrag {
                        start_x: pt.x,
                        start_y: pt.y,
                        start_rect: rect,
                        moved: false,
                    });
                }
                unsafe { SetCapture(hwnd.0) };
                return Some(LRESULT(0));
            }
            None
        }
        WM_NCLBUTTONDOWN => {
            let edge = wparam.0 as isize;
            if (HTLEFT..=HTBOTTOMRIGHT).contains(&edge) {
                let mut rect = RECT::default();
                let mut pt = POINT::default();
                if unsafe { GetWindowRect(hwnd, &mut rect).is_ok() && GetCursorPos(&mut pt).is_ok() } {
                    let scale = window_dpi_scale(hwnd);
                    let work = monitor_work_area(hwnd);
                    if let Ok(mut st) = FLOATING_STATE.lock() {
                        let min_w = ((st.min_logical_w as f64) * scale).round() as i32;
                        let mut max_w = ((st.max_logical_w as f64) * scale).round() as i32;
                        if let Some(w) = work {
                            let max_by_mon_w = (((w.right - w.left) as f64) * 0.92).round() as i32;
                            let max_by_mon_h = ((((w.bottom - w.top) as f64) * 0.92) * st.aspect_ratio).round() as i32;
                            max_w = max_w.min(max_by_mon_w).min(max_by_mon_h).max(min_w);
                        }
                        st.move_drag = None;
                        st.last_body_click = None;
                        st.resize_drag = Some(FloatingResizeDrag {
                            edge,
                            start_x: pt.x,
                            start_y: pt.y,
                            start_rect: rect,
                            min_w,
                            max_w,
                            aspect: st.aspect_ratio,
                        });
                    }
                    unsafe { SetCapture(hwnd.0) };
                    return Some(LRESULT(0));
                }
            }
            None
        }
        WM_MOUSEMOVE => {
            let (move_d, resize_d) = FLOATING_STATE
                .lock()
                .map(|st| (st.move_drag, st.resize_drag))
                .unwrap_or((None, None));
            if let Some(mut d) = move_d {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    let dx = pt.x - d.start_x;
                    let dy = pt.y - d.start_y;
                    if !d.moved
                        && (dx.abs() >= FLOATING_DRAG_THRESHOLD_PX || dy.abs() >= FLOATING_DRAG_THRESHOLD_PX)
                    {
                        d.moved = true;
                        if let Ok(mut st) = FLOATING_STATE.lock() {
                            if let Some(cur) = st.move_drag.as_mut() {
                                cur.moved = true;
                            }
                            st.last_body_click = None;
                        }
                    }
                    if d.moved {
                        let (nx, ny) = compute_move_position(d.start_rect, dx, dy);
                        unsafe {
                            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                    }
                }
                return Some(LRESULT(0));
            }
            if let Some(d) = resize_d {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    let next = compute_aspect_resize_rect(
                        d.edge,
                        d.start_rect,
                        pt.x - d.start_x,
                        pt.y - d.start_y,
                        d.aspect,
                        d.min_w,
                        d.max_w,
                    );
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            next.left,
                            next.top,
                            next.right - next.left,
                            next.bottom - next.top,
                            SWP_NOACTIVATE,
                        );
                    }
                }
                return Some(LRESULT(0));
            }
            None
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let (move_d, had_resize) = if let Ok(mut st) = FLOATING_STATE.lock() {
                (st.move_drag.take(), st.resize_drag.take().is_some())
            } else {
                (None, false)
            };
            if move_d.is_some() || had_resize {
                if msg == WM_LBUTTONUP {
                    unsafe { ReleaseCapture() };
                }
                let mut rect = RECT::default();
                if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                    if let Ok(mut st) = FLOATING_STATE.lock() {
                        st.last_floating_rect = Some(rect);
                    }
                }
                if msg == WM_LBUTTONUP {
                    if let Some(d) = move_d {
                        if !d.moved {
                            let mut pt = POINT::default();
                            let _ = unsafe { GetCursorPos(&mut pt) };
                            let now_ms = unsafe { GetTickCount64() };
                            let max_dt = {
                                let v = unsafe { GetDoubleClickTime() } as u64;
                                if v == 0 { 500 } else { v }
                            };
                            let max_dx = (unsafe { GetSystemMetrics(SM_CXDOUBLECLK) } / 2).max(6);
                            let max_dy = (unsafe { GetSystemMetrics(SM_CYDOUBLECLK) } / 2).max(6);
                            let exited = if let Ok(mut st) = FLOATING_STATE.lock() {
                                if is_floating_double_click(st.last_body_click, now_ms, pt.x, pt.y, max_dt, max_dx, max_dy) {
                                    st.last_body_click = None;
                                    true
                                } else {
                                    st.last_body_click = Some(FloatingClickRecord { at_ms: now_ms, x: pt.x, y: pt.y });
                                    false
                                }
                            } else {
                                false
                            };
                            if exited {
                                request_floating_exit(hwnd);
                            }
                        } else if let Ok(mut st) = FLOATING_STATE.lock() {
                            st.last_body_click = None;
                        }
                    }
                }
                return Some(LRESULT(0));
            }
            None
        }
        WM_EXITSIZEMOVE => {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                if let Ok(mut st) = FLOATING_STATE.lock() {
                    st.last_floating_rect = Some(rect);
                }
            }
            None
        }
        _ => None,
    }
}

/// Switches the main window into a frameless, transparent, always-on-top, aspect-locked
/// resizable floating cassette window. Preserves the normal window bounds and pin-to-top state.
pub fn enter_floating_cassette(aspect_ratio: f64, default_logical_w: i32, min_logical_w: i32, max_logical_w: i32) {
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsZoomed, SW_RESTORE,
        SWP_FRAMECHANGED, SWP_SHOWWINDOW, SetWindowLongPtrW, ShowWindow, WINDOWPLACEMENT,
        WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME,
    };
    let raw = main_window();
    if raw.is_null() {
        return;
    }
    let hwnd = HWND(raw);
    ensure_window_subclass(hwnd);

    let _ = default_logical_w;
    let was_maximized = unsafe { IsZoomed(hwnd).as_bool() };
    let mut current_rect = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut current_rect) };
    let mut normal_rect = current_rect;
    if was_maximized {
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if unsafe { GetWindowPlacement(hwnd, &mut wp) }.is_ok() {
            normal_rect = wp.rcNormalPosition;
        }
        let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
    }

    let normal_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    let scale = window_dpi_scale(hwnd);
    let work = monitor_work_area(hwnd);
    FLOATING_EXIT_REQUESTED.store(false, Ordering::Release);

    let target_rect = {
        let Ok(mut st) = FLOATING_STATE.lock() else { return };
        st.saved_normal_style = normal_style;
        st.saved_normal_rect = normal_rect;
        st.saved_normal_maximized = was_maximized;
        st.aspect_ratio = aspect_ratio;
        st.min_logical_w = min_logical_w;
        st.max_logical_w = max_logical_w;
        st.resize_drag = None;
        st.move_drag = None;
        st.last_body_click = None;

        let min_w = ((min_logical_w as f64) * scale).round() as i32;
        let max_w = ((max_logical_w as f64) * scale).round() as i32;
        compute_floating_entry_rect(current_rect, aspect_ratio, min_w, max_w, work)
    };

    let strip = WS_THICKFRAME.0 | WS_CAPTION.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;
    let new_style = ((normal_style as u32) & !strip) | WS_POPUP.0;
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
        let ncrp = DWMNCRP_DISABLED.0 as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &ncrp as *const u32 as *const c_void, std::mem::size_of::<u32>() as u32);
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &no_border as *const u32 as *const c_void, std::mem::size_of::<u32>() as u32);
        let no_round = DWMWCP_DONOTROUND.0 as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &no_round as *const u32 as *const c_void, std::mem::size_of::<u32>() as u32);
    }

    FLOATING_MODE.store(true, Ordering::Release);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            target_rect.left,
            target_rect.top,
            target_rect.right - target_rect.left,
            target_rect.bottom - target_rect.top,
            SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
        let _ = PostMessageW(Some(hwnd), WM_APP_RESYNC_SWAPCHAIN, WPARAM(0), LPARAM(0));
    }
}

/// Restores the normal framed window at the floating cassette's current position and size
/// (plus room for the titlebar and playback controls) and restores the user's saved always-on-top setting.
pub fn exit_floating_cassette() {
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_USEWINDOWSTYLE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DEFAULT, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowRect, SWP_FRAMECHANGED, SWP_SHOWWINDOW, SetWindowLongPtrW,
    };
    let raw = main_window();
    if raw.is_null() {
        FLOATING_MODE.store(false, Ordering::Release);
        return;
    }
    let hwnd = HWND(raw);
    let scale = window_dpi_scale(hwnd);
    let work = monitor_work_area(hwnd);

    FLOATING_EXIT_REQUESTED.store(false, Ordering::Release);
    let (normal_style, exit_rect) = {
        let Ok(mut st) = FLOATING_STATE.lock() else { return };
        let had_capture = st.resize_drag.take().is_some() || st.move_drag.take().is_some();
        st.last_body_click = None;
        if had_capture {
            unsafe { ReleaseCapture() };
        }
        let mut cur = RECT::default();
        let rect = if unsafe { GetWindowRect(hwnd, &mut cur) }.is_ok() {
            st.last_floating_rect = Some(cur);
            compute_floating_exit_rect(cur, scale, work)
        } else {
            st.saved_normal_rect
        };
        (st.saved_normal_style, rect)
    };

    FLOATING_MODE.store(false, Ordering::Release);

    let z_after = if ALWAYS_ON_TOP.load(Ordering::Relaxed) { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        if normal_style != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, normal_style);
        }
        let ncrp = DWMNCRP_USEWINDOWSTYLE.0 as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &ncrp as *const u32 as *const c_void, std::mem::size_of::<u32>() as u32);
        let round = DWMWCP_DEFAULT.0 as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const u32 as *const c_void, std::mem::size_of::<u32>() as u32);
        let _ = SetWindowPos(
            hwnd,
            Some(z_after),
            exit_rect.left,
            exit_rect.top,
            (exit_rect.right - exit_rect.left).max(340),
            (exit_rect.bottom - exit_rect.top).max(320),
            SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
        let _ = PostMessageW(Some(hwnd), WM_APP_RESYNC_SWAPCHAIN, WPARAM(0), LPARAM(0));
    }
}

#[cfg(test)]
mod floating_window_tests {
    use super::*;

    #[test]
    fn floating_hit_test_detects_all_edges_corners_and_keeps_cassette_body_draggable() {
        let w = 512;
        let h = 351;
        assert_eq!(floating_hit_test(5, 5, w, h, 1.0), HTTOPLEFT);
        assert_eq!(floating_hit_test(w - 5, 5, w, h, 1.0), HTTOPRIGHT);
        assert_eq!(floating_hit_test(5, h - 5, w, h, 1.0), HTBOTTOMLEFT);
        assert_eq!(floating_hit_test(w - 5, h - 5, w, h, 1.0), HTBOTTOMRIGHT);
        assert_eq!(floating_hit_test(5, h / 2, w, h, 1.0), HTLEFT);
        assert_eq!(floating_hit_test(w - 5, h / 2, w, h, 1.0), HTRIGHT);
        assert_eq!(floating_hit_test(w / 2, 5, w, h, 1.0), HTTOP);
        assert_eq!(floating_hit_test(w / 2, h - 5, w, h, 1.0), HTBOTTOM);
        // Almost the entire cassette body (including near the outer screws, label, centre, and bottom)
        // is HTCLIENT so it can be dragged freely.
        assert_eq!(floating_hit_test(40, 40, w, h, 1.0), HTCLIENT);
        assert_eq!(floating_hit_test(w - 40, h - 40, w, h, 1.0), HTCLIENT);
        assert_eq!(floating_hit_test(w / 2, h / 2, w, h, 1.0), HTCLIENT);
        assert_eq!(floating_hit_test(w / 2, (h as f64 * 0.62) as i32, w, h, 1.0), HTCLIENT);
        assert_eq!(floating_hit_test(w / 2, (h as f64 * 0.74) as i32, w, h, 1.0), HTCLIENT);
    }

    #[test]
    fn compute_move_position_tracks_cursor_delta() {
        let start = RECT { left: 300, top: 200, right: 812, bottom: 551 };
        assert_eq!(compute_move_position(start, 45, -30), (345, 170));
        assert_eq!(compute_move_position(start, -120, 80), (180, 280));
    }

    #[test]
    fn aspect_resize_locks_ratio_and_anchors_opposite_edges() {
        let aspect = 1090.0 / 748.0;
        let start = RECT { left: 200, top: 150, right: 712, bottom: 501 };

        let br = compute_aspect_resize_rect(HTBOTTOMRIGHT, start, 100, 10, aspect, 310, 1200);
        assert_eq!(br.left, start.left);
        assert_eq!(br.top, start.top);
        assert_eq!(br.right - br.left, 612);
        assert!((((br.right - br.left) as f64 / (br.bottom - br.top) as f64) - aspect).abs() < 0.01);

        let tl = compute_aspect_resize_rect(HTTOPLEFT, start, -80, -10, aspect, 310, 1200);
        assert_eq!(tl.right, start.right);
        assert_eq!(tl.bottom, start.bottom);
        assert_eq!(tl.right - tl.left, 592);

        let clamped_min = compute_aspect_resize_rect(HTRIGHT, start, -500, 0, aspect, 310, 1200);
        assert_eq!(clamped_min.right - clamped_min.left, 310);

        let clamped_max = compute_aspect_resize_rect(HTRIGHT, start, 2000, 0, aspect, 310, 1200);
        assert_eq!(clamped_max.right - clamped_max.left, 1200);
    }

    #[test]
    fn floating_interactive_exclusion_separates_controls_from_draggable_body() {
        let w = 600;
        let h = (600.0_f64 / (1090.0 / 748.0)).round() as i32;
        let fitted = crate::ui::cassette::floating_cassette_rect(w as f32, h as f32);
        let seek = crate::ui::cassette::floating_seek_rect(fitted);
        let transport = crate::ui::cassette::floating_transport_rect(fitted);

        // Centres of seek slider and transport bar must pass through to GPUI.
        let seek_cx = (fitted.x + seek.x + seek.w * 0.5).round() as i32;
        let seek_cy = (fitted.y + seek.y + seek.h * 0.5).round() as i32;
        assert!(floating_point_is_interactive(seek_cx, seek_cy, w, h));

        let tr_cx = (fitted.x + transport.x + transport.w * 0.5).round() as i32;
        let tr_cy = (fitted.y + transport.y + transport.h * 0.5).round() as i32;
        assert!(floating_point_is_interactive(tr_cx, tr_cy, w, h));

        // Cassette shell top, label/reels centre, and bottom corners must be draggable.
        assert!(!floating_point_is_interactive(w / 2, (fitted.y + 20.0) as i32, w, h));
        assert!(!floating_point_is_interactive(w / 2, (fitted.y + fitted.h * 0.35) as i32, w, h));
        assert!(!floating_point_is_interactive((fitted.x + 25.0) as i32, (fitted.y + fitted.h - 25.0) as i32, w, h));
    }

    #[test]
    fn floating_entry_rect_keeps_current_position_and_width() {
        let aspect = 1090.0 / 748.0;
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let current = RECT { left: 420, top: 180, right: 1080, bottom: 860 };
        let entry = compute_floating_entry_rect(current, aspect, 310, 1200, Some(work));
        assert_eq!(entry.left, 420);
        assert_eq!(entry.top, 180);
        assert_eq!(entry.right - entry.left, 660);
        let expected_h = (660.0 / aspect).round() as i32;
        assert_eq!(entry.bottom - entry.top, expected_h);

        // Maximized window with negative invisible border clamps cleanly into monitor work area & max_w.
        let max_win = RECT { left: -8, top: -8, right: 1928, bottom: 1048 };
        let entry_max = compute_floating_entry_rect(max_win, aspect, 310, 1200, Some(work));
        assert_eq!(entry_max.left, 0);
        assert_eq!(entry_max.top, 0);
        assert_eq!(entry_max.right - entry_max.left, 1200);
    }

    #[test]
    fn floating_double_click_requires_two_close_timely_clicks() {
        assert!(!is_floating_double_click(None, 1000, 200, 150, 500, 6, 6));
        let first = Some(FloatingClickRecord { at_ms: 1000, x: 200, y: 150 });
        // Second click within time & distance thresholds -> double click.
        assert!(is_floating_double_click(first, 1250, 204, 146, 500, 6, 6));
        // Too slow -> not a double click.
        assert!(!is_floating_double_click(first, 1600, 200, 150, 500, 6, 6));
        // Too far away -> not a double click.
        assert!(!is_floating_double_click(first, 1150, 220, 150, 500, 6, 6));
        assert!(!is_floating_double_click(first, 1150, 200, 170, 500, 6, 6));
    }

    #[test]
    fn floating_exit_rect_respects_current_position_and_size() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let floating = RECT { left: 700, top: 240, right: 1300, bottom: 652 }; // 600x412
        let exit = compute_floating_exit_rect(floating, 1.0, Some(work));
        assert_eq!(exit.left, 700);
        assert_eq!(exit.top, 240);
        assert_eq!(exit.right - exit.left, 600);
        assert_eq!(exit.bottom - exit.top, 542); // 412 + 130 chrome

        // Very small floating width clamps up to normal min width (380) and stays in work area.
        let tiny_near_edge = RECT { left: 1650, top: 820, right: 1960, bottom: 1033 }; // 310x213
        let exit_clamped = compute_floating_exit_rect(tiny_near_edge, 1.0, Some(work));
        assert_eq!(exit_clamped.right - exit_clamped.left, 380);
        assert!(exit_clamped.right <= work.right);
        assert!(exit_clamped.bottom <= work.bottom);
    }
}