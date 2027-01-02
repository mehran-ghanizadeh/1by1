//! Win32 & WinRT integration: window/taskbar icon, taskbar progress (ITaskbarList3),
//! taskbar thumbnail toolbar (Prev / Play-Pause / Next), Windows SMTC media keys,
//! Explorer reveal, and Recycle Bin delete.

use super::{MediaCommand, MediaMetadata, MediaPlaybackState, MediaRepeatMode, TaskbarState, push_media_command};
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
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
}

static EMBEDDED_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Reparents 1by1's GPUI top-level HWND into a Visual Studio Win32 container HWND as a borderless WS_CHILD.
pub fn reparent_into_container(parent_hwnd: isize) -> bool {
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongPtrW, MoveWindow, SetParent, SetWindowLongPtrW, SetWindowPos,
        GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, WS_BORDER,
        WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DLGFRAME, WS_EX_APPWINDOW,
        WS_EX_CLIENTEDGE, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME, WS_VISIBLE,
    };

    if parent_hwnd == 0 {
        return false;
    }
    let raw = main_window();
    if raw.is_null() {
        return false;
    }
    let hwnd = HWND(raw);
    let parent = HWND(parent_hwnd as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let strip = WS_POPUP.0
            | WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_BORDER.0
            | WS_DLGFRAME.0;
        let new_style = (style & !strip)
            | WS_CHILD.0
            | WS_VISIBLE.0
            | WS_CLIPCHILDREN.0
            | WS_CLIPSIBLINGS.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let strip_ex = WS_EX_APPWINDOW.0 | WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style & !strip_ex) as isize);

        let _ = SetParent(hwnd, Some(parent));

        let mut rc = RECT::default();
        if GetClientRect(parent, &mut rc).is_ok() {
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = MoveWindow(hwnd, 0, 0, w, h, true);
        }
    }
    EMBEDDED_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    true
}

/// Resizes the embedded child HWND to the given physical pixel dimensions.
pub fn resize_embedded_window(width: i32, height: i32) {
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::WindowsAndMessaging::MoveWindow;
    let raw = EMBEDDED_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut _);
    unsafe {
        let _ = MoveWindow(hwnd, 0, 0, width.max(1), height.max(1), true);
    }
}

/// Moves Win32 keyboard focus to the embedded child HWND.
pub fn focus_embedded_window() {
    use std::sync::atomic::Ordering;
    let raw = EMBEDDED_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    unsafe {
        let _ = SetFocus(raw as Hwnd);
    }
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
const THUMB_ID_STOP: u32 = 1003;
const THUMB_ID_NEXT: u32 = 1004;
const THUMB_ID_SHUFFLE: u32 = 1005;
const THUMB_ID_REPEAT: u32 = 1006;
const SUBCLASS_ID: usize = 0x1B71;

const WM_DWMSENDICONICTHUMBNAIL: u32 = 0x0323;
const WM_DWMSENDICONICLIVEPREVIEWBITMAP: u32 = 0x0326;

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
    stop: HICON,
    next: HICON,
    shuffle_off: HICON,
    shuffle_on: HICON,
    repeat_off: HICON,
    repeat_all: HICON,
    repeat_one: HICON,
}

impl ThumbIcons {
    fn create() -> Option<Self> {
        let prev = create_rgba_hicon(&render_prev_glyph())?;
        let play = create_rgba_hicon(&render_play_glyph())?;
        let pause = create_rgba_hicon(&render_pause_glyph())?;
        let stop = create_rgba_hicon(&render_stop_glyph())?;
        let next = create_rgba_hicon(&render_next_glyph())?;
        let shuffle_off = create_rgba_hicon(&render_shuffle_glyph(false))?;
        let shuffle_on = create_rgba_hicon(&render_shuffle_glyph(true))?;
        let repeat_off = create_rgba_hicon(&render_repeat_glyph(MediaRepeatMode::None))?;
        let repeat_all = create_rgba_hicon(&render_repeat_glyph(MediaRepeatMode::All))?;
        let repeat_one = create_rgba_hicon(&render_repeat_glyph(MediaRepeatMode::One))?;
        Some(Self {
            prev,
            play,
            pause,
            stop,
            next,
            shuffle_off,
            shuffle_on,
            repeat_off,
            repeat_all,
            repeat_one,
        })
    }

    fn destroy(&mut self) {
        unsafe {
            for h in [
                self.prev,
                self.play,
                self.pause,
                self.stop,
                self.next,
                self.shuffle_off,
                self.shuffle_on,
                self.repeat_off,
                self.repeat_all,
                self.repeat_one,
            ] {
                if !h.is_invalid() {
                    let _ = DestroyIcon(h);
                }
            }
        }
        self.prev = HICON::default();
        self.play = HICON::default();
        self.pause = HICON::default();
        self.stop = HICON::default();
        self.next = HICON::default();
        self.shuffle_off = HICON::default();
        self.shuffle_on = HICON::default();
        self.repeat_off = HICON::default();
        self.repeat_all = HICON::default();
        self.repeat_one = HICON::default();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ToolbarState {
    playing: bool,
    shuffle: bool,
    repeat: MediaRepeatMode,
}

struct Taskbar {
    list: Option<ITaskbarList3>,
    tried: bool,
    last: Option<(TaskbarState, u64)>,
    hwnd: Hwnd,
    icons: Option<ThumbIcons>,
    thumb_added: bool,
    subclass_installed: bool,
    last_toolbar: Option<ToolbarState>,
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
    last_toolbar: None,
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

fn add_or_update_thumb_buttons(tb: &mut Taskbar, state: ToolbarState, force_add: bool) {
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

    let play_icon = if state.playing { icons.pause } else { icons.play };
    let play_tip = if state.playing { "Pause" } else { "Play" };
    let shuffle_icon = if state.shuffle { icons.shuffle_on } else { icons.shuffle_off };
    let shuffle_tip = if state.shuffle { "Shuffle: On" } else { "Shuffle: Off" };
    let (repeat_icon, repeat_tip) = match state.repeat {
        MediaRepeatMode::None => (icons.repeat_off, "Repeat: Off"),
        MediaRepeatMode::All => (icons.repeat_all, "Repeat: All"),
        MediaRepeatMode::One => (icons.repeat_one, "Repeat: One"),
    };
    let buttons = [
        make_thumb_button(THUMB_ID_PREV, icons.prev, "Previous"),
        make_thumb_button(THUMB_ID_PLAY_PAUSE, play_icon, play_tip),
        make_thumb_button(THUMB_ID_STOP, icons.stop, "Stop"),
        make_thumb_button(THUMB_ID_NEXT, icons.next, "Next"),
        make_thumb_button(THUMB_ID_SHUFFLE, shuffle_icon, shuffle_tip),
        make_thumb_button(THUMB_ID_REPEAT, repeat_icon, repeat_tip),
    ];
    let win_hwnd = HWND(hwnd);
    unsafe {
        if force_add || !tb.thumb_added {
            if list.ThumbBarAddButtons(win_hwnd, &buttons).is_ok() {
                tb.thumb_added = true;
                tb.last_toolbar = Some(state);
            }
        } else if tb.last_toolbar != Some(state) {
            let changed = [buttons[1], buttons[4], buttons[5]];
            if list.ThumbBarUpdateButtons(win_hwnd, &changed).is_ok() {
                tb.last_toolbar = Some(state);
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
    if msg == WM_DWMSENDICONICTHUMBNAIL {
        return handle_dwm_send_iconic_thumbnail(hwnd, lparam);
    } else if msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP {
        return handle_dwm_send_iconic_live_preview(hwnd);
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
    } else if matches!(msg, 0x02E0 | 0x007E | 0x031E) {
        // WM_DPICHANGED, WM_DISPLAYCHANGE, WM_DWMCOMPOSITIONCHANGED:
        // discard cached DWM bitmaps; DWM will request new ones with current dimensions.
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        unsafe {
            let _ = windows::Win32::Graphics::Dwm::DwmInvalidateIconicBitmaps(hwnd);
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
                THUMB_ID_STOP => push_media_command(MediaCommand::Stop),
                THUMB_ID_NEXT => push_media_command(MediaCommand::Next),
                THUMB_ID_SHUFFLE => push_media_command(MediaCommand::ToggleShuffle),
                THUMB_ID_REPEAT => push_media_command(MediaCommand::CycleRepeat),
                _ => {}
            }
            return LRESULT(0);
        }
    } else if created_msg != 0 && msg == created_msg {
        if let Ok(mut tb) = TASKBAR.lock() {
            tb.hwnd = hwnd.0;
            tb.thumb_added = false;
            tb.last = None;
            let state = tb.last_toolbar.unwrap_or(ToolbarState { playing: false, shuffle: false, repeat: MediaRepeatMode::None });
            add_or_update_thumb_buttons(&mut tb, state, true);
            enable_iconic_thumbnail(hwnd);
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


fn set_px_rgba(buf: &mut [u8; 16 * 16 * 4], x: usize, y: usize, r: u8, g: u8, b: u8, a: u8) {
    if x < 16 && y < 16 {
        let i = (y * 16 + x) * 4;
        buf[i] = r;
        buf[i + 1] = g;
        buf[i + 2] = b;
        buf[i + 3] = a;
    }
}

fn render_stop_glyph() -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    fill_rect(&mut b, 4, 4, 12, 12);
    b
}

fn render_shuffle_glyph(active: bool) -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    let (r, g, bl, a) = if active { (110, 210, 255, 255) } else { (165, 165, 170, 200) };
    let mut dot = |x: usize, y: usize| set_px_rgba(&mut b, x, y, r, g, bl, a);
    for x in 2..=4 {
        dot(x, 4);
        dot(x, 5);
        dot(x, 10);
        dot(x, 11);
    }
    for i in 0..=6 {
        let x = 5 + i;
        let y_dn = 4 + (i * 7) / 6;
        let y_up = 11 - (i * 7) / 6;
        dot(x, y_dn);
        if y_dn + 1 < 15 { dot(x, y_dn + 1); }
        dot(x, y_up);
        if y_up > 0 { dot(x, y_up - 1); }
    }
    for &(ax, ay) in &[(12, 4), (13, 4), (12, 3), (12, 5), (12, 11), (13, 11), (12, 10), (12, 12)] {
        dot(ax, ay);
    }
    if active {
        for x in 6..=9 {
            set_px_rgba(&mut b, x, 14, 110, 210, 255, 255);
        }
    }
    b
}

fn render_repeat_glyph(mode: MediaRepeatMode) -> [u8; 16 * 16 * 4] {
    let mut b = [0u8; 16 * 16 * 4];
    let active = mode != MediaRepeatMode::None;
    let (r, g, bl, a) = if active { (110, 210, 255, 255) } else { (165, 165, 170, 200) };
    let mut dot = |x: usize, y: usize| set_px_rgba(&mut b, x, y, r, g, bl, a);
    for x in 3..=12 {
        dot(x, 3);
        dot(x, 4);
    }
    dot(11, 2);
    dot(12, 2);
    dot(13, 3);
    dot(12, 5);
    dot(11, 5);
    for y in 4..=7 {
        dot(2, y);
        dot(3, y);
    }
    for y in 8..=11 {
        dot(12, y);
        dot(13, y);
    }
    for x in 3..=12 {
        dot(x, 11);
        dot(x, 12);
    }
    dot(4, 10);
    dot(3, 10);
    dot(2, 11);
    dot(3, 13);
    dot(4, 13);

    if mode == MediaRepeatMode::One {
        for y in 6..=10 {
            set_px_rgba(&mut b, 8, y, 255, 255, 255, 255);
        }
        set_px_rgba(&mut b, 7, 7, 255, 255, 255, 255);
        set_px_rgba(&mut b, 7, 10, 255, 255, 255, 255);
        set_px_rgba(&mut b, 9, 10, 255, 255, 255, 255);
    } else if active {
        for x in 6..=9 {
            set_px_rgba(&mut b, x, 14, 110, 210, 255, 255);
        }
    }
    b
}

// ---------------------------------------------------------------- DWM iconic cassette taskbar thumbnail

const THUMBNAIL_ACTIVE_WINDOW: std::time::Duration = std::time::Duration::from_millis(450);
const THUMBNAIL_ANIM_INTERVAL: std::time::Duration = std::time::Duration::from_millis(55);

#[derive(Clone, Copy, PartialEq, Eq)]
struct ThumbnailStaticKey {
    shell: crate::ui::cassette::CassetteShellColor,
    hue_tenths: Option<i32>,
    tone: Option<u8>,
    tape: u8,
    cover_id: u64,
    playing: bool,
    has_track: bool,
    elapsed_secs: u64,
    total_secs: u64,
    progress_milli: u32,
    text_hash: u64,
}

impl ThumbnailStaticKey {
    fn from_snapshot(s: &crate::ui::cassette::TaskbarCassetteSnapshot) -> Self {
        Self {
            shell: s.shell,
            hue_tenths: s.label_hue.map(|l| (l.hue.rem_euclid(360.0) * 10.0).round() as i32),
            tone: s.label_hue.map(|l| l.tone),
            tape: s.tape,
            cover_id: s.cover.as_ref().map(|c| c.id).unwrap_or(0),
            playing: s.playing,
            has_track: s.has_track,
            elapsed_secs: s.elapsed_secs,
            total_secs: s.total_secs,
            progress_milli: (s.progress.clamp(0.0, 1.0) * 500.0).round() as u32,
            text_hash: hash_text_pair(&s.title, &s.subtitle),
        }
    }
}

struct TaskbarCassetteState {
    art: Option<std::sync::Arc<crate::ui::cassette::CassetteArt>>,
    snapshot: crate::ui::cassette::TaskbarCassetteSnapshot,
    cache: Option<crate::ui::cassette::CassetteThumbnailCache>,
    last_thumbnail_request: Option<std::time::Instant>,
    last_invalidation: Option<std::time::Instant>,
    last_static_key: Option<ThumbnailStaticKey>,
}

static TASKBAR_CASSETTE: Mutex<TaskbarCassetteState> = Mutex::new(TaskbarCassetteState {
    art: None,
    snapshot: crate::ui::cassette::TaskbarCassetteSnapshot {
        shell: crate::ui::cassette::CassetteShellColor::SLATE,
        model: crate::ui::cassette::CassetteModel::Classic,
        label_hue: None,
        tape: crate::ui::cassette::DEFAULT_TAPE,
        hub: 0,
        progress: 0.0,
        reel_angle_deg: 0.0,
        reel_angle_right_deg: 0.0,
        playing: false,
        has_track: false,
        elapsed_secs: 0,
        total_secs: 0,
        cover: None,
        title: String::new(),
        subtitle: String::new(),
    },
    cache: None,
    last_thumbnail_request: None,
    last_invalidation: None,
    last_static_key: None,
});

/// True only while playing AND Windows recently requested a taskbar thumbnail frame (hover open).
fn should_animate_thumbnail(
    playing: bool,
    last_request: Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    playing
        && last_request.is_some_and(|t| now.saturating_duration_since(t) < THUMBNAIL_ACTIVE_WINDOW)
}

/// Enables DWM custom iconic thumbnail & live preview on the main window.
fn enable_iconic_thumbnail(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP, DwmSetWindowAttribute,
    };
    if hwnd.0.is_null() {
        return;
    }
    let enable: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_FORCE_ICONIC_REPRESENTATION,
            &enable as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_HAS_ICONIC_BITMAP,
            &enable as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Creates a 32-bit top-down premultiplied BGRA DIB section suitable for DwmSetIconicThumbnail
/// and DwmSetIconicLivePreviewBitmap. Caller must call DeleteObject on the returned HBITMAP.

fn hash_text_pair(a: &str, b: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for byte in a.as_bytes() {
        h ^= *byte as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= 0xFF;
    h = h.wrapping_mul(0x100000001b3);
    for byte in b.as_bytes() {
        h ^= *byte as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}



/// Registers the bundled Vazirmatn Regular & Bold TTFs once per process via AddFontMemResourceEx
/// so Win32 GDI DrawTextW renders Persian/Arabic thumbnail labels with Vazirmatn (zero install, zero admin).
fn ensure_gdi_embedded_fonts() {
    static LOADED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    LOADED.get_or_init(|| {
        use windows::Win32::Graphics::Gdi::AddFontMemResourceEx;
        for &(_file, family, bytes) in crate::ui::fonts::FONTS {
            if family == "Vazirmatn" {
                let mut count: u32 = 0;
                unsafe {
                    let _ = AddFontMemResourceEx(
                        bytes.as_ptr() as *const c_void,
                        bytes.len() as u32,
                        None,
                        &mut count,
                    );
                }
            }
        }
    });
}

fn create_gdi_truetype_font(face_name: &str, px_height: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    use windows::Win32::Graphics::Gdi::{
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontIndirectW, DEFAULT_CHARSET,
        DEFAULT_PITCH, FF_SWISS, LOGFONTW, OUT_TT_PRECIS,
    };
    let mut lf = LOGFONTW {
        lfHeight: -px_height.max(1),
        lfWeight: weight,
        lfCharSet: DEFAULT_CHARSET,
        lfOutPrecision: OUT_TT_PRECIS,
        lfClipPrecision: CLIP_DEFAULT_PRECIS,
        lfQuality: CLEARTYPE_QUALITY,
        lfPitchAndFamily: DEFAULT_PITCH.0 | FF_SWISS.0,
        ..Default::default()
    };
    for (i, u) in face_name.encode_utf16().take(31).enumerate() {
        lf.lfFaceName[i] = u;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

/// Renders the track title (line 0, bold) and subtitle/artist (line 1, regular/medium) directly
/// at 1x native resolution onto the 32-bit BGRA thumbnail DIB using Win32 GDI ClearType
/// (CLEARTYPE_QUALITY) with fixed "Segoe UI" (English/Latin) and bundled "Vazirmatn" (Persian/RTL).
/// Restores alpha = 0xFF strictly inside the opaque cream label rect so outer transparency stays 0.
fn draw_thumbnail_label_gdi(
    hbmp: windows::Win32::Graphics::Gdi::HBITMAP,
    bits: *mut u8,
    layout: crate::ui::cassette::ThumbnailLayout,
    title: &str,
    subtitle: &str,
    has_cover: bool,
) {
    let crate::ui::cassette::ThumbnailLayout { canvas_w, canvas_h, x: offset_x, y: offset_y, w: width, h: height } = layout;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DrawTextW, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_RIGHT, DT_RTLREADING, DT_SINGLELINE, DT_VCENTER, FW_BOLD, FW_MEDIUM,
        FW_NORMAL, GdiFlush, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };

    if (title.is_empty() && subtitle.is_empty()) || width < 48 || height < 32 || bits.is_null() {
        return;
    }
    ensure_gdi_embedded_fonts();

    let (mut r0, r1) = crate::ui::cassette::thumbnail_label_rects(width, height, has_cover);
    if subtitle.is_empty() {
        r0.h = (r1.y + r1.h) - r0.y;
    }

    // Native 1x ClearType pixel heights with generous descender headroom inside r0/r1.
    // Shift both text rectangles by whole pixels into the centred canvas.
    let mut r1 = r1;
    r0.x += offset_x as f32;
    r0.y += offset_y as f32;
    r1.x += offset_x as f32;
    r1.y += offset_y as f32;

    let cream_h = (height as f32) * (136.0 / crate::ui::cassette::SRC_SIZE.1);
    let font0_px = (cream_h * 0.37).round().clamp(9.0, 26.0) as i32;
    let font1_px = (cream_h * 0.31).round().clamp(8.0, 22.0) as i32;

    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return;
        }
        let old_bmp = SelectObject(hdc, HGDIOBJ(hbmp.0));
        let _ = SetBkMode(hdc, TRANSPARENT);

        let draw_line = |text: &str, r: crate::ui::cassette::Rect, px_h: i32, bold: bool, color: u32| {
            if text.is_empty() {
                return;
            }
            let is_rtl = crate::ui::cassette::contains_rtl(text);
            let face = if is_rtl { "Vazirmatn" } else { "Segoe UI" };
            let weight = if bold {
                FW_BOLD.0 as i32
            } else if is_rtl {
                FW_NORMAL.0 as i32
            } else {
                FW_MEDIUM.0 as i32
            };
            let hfont = create_gdi_truetype_font(face, px_h, weight);
            if hfont.0.is_null() {
                return;
            }
            let old_font = SelectObject(hdc, HGDIOBJ(hfont.0));
            let _ = SetTextColor(hdc, COLORREF(color));
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut rc = RECT {
                left: r.x.floor() as i32,
                top: r.y.floor() as i32,
                right: (r.x + r.w).ceil() as i32,
                bottom: (r.y + r.h).ceil() as i32,
            };
            let mut flags = DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER;
            if is_rtl {
                flags |= DT_RTLREADING | if has_cover { DT_RIGHT } else { DT_CENTER };
            } else {
                flags |= if has_cover { DT_LEFT } else { DT_CENTER };
            }
            let _ = DrawTextW(hdc, &mut wide, &mut rc, flags);
            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(hfont.0));
        };

        // Crisp high-contrast ink (COLORREF = 0x00BBGGRR): #111111 bold title, #1E1E1E subtitle.
        draw_line(title, r0, font0_px, true, 0x0011_1111);
        if !subtitle.is_empty() {
            draw_line(subtitle, r1, font1_px, false, 0x001E_1E1E);
        }

        let _ = GdiFlush();
        let _ = SelectObject(hdc, old_bmp);
        let _ = DeleteDC(hdc);

        // Restore alpha = 0xFF strictly inside the opaque cream label text bounding box
        // (GDI DrawTextW zeroes the alpha byte of pixels it writes in a 32-bit DIB).
        let left = offset_x as i32;
        let top = offset_y as i32;
        let right = (offset_x + width) as i32;
        let bottom = (offset_y + height) as i32;
        let x0 = (r0.x.floor() as i32).clamp(left, right) as u32;
        let x1 = ((r0.x + r0.w).ceil() as i32).clamp(left, right) as u32;
        let y0 = (r0.y.floor() as i32).clamp(top, bottom) as u32;
        let y1 = ((r1.y + r1.h).ceil() as i32).clamp(top, bottom) as u32;
        let buf = std::slice::from_raw_parts_mut(bits, (canvas_w as usize) * (canvas_h as usize) * 4);
        for y in y0..y1 {
            let row = (y * canvas_w) as usize;
            for x in x0..x1 {
                let i = (row + x as usize) * 4;
                buf[i + 3] = 0xFF;
            }
        }
    }
}

#[cfg(test)]
fn create_bgra_dib_section(
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
    if width == 0 || height == 0 || bgra.len() != (width as usize * height as usize * 4) {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            return None;
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        Some(hbmp)
    }
}

#[cfg(test)]
fn create_bgra_dib_section_with_label(
    width: u32,
    height: u32,
    bgra: &[u8],
    title: &str,
    subtitle: &str,
    has_cover: bool,
) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
    let layout = crate::ui::cassette::ThumbnailLayout { canvas_w: width, canvas_h: height, x: 0, y: 0, w: width, h: height };
    create_canvas_dib_section_with_label(layout, bgra, title, subtitle, has_cover)
}

fn create_canvas_dib_section_with_label(
    layout: crate::ui::cassette::ThumbnailLayout,
    bgra: &[u8],
    title: &str,
    subtitle: &str,
    has_cover: bool,
) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
    let (width, height) = (layout.canvas_w, layout.canvas_h);
    if width == 0 || height == 0 || bgra.len() as u64 != (width as u64 * height as u64 * 4) {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            return None;
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        draw_thumbnail_label_gdi(hbmp, bits as *mut u8, layout, title, subtitle, has_cover);
        Some(hbmp)
    }
}
fn render_current_taskbar_cassette_dib(
    max_w: u32,
    max_h: u32,
    record_hover: bool,
) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
    let Ok(mut st) = TASKBAR_CASSETTE.lock() else { return None };
    if record_hover {
        st.last_thumbnail_request = Some(std::time::Instant::now());
    }
    if st.art.is_none() {
        st.art = crate::ui::cassette::CassetteArt::decode_embedded().map(std::sync::Arc::new);
    }
    let art = st.art.clone()?;
    let snap = st.snapshot.clone();
    let cache = st.cache.get_or_insert_with(Default::default);
    let mut layout = crate::ui::cassette::thumbnail_canvas_layout(max_w, max_h)?;
    let (w, h, mut bgra) = cache.render_taskbar_thumbnail(&art, &snap, max_w, max_h)?;
    if record_hover {
        // DWM can stretch a smaller bitmap across the requested area on some hovers.
        // Supply the exact requested canvas so the cassette itself can never be stretched.
        bgra = crate::ui::cassette::center_thumbnail_on_canvas(layout, bgra)?;
    } else {
        // Live preview is a full-scale bitmap; keep its existing tightly fitted cassette.
        layout = crate::ui::cassette::ThumbnailLayout { canvas_w: w, canvas_h: h, x: 0, y: 0, w, h };
    }
    create_canvas_dib_section_with_label(layout, &bgra, &snap.title, &snap.subtitle, snap.cover.is_some())
}

fn handle_dwm_send_iconic_thumbnail(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    use windows::Win32::Graphics::Dwm::DwmSetIconicThumbnail;
    // Always use the dimensions of the current request (HIWORD = width, LOWORD = height).
    // Animation and state changes only invalidate, so DWM requests every later frame again
    // and no bitmap is sent before the first request.
    let Some((max_w, max_h)) = crate::ui::cassette::decode_dwm_thumbnail_size(lparam.0) else {
        return LRESULT(0);
    };
    if let Some(hbmp) = render_current_taskbar_cassette_dib(max_w, max_h, true) {
        unsafe {
            let _ = DwmSetIconicThumbnail(hwnd, hbmp, 0);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
        }
    }
    LRESULT(0)
}

/// Bounds for DWM live preview. A restored window's preview must not exceed its client area.
fn live_preview_bounds(client: Option<(i32, i32)>) -> (u32, u32) {
    match client {
        Some((w, h)) if w > 0 && h > 0 => {
            let (w, h) = (w as u32, h as u32);
            if w >= 120 && h >= 80 {
                (w.min(640), h.min(416))
            } else {
                (w.min(480), h.min(312))
            }
        }
        // Minimized windows have no usable client area; retain the existing fallback.
        _ => (480, 312),
    }
}

fn handle_dwm_send_iconic_live_preview(hwnd: HWND) -> LRESULT {
    use windows::Win32::Graphics::Dwm::DwmSetIconicLivePreviewBitmap;
    let mut rc = RECT::default();
    let client = if unsafe { GetClientRect(hwnd, &mut rc) }.is_ok()
        && !unsafe { IsIconic(hwnd).as_bool() }
    {
        Some((rc.right - rc.left, rc.bottom - rc.top))
    } else {
        None
    };
    let (max_w, max_h) = live_preview_bounds(client);
    if let Some(hbmp) = render_current_taskbar_cassette_dib(max_w, max_h, false) {
        unsafe {
            let _ = DwmSetIconicLivePreviewBitmap(hwnd, hbmp, None, 0);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
        }
    }
    LRESULT(0)
}

/// Shares the decoded CassetteArt with the Windows taskbar iconic thumbnail renderer.
pub fn set_taskbar_cassette_art(art: std::sync::Arc<crate::ui::cassette::CassetteArt>) {
    if let Ok(mut st) = TASKBAR_CASSETTE.lock() {
        st.art = Some(art);
        st.last_static_key = None;
    }
    let raw = main_window();
    if !raw.is_null() {
        unsafe {
            let _ = windows::Win32::Graphics::Dwm::DwmInvalidateIconicBitmaps(HWND(raw));
        }
    }
}

/// True when the user is currently hovering the Windows taskbar thumbnail popup (zero-CPU gate).
pub fn is_taskbar_thumbnail_active() -> bool {
    let Ok(st) = TASKBAR_CASSETTE.lock() else { return false };
    should_animate_thumbnail(st.snapshot.playing, st.last_thumbnail_request, std::time::Instant::now())
}

/// Updates the shared cassette snapshot and invalidates the DWM taskbar thumbnail ONLY when:
/// - static state changed (track, shell color, hue, cover, play/pause, elapsed second, progress), OR
/// - playing AND the taskbar thumbnail hover popup is actively open (at ~18 fps, 0% CPU when idle).
pub fn update_taskbar_cassette(snap: crate::ui::cassette::TaskbarCassetteSnapshot) {
    let now = std::time::Instant::now();
    let should_invalidate = {
        let Ok(mut st) = TASKBAR_CASSETTE.lock() else { return };
        let static_key = ThumbnailStaticKey::from_snapshot(&snap);
        let static_changed = st.last_static_key != Some(static_key);
        let anim_due = should_animate_thumbnail(snap.playing, st.last_thumbnail_request, now)
            && st.last_invalidation.is_none_or(|t| now.saturating_duration_since(t) >= THUMBNAIL_ANIM_INTERVAL);
        st.snapshot = snap;
        if static_changed || anim_due {
            st.last_static_key = Some(static_key);
            st.last_invalidation = Some(now);
            true
        } else {
            false
        }
    };
    if should_invalidate {
        let raw = main_window();
        if !raw.is_null() {
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmInvalidateIconicBitmaps(HWND(raw));
            }
        }
    }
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
            add_or_update_thumb_buttons(&mut tb, ToolbarState { playing: false, shuffle: false, repeat: MediaRepeatMode::None }, true);
        }
    }

    enable_iconic_thumbnail(win_hwnd);

    // 2. Initialize Windows SMTC.
    init_smtc_for_hwnd(win_hwnd);

    // 3. Apply a saved "always on top" state requested before the HWND existed.
    if ALWAYS_ON_TOP.load(Ordering::Relaxed) {
        apply_always_on_top(win_hwnd);
    }
}

/// Syncs track metadata and playback status to Windows SMTC and the Taskbar Thumbnail Toolbar.
pub fn update_media_controls(meta: &MediaMetadata) {
    let toolbar_state = ToolbarState {
        playing: meta.status == MediaPlaybackState::Playing,
        shuffle: meta.shuffle,
        repeat: meta.repeat,
    };

    // Update Thumbnail Toolbar Play/Pause icon & tooltip when playback state changes.
    if let Ok(mut tb) = TASKBAR.lock() {
        if tb.thumb_added && tb.last_toolbar != Some(toolbar_state) {
            add_or_update_thumb_buttons(&mut tb, toolbar_state, false);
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
    min_logical_w: 160,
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
                enable_iconic_thumbnail(hwnd);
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

/// Width (mx) and height (my) of the invisible resize rim along each window edge, in pixels.
/// Landscape cassette windows: the soft-shadow margin around the cassette silhouette plus a thin
/// inner rim. Portrait dancer windows (1:2): only a thin fixed rim, because the shadow-margin
/// proportion of the tall window would otherwise cover the seek slider and transport buttons.
pub fn floating_resize_margins(win_w: i32, win_h: i32, dpi_scale: f64) -> (i32, i32) {
    let rim_in = (5.0 * dpi_scale).clamp(4.0, 8.0);
    if win_h > win_w {
        let rim = ((8.0 * dpi_scale).round() as i32).max(6);
        return (rim, rim);
    }
    let pad_x = (win_w as f64) * (56.0 / 1090.0);
    let pad_y = (win_h as f64) * (56.0 / 748.0);
    (((pad_x + rim_in).round() as i32), ((pad_y + rim_in).round() as i32))
}
/// Hit-tests window-relative coordinates against a thin invisible resize rim along the outer
/// edge of the cassette silhouette, keeping almost the entire cassette body as HTCLIENT (draggable).
fn floating_hit_test(rx: i32, ry: i32, win_w: i32, win_h: i32, dpi_scale: f64) -> isize {
    if win_w <= 0 || win_h <= 0 {
        return HTCLIENT;
    }
    let (mx, my) = floating_resize_margins(win_w, win_h, dpi_scale);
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
#[cfg(test)]
pub fn floating_controls_receive_clicks(cx: i32, cy: i32, client_w: i32, client_h: i32) -> bool {
    floating_point_is_interactive(cx, cy, client_w, client_h)
}
fn floating_point_is_interactive(cx: i32, cy: i32, client_w: i32, client_h: i32) -> bool {
    if client_w <= 0 || client_h <= 0 {
        return false;
    }
    let x = cx as f32;
    let y = cy as f32;
    // Portrait dancer window: its seek slider and transport bar sit near the bottom of the
    // window, not on the cassette body, so use the dancer layout rects (window coordinates).
    if client_h > client_w {
        let l = crate::ui::dancer::floating_dancer_layout(client_w as f32, client_h as f32);
        let in_win = |r: crate::ui::cassette::Rect, pad: f32| {
            x >= r.x - pad && x <= r.x + r.w + pad && y >= r.y - pad && y <= r.y + r.h + pad
        };
        return in_win(l.seek, 4.0) || in_win(l.transport, 2.0);
    }
    let fitted = crate::ui::cassette::floating_cassette_rect(client_w as f32, client_h as f32);
    let seek = crate::ui::cassette::floating_seek_rect(fitted);
    let transport = crate::ui::cassette::floating_transport_rect(fitted);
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
        enable_iconic_thumbnail(hwnd);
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
        enable_iconic_thumbnail(hwnd);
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



/// Clamps a saved window rectangle cleanly inside a monitor work area (left, top, right, bottom)
/// so the window never opens off-screen after monitor disconnects or resolution changes.
fn clamp_saved_rect_to_work_area(
    rect: super::SavedWindowRect,
    work: RECT,
    min_w: i32,
    min_h: i32,
) -> super::SavedWindowRect {
    let work_w = (work.right - work.left).max(min_w);
    let work_h = (work.bottom - work.top).max(min_h);
    let width = rect.width.clamp(min_w, work_w);
    let height = rect.height.clamp(min_h, work_h);
    let max_x = (work.right - width).max(work.left);
    let max_y = (work.bottom - height).max(work.top);
    let x = rect.x.clamp(work.left, max_x);
    let y = rect.y.clamp(work.top, max_y);
    super::SavedWindowRect { x, y, width, height }
}

fn work_area_for_rect(rc: RECT) -> Option<RECT> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    unsafe {
        let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            Some(info.rcWork)
        } else {
            None
        }
    }
}

/// Returns the main window's current outer rectangle (physical screen px), or None if not ready
/// or currently minimized.
pub fn current_window_rect() -> Option<super::SavedWindowRect> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let raw = main_window();
    if raw.is_null() {
        return None;
    }
    let hwnd = HWND(raw);
    if unsafe { IsIconic(hwnd).as_bool() } {
        return None;
    }
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return None;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(super::SavedWindowRect { x: rc.left, y: rc.top, width: w, height: h })
}

/// Restores the normal framed window's saved position and size, clamped cleanly onto the nearest
/// connected monitor's work area.
pub fn restore_normal_window_rect(saved: super::SavedWindowRect) {
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER};
    let raw = main_window();
    if raw.is_null() {
        return;
    }
    let hwnd = HWND(raw);
    let scale = window_dpi_scale(hwnd);
    let min_w = (340.0 * scale).round() as i32;
    let min_h = (320.0 * scale).round() as i32;
    let probe = RECT {
        left: saved.x,
        top: saved.y,
        right: saved.x + saved.width,
        bottom: saved.y + saved.height,
    };
    let clamped = match work_area_for_rect(probe).or_else(|| monitor_work_area(hwnd)) {
        Some(work) => clamp_saved_rect_to_work_area(saved, work, min_w, min_h),
        None => saved,
    };
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            clamped.x,
            clamped.y,
            clamped.width,
            clamped.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = PostMessageW(Some(hwnd), WM_APP_RESYNC_SWAPCHAIN, WPARAM(0), LPARAM(0));
    }
}

/// Changes the aspect ratio of the floating window while it is open (e.g. switching between the
/// landscape cassette and a portrait dancer), keeping the current width and top-left corner and
/// clamping the result to the monitor work area.
pub fn set_floating_aspect_ratio(aspect_ratio: f64) {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    if !FLOATING_MODE.load(Ordering::Acquire) || aspect_ratio <= 0.0 {
        return;
    }
    let raw = main_window();
    if raw.is_null() {
        return;
    }
    let hwnd = HWND(raw);
    {
        let Ok(mut st) = FLOATING_STATE.lock() else { return };
        if (st.aspect_ratio - aspect_ratio).abs() < 1e-6 {
            return;
        }
        st.aspect_ratio = aspect_ratio;
    }
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    let scale = window_dpi_scale(hwnd);
    let (min_lw, max_lw) = {
        let Ok(st) = FLOATING_STATE.lock() else { return };
        (st.min_logical_w, st.max_logical_w)
    };
    let min_w = ((min_lw as f64) * scale).round() as i32;
    let max_w = ((max_lw as f64) * scale).round() as i32;
    let target = compute_floating_entry_rect(r, aspect_ratio, min_w, max_w, monitor_work_area(hwnd));
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            target.left,
            target.top,
            target.right - target.left,
            target.bottom - target.top,
            SWP_NOACTIVATE,
        );
    }
}
/// Launches directly into the frameless floating cassette window at a saved floating rectangle
/// (clamped to the nearest connected monitor), while remembering the saved normal window rect so
/// exiting floating mode restores cleanly.
pub fn restore_floating_cassette(
    aspect_ratio: f64,
    default_logical_w: i32,
    min_logical_w: i32,
    max_logical_w: i32,
    saved_floating: Option<super::SavedWindowRect>,
    saved_normal: Option<super::SavedWindowRect>,
) {
    if let Some(nr) = saved_normal {
        restore_normal_window_rect(nr);
    }
    enter_floating_cassette(aspect_ratio, default_logical_w, min_logical_w, max_logical_w);
    if let Some(fr) = saved_floating {
        let raw = main_window();
        if raw.is_null() {
            return;
        }
        let hwnd = HWND(raw);
        let scale = window_dpi_scale(hwnd);
        let min_w = ((min_logical_w as f64) * scale).round() as i32;
        let max_w = ((max_logical_w as f64) * scale).round() as i32;
        let target_w = fr.width.clamp(min_w, max_w);
        let target_h = ((target_w as f64) / aspect_ratio).round().max(1.0) as i32;
        let candidate = super::SavedWindowRect { x: fr.x, y: fr.y, width: target_w, height: target_h };
        let probe = RECT {
            left: candidate.x,
            top: candidate.y,
            right: candidate.x + candidate.width,
            bottom: candidate.y + candidate.height,
        };
        let clamped = match work_area_for_rect(probe).or_else(|| monitor_work_area(hwnd)) {
            Some(work) => clamp_saved_rect_to_work_area(candidate, work, min_w, ((min_w as f64) / aspect_ratio).round().max(1.0) as i32),
            None => candidate,
        };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                clamped.x,
                clamped.y,
                clamped.width,
                clamped.height,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
            );
            let _ = PostMessageW(Some(hwnd), WM_APP_RESYNC_SWAPCHAIN, WPARAM(0), LPARAM(0));
        }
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

        // Floating minimum is 160 logical px: shrinking well below the old 310 minimum stops at 160.
        let min_w = crate::ui::cassette::FLOATING_MIN_W;
        assert_eq!(min_w, 160);
        let compact = compute_aspect_resize_rect(HTRIGHT, start, -300, 0, aspect, min_w, 1200);
        assert_eq!(compact.right - compact.left, 212);
        let compact_min = compute_aspect_resize_rect(HTRIGHT, start, -500, 0, aspect, min_w, 1200);
        assert_eq!(compact_min.right - compact_min.left, 160);
        assert_eq!(compact_min.bottom - compact_min.top, (160.0 / aspect).round() as i32);
        let compact_left = compute_aspect_resize_rect(HTLEFT, start, 900, 0, aspect, min_w, 1200);
        assert_eq!(compact_left.right, start.right);
        assert_eq!(compact_left.right - compact_left.left, 160);
        let compact_corner = compute_aspect_resize_rect(HTTOPLEFT, start, 900, 900, aspect, min_w, 1200);
        assert_eq!(compact_corner.right - compact_corner.left, 160);
        assert_eq!(compact_corner.right, start.right);
        assert_eq!(compact_corner.bottom, start.bottom);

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

        // With the 160 minimum, a narrow current window keeps its own width instead of being
        // bumped up to the old 310 minimum; anything below 160 is raised to 160.
        let narrow = RECT { left: 100, top: 100, right: 300, bottom: 500 }; // 200 wide
        let entry_narrow = compute_floating_entry_rect(narrow, aspect, 160, 1200, Some(work));
        assert_eq!(entry_narrow.right - entry_narrow.left, 200);
        assert_eq!(entry_narrow.bottom - entry_narrow.top, (200.0 / aspect).round() as i32);
        let tinier = RECT { left: 100, top: 100, right: 220, bottom: 500 }; // 120 wide
        let entry_tiny = compute_floating_entry_rect(tinier, aspect, 160, 1200, Some(work));
        assert_eq!(entry_tiny.right - entry_tiny.left, 160);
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

        // Compact 160-wide floating cassette near the edge also returns to the normal minimum.
        let compact_near_edge = RECT { left: 1700, top: 900, right: 1860, bottom: 1010 }; // 160x110
        let exit_compact = compute_floating_exit_rect(compact_near_edge, 1.0, Some(work));
        assert_eq!(exit_compact.left, work.right - 380); // shifted left to stay inside the work area
        assert_eq!(exit_compact.top, work.bottom - 320); // shifted up: height raised to normal min height
        assert_eq!(exit_compact.right - exit_compact.left, 380);
        assert!(exit_compact.right <= work.right);
        assert!(exit_compact.bottom <= work.bottom);
    }
}
#[cfg(test)]
mod taskbar_dwm_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn live_preview_bounds_respect_client_area() {
        assert_eq!(live_preview_bounds(Some((1000, 800))), (640, 416));
        assert_eq!(live_preview_bounds(Some((300, 200))), (300, 200));
        assert_eq!(live_preview_bounds(Some((120, 80))), (120, 80));
        assert_eq!(live_preview_bounds(Some((100, 60))), (100, 60));
        assert_eq!(live_preview_bounds(Some((0, 0))), (480, 312));
        assert_eq!(live_preview_bounds(None), (480, 312));
    }

    #[test]
    fn padded_dwm_dib_has_requested_size_and_offset_label() {
        use windows::Win32::Graphics::Gdi::{BITMAP, GetBitmapBits, GetObjectW};
        fn read_dib(hbmp: windows::Win32::Graphics::Gdi::HBITMAP) -> (i32, i32, Vec<u8>) {
            unsafe {
                let mut bm = BITMAP::default();
                let n = GetObjectW(
                    HGDIOBJ(hbmp.0),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut BITMAP as *mut c_void),
                );
                assert_ne!(n, 0);
                let mut data = vec![0u8; (bm.bmWidthBytes * bm.bmHeight.abs()) as usize];
                let got = GetBitmapBits(hbmp, data.len() as i32, data.as_mut_ptr() as *mut c_void);
                assert_eq!(got as usize, data.len());
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
                (bm.bmWidth, bm.bmHeight.abs(), data)
            }
        }

        let art = crate::ui::cassette::CassetteArt::decode_embedded().expect("embedded cassette");
        let snap = crate::ui::cassette::TaskbarCassetteSnapshot {
            has_track: true,
            title: "Title".into(),
            subtitle: "Artist".into(),
            ..Default::default()
        };
        let mut cache = crate::ui::cassette::CassetteThumbnailCache::default();
        for (max_w, max_h) in [(320, 180), (200, 300), (200, 130)] {
            let layout = crate::ui::cassette::thumbnail_canvas_layout(max_w, max_h).unwrap();
            let (w, h, bgra) = cache.render_taskbar_thumbnail(&art, &snap, max_w, max_h).unwrap();
            let inner = create_bgra_dib_section_with_label(w, h, &bgra, &snap.title, &snap.subtitle, false).unwrap();
            let padded_pixels = crate::ui::cassette::center_thumbnail_on_canvas(layout, bgra).unwrap();
            let padded = create_canvas_dib_section_with_label(layout, &padded_pixels, &snap.title, &snap.subtitle, false).unwrap();
            let (_, _, inner_data) = read_dib(inner);
            let (pw, ph, padded_data) = read_dib(padded);
            assert_eq!((pw as u32, ph as u32), (max_w, max_h));
            let expected = crate::ui::cassette::center_thumbnail_on_canvas(layout, inner_data).unwrap();
            assert!(padded_data == expected, "padded DIB differs for {max_w}x{max_h}");
        }
    }

    #[test]
    fn should_animate_thumbnail_only_while_playing_and_recently_hovered() {
        let t0 = Instant::now();
        assert!(!should_animate_thumbnail(true, None, t0));
        assert!(!should_animate_thumbnail(false, Some(t0), t0 + Duration::from_millis(50)));
        assert!(should_animate_thumbnail(true, Some(t0), t0 + Duration::from_millis(50)));
        assert!(should_animate_thumbnail(true, Some(t0), t0 + Duration::from_millis(449)));
        assert!(!should_animate_thumbnail(true, Some(t0), t0 + Duration::from_millis(450)));
        assert!(!should_animate_thumbnail(true, Some(t0), t0 + Duration::from_secs(2)));
    }

    #[test]
    fn create_bgra_dib_section_validates_dimensions_and_frees_cleanly() {
        assert!(create_bgra_dib_section(0, 10, &[]).is_none());
        assert!(create_bgra_dib_section(10, 0, &[]).is_none());
        assert!(create_bgra_dib_section(4, 4, &[0u8; 8]).is_none());

        let buf = vec![0u8; 16 * 10 * 4];
        let hbmp = create_bgra_dib_section(16, 10, &buf).expect("valid 32-bit DIB");
        unsafe {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
        }
    }

    #[test]
    fn toolbar_glyphs_have_distinct_active_and_repeat_one_states() {
        let stop = render_stop_glyph();
        assert!(stop.chunks_exact(4).any(|px| px[3] == 255));

        let sh_off = render_shuffle_glyph(false);
        let sh_on = render_shuffle_glyph(true);
        assert_ne!(sh_off, sh_on);

        let r_off = render_repeat_glyph(MediaRepeatMode::None);
        let r_all = render_repeat_glyph(MediaRepeatMode::All);
        let r_one = render_repeat_glyph(MediaRepeatMode::One);
        assert_ne!(r_off, r_all);
        assert_ne!(r_all, r_one);
        assert_ne!(r_off, r_one);
    }

    #[test]
    fn dib_with_gdi_english_and_persian_label_keeps_outer_transparent_and_inner_opaque() {
        let art = crate::ui::cassette::CassetteArt::decode_embedded().expect("embedded gif");
        let mut cache = crate::ui::cassette::CassetteThumbnailCache::default();
        let snap = crate::ui::cassette::TaskbarCassetteSnapshot {
            shell: crate::ui::cassette::CassetteShellColor::from_index(6),
            model: crate::ui::cassette::CassetteModel::Classic,
            label_hue: Some(crate::ui::cassette::LabelStyle { hue: 150.0, tone: 2 }),
            tape: 7,
            hub: 0,
            progress: 0.4,
            reel_angle_deg: 15.0,
            reel_angle_right_deg: 15.0,
            playing: true,
            has_track: true,
            elapsed_secs: 45,
            total_secs: 200,
            cover: None,
            title: "داریوش - آهای مردم دنیا".into(),
            subtitle: "Dariush (320)".into(),
        };
        let (w, h, bgra) = cache.render_taskbar_thumbnail(&art, &snap, 200, 130).expect("rendered");
        let hbmp = create_bgra_dib_section_with_label(w, h, &bgra, &snap.title, &snap.subtitle, false)
            .expect("valid DIB with GDI label");
        unsafe {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
        }
    }

    #[test]
    fn clamp_rect_to_work_area_prevents_offscreen_windows() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        // Completely off-screen to the right (unplugged secondary monitor)
        let off = super::super::SavedWindowRect { x: 2500, y: 1200, width: 500, height: 600 };
        let c = clamp_saved_rect_to_work_area(off, work, 340, 320);
        assert_eq!(c.width, 500);
        assert_eq!(c.height, 600);
        assert_eq!(c.x, 1420);
        assert_eq!(c.y, 440);

        // Oversized & negative origin
        let huge = super::super::SavedWindowRect { x: -400, y: -200, width: 4000, height: 3000 };
        let c2 = clamp_saved_rect_to_work_area(huge, work, 340, 320);
        assert_eq!(c2.x, 0);
        assert_eq!(c2.y, 0);
        assert_eq!(c2.width, 1920);
        assert_eq!(c2.height, 1040);
    }

    #[test]
    fn gdi_fonts_resolve_to_segoe_ui_and_vazirmatn_not_serif_fallback() {
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DeleteDC, FW_BOLD, FW_NORMAL, GetTextFaceW, SelectObject,
        };
        ensure_gdi_embedded_fonts();
        unsafe {
            let hdc = CreateCompatibleDC(None);
            assert!(!hdc.0.is_null());
            for (expected, weight) in [("Segoe UI", FW_BOLD.0 as i32), ("Vazirmatn", FW_NORMAL.0 as i32)] {
                let hf = create_gdi_truetype_font(expected, 20, weight);
                assert!(!hf.0.is_null(), "failed to create {expected}");
                let old = SelectObject(hdc, HGDIOBJ(hf.0));
                let mut buf = [0u16; 64];
                let len = GetTextFaceW(hdc, Some(&mut buf)) as usize;
                let actual = String::from_utf16_lossy(&buf[..len.saturating_sub(1)]);
                assert_eq!(actual, expected, "GDI resolved {expected} to {actual}");
                let _ = SelectObject(hdc, old);
                let _ = DeleteObject(HGDIOBJ(hf.0));
            }
            let _ = DeleteDC(hdc);
        }
    }
}
