use std::path::Path;

use qingyu_core::{EngineEndpoint, ScreenRect};
use raw_window_handle::RawWindowHandle;
use url::Url;

pub type NativeWindowId = isize;

#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub work_area: ScreenRect,
    pub scale_factor: f32,
    pub is_primary: bool,
}

fn default_monitor() -> MonitorInfo {
    MonitorInfo {
        id: 1,
        name: "Primary".to_string(),
        work_area: ScreenRect::new(0.0, 0.0, 1440.0, 900.0),
        scale_factor: 1.0,
        is_primary: true,
    }
}

pub fn window_handle_from_raw(handle: RawWindowHandle) -> Option<NativeWindowId> {
    match handle {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Validates a URL for external launch: allows only `https://` or literal loopback
/// `http://127.0.0.1` / `http://localhost` / `http://[::1]`, with no userinfo or control chars.
fn validate_open_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(qingyu_core::ui_text("链接格式无效"));
    }
    EngineEndpoint::parse_allowed(trimmed).ok_or_else(|| {
        qingyu_core::ui_text("仅允许打开 https:// 或本机回环 http://127.0.0.1 / localhost / [::1] 链接")
    })
}

/// Window classes that belong to the shell (taskbar, tray overflow, task switcher, desktop) or to
/// our own tray host. They briefly own the foreground around tray and Alt-Tab interactions and must
/// never be remembered as the app the user was dictating into.
#[allow(dead_code)]
fn is_shell_window_class(class: &str) -> bool {
    matches!(
        class,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "XamlExplorerHostIslandWindow"
            | "XamlExplorerHostIslandWindow_WASDK"
            | "Shell_InputSwitchTopLevelWindow"
            | "ForegroundStaging"
            | "Windows.UI.Core.CoreWindow"
            | "TaskListThumbnailWnd"
            | "TaskSwitcherWnd"
            | "MultitaskingViewFrame"
            | "Progman"
            | "WorkerW"
            | "QingYuSystemTrayWindow"
    )
}

/// Shifts the x coordinate packed in a mouse message `LPARAM` by one pixel, staying non-negative.
#[allow(dead_code)]
fn nudged_client_lparam(lparam: isize) -> isize {
    let x = (lparam & 0xFFFF) as u16 as i16;
    let moved = if x > 0 { x - 1 } else { x.saturating_add(1) };
    (lparam & !0xFFFF) | (moved as u16 as isize)
}

/// Which edge or corner of a window without a native frame a point resizes, as a `WM_NCHITTEST`
/// result. `x` and `y` count from the top left corner; `edge` is how far the handle reaches inside.
#[allow(dead_code)]
fn resize_hit(x: i32, y: i32, width: i32, height: i32, edge: i32) -> Option<isize> {
    const LEFT: isize = 10;
    const RIGHT: isize = 11;
    const TOP: isize = 12;
    const TOP_LEFT: isize = 13;
    const TOP_RIGHT: isize = 14;
    const BOTTOM: isize = 15;
    const BOTTOM_LEFT: isize = 16;
    const BOTTOM_RIGHT: isize = 17;
    if x < 0 || y < 0 || x >= width || y >= height {
        return None;
    }
    let near = |distance: i32, reach: i32| distance < reach;
    let (left, right, top, bottom) = (x, width - 1 - x, y, height - 1 - y);
    if ![left, right, top, bottom].iter().any(|d| near(*d, edge)) {
        return None;
    }
    // Corners reach further along both edges, which makes them easier to grab.
    let corner = edge * 2;
    Some(if near(top, corner) && near(left, corner) {
        TOP_LEFT
    } else if near(top, corner) && near(right, corner) {
        TOP_RIGHT
    } else if near(bottom, corner) && near(left, corner) {
        BOTTOM_LEFT
    } else if near(bottom, corner) && near(right, corner) {
        BOTTOM_RIGHT
    } else if near(top, edge) {
        TOP
    } else if near(bottom, edge) {
        BOTTOM
    } else if near(left, edge) {
        LEFT
    } else {
        RIGHT
    })
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::OnceLock;

    use qingyu_core::ScreenRect;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{BOOL, FALSE, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_BORDER_COLOR,
        DWMWA_CLOAK, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
    };
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint,
        MonitorFromWindow, RedrawWindow, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, RDW_INTERNALPAINT, RDW_INVALIDATE,
        FillRect, GetDC, GetStockObject, ReleaseDC, BLACK_BRUSH, HBRUSH,
    };
    use windows::Win32::System::Memory::{
        SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        EnableWindow, GetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows::Win32::UI::Shell::{
        DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, ChangeWindowMessageFilterEx, EnumWindows, GetClassNameW,
        GetCursorPos, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, IsZoomed, MessageBoxW, PostMessageW, RegisterWindowMessageW,
        SetForegroundWindow, WindowFromPoint,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HTTRANSPARENT, HWND_BOTTOM,
        HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDYES, MA_NOACTIVATE, MB_ICONERROR, MB_OK,
        MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MSGFLT_ALLOW,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNA, SW_SHOWNORMAL,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST,
        WM_RBUTTONDOWN, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        GetClientRect, WINDOWPOS, WM_ERASEBKGND, WM_WINDOWPOSCHANGED, WS_EX_LAYERED,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    use super::{default_monitor, MonitorInfo, NativeWindowId};
    use crate::quote_windows_arg;
    use crate::win_util::{
        from_wide_slice, open_process_query_limited, query_process_exe_basename,
        reg_delete_value_hkcu, reg_read_dword_hkcu, reg_read_string_hkcu, reg_write_string_hkcu,
        to_wide, HKCU_RUN_SUBKEY,
    };

    const HUD_SUBCLASS_ID: usize = 0x5159;
    const MAIN_SUBCLASS_ID: usize = 0x515A;
    const SEE_THROUGH_SUBCLASS_ID: usize = 0x515B;
    const MONITORINFOF_PRIMARY: u32 = 1;
    /// Width of the resize handles along the main window, in pixels at 100% scaling.
    const RESIZE_EDGE: i32 = 5;
    const APP_AUTOSTART_VALUE: &str = "QingYuIME";
    const PERSONALIZE_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    static SHOW_MAIN_REQUESTED: AtomicBool = AtomicBool::new(false);
    static DESIRED_TRAY_HIDDEN: AtomicBool = AtomicBool::new(false);
    /// The floating windows are drawn through DirectComposition.
    static COMPOSED: AtomicBool = AtomicBool::new(false);
    static MAIN_CLOAKED: AtomicBool = AtomicBool::new(false);
    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    /// `true` until the HUD window has forwarded a real cursor position to winit since it was
    /// (re)created or last left by the pointer.
    static HUD_CURSOR_UNPRIMED: AtomicBool = AtomicBool::new(true);
    /// The HUD kept a WM_MOUSELEAVE to itself since it last heard of the mouse.
    static HUD_LEAVE_HELD_BACK: AtomicBool = AtomicBool::new(false);

    fn wm_show_main() -> u32 {
        static MSG: OnceLock<u32> = OnceLock::new();
        *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("QingYuIME.ShowMain")) })
    }

    fn wm_hide_main() -> u32 {
        static MSG: OnceLock<u32> = OnceLock::new();
        *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("QingYuIME.HideMain")) })
    }

    fn wm_wake_paint() -> u32 {
        static MSG: OnceLock<u32> = OnceLock::new();
        *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("QingYuIME.WakePaint")) })
    }

    unsafe extern "system" fn main_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if msg == WM_NCHITTEST && MAIN_CLOAKED.load(Ordering::SeqCst) {
            return LRESULT(HTTRANSPARENT as isize);
        }
        // The main window draws its own title bar, so it has no native frame to resize it by.
        if msg == WM_NCHITTEST && !IsZoomed(hwnd).as_bool() {
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32 - rc.left;
                let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32 - rc.top;
                let edge = (RESIZE_EDGE * GetDpiForWindow(hwnd).max(96) as i32 / 96).max(1);
                if let Some(hit) = super::resize_hit(x, y, rc.right - rc.left, rc.bottom - rc.top, edge) {
                    return LRESULT(hit);
                }
            }
        }
        let show_msg = wm_show_main();
        let hide_msg = wm_hide_main();
        let wake_msg = wm_wake_paint();
        if show_msg != 0 && msg == show_msg {
            DESIRED_TRAY_HIDDEN.store(false, Ordering::SeqCst);
            SHOW_MAIN_REQUESTED.store(true, Ordering::SeqCst);
            apply_tray_hidden_now(hwnd, false);
            return LRESULT(0);
        }
        if hide_msg != 0 && msg == hide_msg {
            if DESIRED_TRAY_HIDDEN.load(Ordering::SeqCst) {
                apply_tray_hidden_now(hwnd, true);
            }
            return LRESULT(0);
        }
        if wake_msg != 0 && msg == wake_msg {
            let _ = RedrawWindow(hwnd, None, None, RDW_INTERNALPAINT);
            return LRESULT(0);
        }
        if msg == WM_NCDESTROY {
            MAIN_HWND.store(0, Ordering::SeqCst);
            let _ = RemoveWindowSubclass(hwnd, Some(main_subclass_proc), uid);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn install_main_window_subclass(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        let show_msg = wm_show_main();
        let _ = wm_hide_main();
        let _ = wm_wake_paint();
        let h = HWND(hwnd as *mut c_void);
        MAIN_HWND.store(hwnd, Ordering::SeqCst);
        unsafe {
            let _ = SetWindowSubclass(h, Some(main_subclass_proc), MAIN_SUBCLASS_ID, 0);
            // Without a native frame DWM drops the window shadow, unless one line of it remains.
            let margins = MARGINS { cyBottomHeight: 1, ..Default::default() };
            let _ = DwmExtendFrameIntoClientArea(h, &margins);
            if show_msg != 0 {
                // Allow a non-elevated second instance to wake an elevated first instance.
                let _ = ChangeWindowMessageFilterEx(h, show_msg, MSGFLT_ALLOW, None);
            }
        }
    }

    pub(super) fn take_show_main_requested() -> bool {
        SHOW_MAIN_REQUESTED.swap(false, Ordering::SeqCst)
    }

    /// Hides or restores the main window to/from the tray using `DWMWA_CLOAK` instead of
    /// leaving `WS_VISIBLE == 0`. Keeping `WS_VISIBLE == 1` ensures `winit`'s
    /// `RedrawWindow(RDW_INTERNALPAINT)` still delivers `WM_PAINT` so tray clicks and global
    /// hotkeys keep waking `eframe`'s `App::update()` when no secondary viewport is open.
    /// Always invoked from top-level posted messages (`wm_hide_main` / `wm_show_main`) rather
    /// than synchronously inside `App::update()` to avoid Win32 `ShowWindow` re-entrancy.
    unsafe fn apply_tray_hidden_now(h: HWND, hidden: bool) {
        if hidden {
            if MAIN_CLOAKED.swap(true, Ordering::SeqCst) {
                return;
            }
            let cloak: u32 = 1;
            if DwmSetWindowAttribute(
                h,
                DWMWA_CLOAK,
                &cloak as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
            .is_err()
            {
                // Avoid leaving an uncloaked, disabled window behind if DWM cloaking fails.
                MAIN_CLOAKED.store(false, Ordering::SeqCst);
                let _ = ShowWindow(h, SW_MINIMIZE);
                return;
            }
            let _ = ShowWindow(h, SW_HIDE);
            let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            ex |= WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0;
            ex &= !WS_EX_APPWINDOW.0;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
            let _ = EnableWindow(h, FALSE);
            // SW_SHOWNA keeps WS_VISIBLE=1 without restoring maximized/snapped windows.
            let _ = ShowWindow(h, SW_SHOWNA);
            let _ = SetWindowPos(
                h,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = SetProcessWorkingSetSizeEx(
                GetCurrentProcess(),
                usize::MAX,
                usize::MAX,
                SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
            );
        } else {
            let ex_before = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let was_cloaked = MAIN_CLOAKED.swap(false, Ordering::SeqCst)
                || (ex_before & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0)) != 0;
            let _ = EnableWindow(h, TRUE);
            if was_cloaked {
                let _ = ShowWindow(h, SW_HIDE);
                let mut ex = ex_before;
                ex &= !(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0);
                ex |= WS_EX_APPWINDOW.0;
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
                let cloak: u32 = 0;
                let _ = DwmSetWindowAttribute(
                    h,
                    DWMWA_CLOAK,
                    &cloak as *const u32 as *const c_void,
                    std::mem::size_of::<u32>() as u32,
                );
                let _ = ShowWindow(h, SW_SHOW);
            }
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let flags = if was_cloaked {
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_SHOWWINDOW
            } else {
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW
            };
            let _ = SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, flags);
            let _ = SetForegroundWindow(h);
            let _ = RedrawWindow(h, None, None, RDW_INTERNALPAINT | RDW_INVALIDATE);
        }
    }

    pub(super) fn request_hide_main_window(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        DESIRED_TRAY_HIDDEN.store(true, Ordering::SeqCst);
        let msg = wm_hide_main();
        if msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut c_void), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub(super) fn request_show_main_window(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        DESIRED_TRAY_HIDDEN.store(false, Ordering::SeqCst);
        let msg = wm_show_main();
        if msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut c_void), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub(super) fn wake_window_paint(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        let msg = wm_wake_paint();
        if msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut c_void), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub(super) fn enable_per_pixel_transparency(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let region = CreateRectRgn(0, 0, -1, -1);
            let bb = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: TRUE,
                hRgnBlur: region,
                fTransitionOnMaximized: FALSE,
            };
            let _ = DwmEnableBlurBehindWindow(HWND(hwnd as *mut c_void), &bb);
            if !region.0.is_null() {
                let _ = DeleteObject(region);
            }
        }
    }

    /// Empty in every colour channel and in alpha, which is what lets the desktop through.
    unsafe fn empty_ground(hwnd: HWND, dc: HDC) {
        let mut all = RECT::default();
        if GetClientRect(hwnd, &mut all).is_ok() {
            FillRect(dc, &all, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        }
    }

    unsafe extern "system" fn see_through_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid: usize,
        _ref_data: usize,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                empty_ground(hwnd, HDC(wparam.0 as *mut c_void));
                return LRESULT(1);
            }
            // Before anything else sees it larger, not only once it is painted.
            WM_WINDOWPOSCHANGED if (*(lparam.0 as *const WINDOWPOS)).flags & SWP_NOSIZE != SWP_NOSIZE => {
                let dc = GetDC(hwnd);
                empty_ground(hwnd, dc);
                ReleaseDC(hwnd, dc);
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(see_through_subclass_proc), uid);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn prepare_see_through(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        COMPOSED.store(true, Ordering::SeqCst);
        enable_per_pixel_transparency(hwnd);
        let window = HWND(hwnd as *mut c_void);
        unsafe {
            let _ = SetWindowSubclass(window, Some(see_through_subclass_proc), SEE_THROUGH_SUBCLASS_ID, 0);
            let dc = GetDC(window);
            empty_ground(window, dc);
            ReleaseDC(window, dc);
        }
    }

    pub(super) fn set_click_through(hwnd: NativeWindowId, on: bool) {
        // An OpenGL window would go blank.
        if hwnd == 0 || !COMPOSED.load(Ordering::SeqCst) {
            return;
        }
        let window = HWND(hwnd as *mut c_void);
        // Windows asks for both before a click goes on to another program.
        let both = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        unsafe {
            let now = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let next = if on { now | both } else { now & !both };
            if next != now {
                SetWindowLongPtrW(window, GWL_EXSTYLE, next as isize);
                // The mouse moved unseen meanwhile, and a press would count for where it was last seen.
                HUD_CURSOR_UNPRIMED.store(true, Ordering::SeqCst);
            }
        }
    }

    pub(super) fn window_title(hwnd: NativeWindowId) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetWindowTextW(HWND(hwnd as *mut c_void), &mut buf) } as usize;
        from_wide_slice(&buf[..len.min(buf.len())])
    }

    /// Returns `true` when DWM accepted both the rounded corner preference and the border color
    /// (Windows 11). Windows 10 rejects them, so the caller must keep drawing its own outline.
    pub(super) fn apply_native_rounded_corners(
        hwnd: NativeWindowId,
        dark: bool,
        border_rgb: (u8, u8, u8),
    ) -> bool {
        if hwnd == 0 {
            return false;
        }
        let h = HWND(hwnd as *mut c_void);
        let pref: i32 = DWMWCP_ROUND.0;
        let dark_val: u32 = u32::from(dark);
        let colorref: u32 = (border_rgb.0 as u32) | ((border_rgb.1 as u32) << 8) | ((border_rgb.2 as u32) << 16);
        unsafe {
            let corners_ok = DwmSetWindowAttribute(
                h,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            )
            .is_ok();
            let _ = DwmSetWindowAttribute(
                h,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let border_ok = DwmSetWindowAttribute(
                h,
                DWMWA_BORDER_COLOR,
                &colorref as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok();
            corners_ok && border_ok
        }
    }

    pub(super) fn disable_dwm_blur_behind(hwnd: NativeWindowId) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let bb = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE,
                fEnable: FALSE,
                ..Default::default()
            };
            let _ = DwmEnableBlurBehindWindow(HWND(hwnd as *mut c_void), &bb);
        }
    }

    pub(super) fn cursor_screen_pos_physical() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    pub(super) fn window_rect_physical(hwnd: NativeWindowId) -> Option<(i32, i32, i32, i32)> {
        if hwnd == 0 {
            return None;
        }
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(HWND(hwnd as *mut c_void), &mut rc) }.is_ok() {
            Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
        } else {
            None
        }
    }

    pub(super) fn is_covered(hwnd: NativeWindowId, points: &[(i32, i32)]) -> bool {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
        let window = HWND(hwnd as *mut c_void);
        let mut cloaked = 0u32;
        // SAFETY: the attribute is a DWORD, and the calls only read the windows they are given.
        unsafe {
            if !IsWindowVisible(window).as_bool()
                || DwmGetWindowAttribute(window, DWMWA_CLOAKED, std::ptr::from_mut(&mut cloaked).cast(), 4).is_ok() && cloaked != 0
            {
                return true;
            }
            points.iter().all(|&(x, y)| {
                let mut at = POINT { x, y };
                ClientToScreen(window, &mut at).as_bool() && GetAncestor(WindowFromPoint(at), GA_ROOT) != window
            })
        }
    }

    pub(super) fn client_offset_physical(hwnd: NativeWindowId) -> Option<(i32, i32)> {
        let (wx, wy, _, _) = window_rect_physical(hwnd)?;
        let mut origin = POINT::default();
        if unsafe { ClientToScreen(HWND(hwnd as *mut c_void), &mut origin) }.as_bool() {
            Some((origin.x - wx, origin.y - wy))
        } else {
            None
        }
    }

    fn fnv1a_32(s: &str) -> u32 {
        let mut h: u32 = 0x811c_9dc5;
        for b in s.as_bytes() {
            h ^= *b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        h.max(1)
    }

    unsafe extern "system" fn hud_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid: usize,
        ref_data: usize,
    ) -> LRESULT {
        if msg == WM_MOUSEACTIVATE && ref_data == 0 {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN)
            && HUD_LEAVE_HELD_BACK.swap(false, Ordering::SeqCst)
        {
            let _ = ask_for_mouse_leave(hwnd);
        }
        match msg {
            WM_MOUSELEAVE => {
                // While a button is held the HUD hears of the mouse wherever it goes, and losing it
                // now would lose the press.
                if GetCapture() == hwnd {
                    HUD_LEAVE_HELD_BACK.store(true, Ordering::SeqCst);
                    return LRESULT(0);
                }
                // Restyling, resizing or (un)cloaking a sibling window can deliver WM_MOUSELEAVE
                // while the cursor never left the HUD. winit forwards it as `CursorLeft` but keeps
                // its cached cursor position, so no `CursorMoved` follows when the pointer is still
                // on the same pixel and egui-winit then drops the next button press on the floor.
                //
                // Held back once only: when the last move went to the window behind, Windows answers
                // the renewed request with another WM_MOUSELEAVE right away. Posted messages come
                // before input and painting, so going on like this would stop the HUD for good.
                if cursor_is_over(hwnd)
                    && !HUD_LEAVE_HELD_BACK.swap(true, Ordering::SeqCst)
                    && ask_for_mouse_leave(hwnd)
                {
                    return LRESULT(0);
                }
                HUD_CURSOR_UNPRIMED.store(true, Ordering::SeqCst);
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                if HUD_CURSOR_UNPRIMED.swap(false, Ordering::SeqCst) {
                    // Nudge by one pixel first: winit only reports a move when the position differs
                    // from the last one it saw, and a press without a known position is ignored.
                    let nudged = super::nudged_client_lparam(lparam.0);
                    let _ = DefSubclassProc(hwnd, WM_MOUSEMOVE, WPARAM(0), LPARAM(nudged));
                    if msg != WM_MOUSEMOVE {
                        let _ = DefSubclassProc(hwnd, WM_MOUSEMOVE, WPARAM(0), lparam);
                    }
                }
            }
            WM_NCDESTROY => {
                HUD_CURSOR_UNPRIMED.store(true, Ordering::SeqCst);
                let _ = RemoveWindowSubclass(hwnd, Some(hud_subclass_proc), uid);
            }
            _ => {}
        }
        let result = DefSubclassProc(hwnd, msg, wparam, lparam);
        if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            // The HUD is an immediate viewport that can only be painted from the main window's
            // frame. Wake the (possibly cloaked) main window directly so a press or release is
            // consumed right away even if the HUD's own paint request was coalesced.
            wake_window_paint(MAIN_HWND.load(Ordering::SeqCst));
        }
        result
    }

    /// Asks for a WM_MOUSELEAVE once the mouse is gone. It comes at once if Windows thinks it already is.
    fn ask_for_mouse_leave(hwnd: HWND) -> bool {
        let mut track = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        unsafe { TrackMouseEvent(&mut track).is_ok() }
    }

    fn cursor_is_over(hwnd: HWND) -> bool {
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt).is_ok() && WindowFromPoint(pt) == hwnd }
    }

    pub(super) fn apply_hud_window_style(hwnd: NativeWindowId, editable: bool) {
        if hwnd == 0 {
            return;
        }
        let h = HWND(hwnd as *mut c_void);
        unsafe {
            let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            ex |= WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
            if editable {
                ex &= !WS_EX_NOACTIVATE.0;
            } else {
                ex |= WS_EX_NOACTIVATE.0;
            }
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
            // Restyling with SWP_FRAMECHANGED can reset pointer tracking even without recreating the HWND.
            HUD_CURSOR_UNPRIMED.store(true, Ordering::SeqCst);
            let _ = SetWindowSubclass(h, Some(hud_subclass_proc), HUD_SUBCLASS_ID, editable as usize);
            let _ = SetWindowPos(
                h,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub(super) fn set_window_position_no_activate(
        hwnd: NativeWindowId,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        topmost: bool,
    ) {
        if hwnd == 0 {
            return;
        }
        let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd as *mut c_void),
                insert_after,
                x,
                y,
                w.max(1),
                h.max(1),
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    pub(super) fn move_window_no_activate(hwnd: NativeWindowId, x: i32, y: i32, topmost: bool) {
        if hwnd == 0 {
            return;
        }
        let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd as *mut c_void),
                insert_after,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    pub(super) fn window_monitor_work_area(hwnd: NativeWindowId) -> MonitorInfo {
        if hwnd != 0 {
            let h = HWND(hwnd as *mut c_void);
            let hmon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
            if !hmon.0.is_null() {
                if let Some(mut info) = monitor_info_from_handle(hmon) {
                    let dpi = unsafe { GetDpiForWindow(h) };
                    if dpi > 0 {
                        let old_s = info.scale_factor as f64;
                        let new_s = dpi as f32 / 96.0;
                        let ratio = old_s / new_s as f64;
                        info.work_area = ScreenRect::new(
                            info.work_area.x * ratio,
                            info.work_area.y * ratio,
                            info.work_area.width * ratio,
                            info.work_area.height * ratio,
                        );
                        info.scale_factor = new_s;
                    }
                    return info;
                }
            }
        }
        current_monitor_work_area()
    }

    pub(crate) fn is_shell_taskbar_hwnd(hwnd: HWND) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
        if len == 0 {
            return false;
        }
        let cls = from_wide_slice(&buf[..len.min(buf.len())]);
        super::is_shell_window_class(&cls)
    }

    pub(super) fn show_error_dialog(title: &str, message: &str) {
        let title_w = to_wide(title);
        let msg_w = to_wide(message);
        unsafe {
            let _ = MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    pub(super) fn confirm_error_dialog(title: &str, message: &str) -> bool {
        let title_w = to_wide(title);
        let msg_w = to_wide(message);
        unsafe {
            MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
            ) == IDYES
        }
    }

    fn monitor_info_from_handle(hmon: HMONITOR) -> Option<MonitorInfo> {
        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            szDevice: [0u16; 32],
        };
        let ok = unsafe {
            GetMonitorInfoW(hmon, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool()
        };
        if !ok {
            return None;
        }
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let scale_factor = if unsafe {
            GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
        }
        .is_ok()
            && dpi_x > 0
        {
            dpi_x as f32 / 96.0
        } else {
            1.0
        };
        let s = scale_factor as f64;
        let rc = info.monitorInfo.rcWork;
        let name = from_wide_slice(&info.szDevice);
        let id = if name.is_empty() {
            (hmon.0 as usize as u32).max(1)
        } else {
            fnv1a_32(&name)
        };
        Some(MonitorInfo {
            id,
            name,
            work_area: ScreenRect::new(
                rc.left as f64 / s,
                rc.top as f64 / s,
                (rc.right - rc.left) as f64 / s,
                (rc.bottom - rc.top) as f64 / s,
            ),
            scale_factor,
            is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
        })
    }

    unsafe extern "system" fn monitor_enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        if data.0 != 0 {
            let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
            if let Some(info) = monitor_info_from_handle(hmon) {
                list.push(info);
            }
        }
        BOOL(1)
    }

    pub(super) fn all_monitors() -> Vec<MonitorInfo> {
        let mut list = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(monitor_enum_proc),
                LPARAM(&mut list as *mut Vec<MonitorInfo> as isize),
            );
        }
        if list.is_empty() {
            list.push(default_monitor());
        }
        list
    }

    pub(super) fn current_monitor_work_area() -> MonitorInfo {
        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };
        monitor_at(pt.x, pt.y)
    }

    pub(super) fn monitor_at(x: i32, y: i32) -> MonitorInfo {
        let hmon = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY) };
        if !hmon.0.is_null() {
            if let Some(info) = monitor_info_from_handle(hmon) {
                return info;
            }
        }
        all_monitors()
            .into_iter()
            .find(|m| m.is_primary)
            .unwrap_or_else(default_monitor)
    }

    struct SearchState<'a> {
        needle: &'a str,
        self_pid: u32,
        match_self: bool,
        exact: bool,
        require_visible: bool,
        require_qingyu_exe: bool,
        found: Option<(HWND, u32)>,
    }

    unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut SearchState<'_>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        if state.match_self {
            if pid != state.self_pid {
                return BOOL(1);
            }
        } else if pid == state.self_pid {
            return BOOL(1);
        }
        if state.require_visible && !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf) as usize;
        if len > 0 {
            let title = from_wide_slice(&buf[..len.min(buf.len())]);
            let matched = if state.exact {
                title == state.needle
            } else {
                title.contains(state.needle)
            };
            if matched {
                if state.require_qingyu_exe {
                    let exe_ok = match open_process_query_limited(pid) {
                        Ok(h) => query_process_exe_basename(h.0)
                            .is_some_and(|b| b.eq_ignore_ascii_case("qingyu.exe")),
                        Err(access_denied) => {
                            // Under Win11 Administrator protection an elevated instance runs as
                            // another account; fall back to verifying winit's window class name.
                            if access_denied {
                                let mut cbuf = [0u16; 64];
                                let clen = GetClassNameW(hwnd, &mut cbuf) as usize;
                                from_wide_slice(&cbuf[..clen.min(cbuf.len())]) == "Window Class"
                            } else {
                                false
                            }
                        }
                    };
                    if !exe_ok {
                        return BOOL(1);
                    }
                }
                state.found = Some((hwnd, pid));
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    pub(super) fn find_own_window_by_title(title: &str) -> Option<NativeWindowId> {
        if title.is_empty() {
            return None;
        }
        let mut state = SearchState {
            needle: title,
            self_pid: unsafe { GetCurrentProcessId() },
            match_self: true,
            exact: true,
            require_visible: true,
            require_qingyu_exe: false,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_proc),
                LPARAM(&mut state as *mut SearchState<'_> as isize),
            );
        }
        state.found.map(|(h, _)| h.0 as NativeWindowId).filter(|&id| id != 0)
    }

    pub(super) fn focus_existing_window_by_title(exact_title: &str) -> bool {
        if exact_title.is_empty() {
            return false;
        }
        let mut state = SearchState {
            needle: exact_title,
            self_pid: unsafe { GetCurrentProcessId() },
            match_self: false,
            exact: true,
            require_visible: false,
            require_qingyu_exe: true,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_proc),
                LPARAM(&mut state as *mut SearchState<'_> as isize),
            );
        }
        if let Some((hwnd, pid)) = state.found {
            unsafe {
                // Delegate foreground permission and let the owning instance uncloak/show
                // itself without cross-process ShowWindow/SetForegroundWindow races.
                let _ = AllowSetForegroundWindow(pid);
                let msg = wm_show_main();
                if msg != 0 {
                    let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
                }
                return true;
            }
        }
        false
    }

    pub(super) fn shell_open(target: &str) -> Result<(), String> {
        let target_w = to_wide(target);
        let hinst = unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(target_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) > 32 {
            Ok(())
        } else {
            Err(qingyu_core::ui_text_fmt("无法打开目标（错误码 {0}）", &[&(hinst.0 as isize).to_string()]))
        }
    }

    pub(super) fn open_folder(path: &Path) -> Result<(), String> {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开文件夹：{0}", &[&e.to_string()]))
    }

    pub(super) fn set_app_autostart(enabled: bool) -> Result<(), String> {
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| qingyu_core::ui_text_fmt("无法获取当前可执行文件路径：{0}", &[&e.to_string()]))?;
            let quoted = quote_windows_arg(&exe.to_string_lossy())?;
            reg_write_string_hkcu(HKCU_RUN_SUBKEY, APP_AUTOSTART_VALUE, &quoted)
        } else {
            reg_delete_value_hkcu(HKCU_RUN_SUBKEY, APP_AUTOSTART_VALUE)
        }
    }

    pub(super) fn is_app_autostart_enabled() -> bool {
        reg_read_string_hkcu(HKCU_RUN_SUBKEY, APP_AUTOSTART_VALUE)
            .is_some_and(|v| !v.trim().is_empty())
    }

    pub(super) fn ambient_motion_allowed() -> bool {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };
        let mut animations = windows::Win32::Foundation::BOOL(1);
        let mut power = SYSTEM_POWER_STATUS::default();
        // SAFETY: both calls only write into the locals they are given, which have the documented types.
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(std::ptr::from_mut(&mut animations).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            let _ = GetSystemPowerStatus(&mut power);
        }
        const BATTERY_SAVER_ON: u8 = 1;
        animations.as_bool() && power.SystemStatusFlag != BATTERY_SAVER_ON
    }

    pub(super) fn system_prefers_dark() -> bool {
        reg_read_dword_hkcu(PERSONALIZE_SUBKEY, "AppsUseLightTheme") == Some(0)
    }
}

pub fn install_main_window_subclass(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::install_main_window_subclass(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn take_show_main_requested() -> bool {
    #[cfg(windows)]
    {
        imp::take_show_main_requested()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn request_hide_main_window(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::request_hide_main_window(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn request_show_main_window(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::request_show_main_window(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn wake_window_paint(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::wake_window_paint(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn enable_per_pixel_transparency(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::enable_per_pixel_transparency(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// For a new window with DirectComposition contents: Windows gives it a white sheet below them, which has to go.
pub fn prepare_see_through(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::prepare_see_through(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Whether the mouse reaches what lies behind the window instead of the window.
pub fn set_click_through(hwnd: NativeWindowId, on: bool) {
    #[cfg(windows)]
    imp::set_click_through(hwnd, on);
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

pub fn window_title(hwnd: NativeWindowId) -> String {
    #[cfg(windows)]
    {
        imp::window_title(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        String::new()
    }
}

/// Asks DWM for rounded corners plus a matching 1px border. Returns `false` when the OS does not
/// support it (Windows 10), in which case the window content has to paint its own outline.
pub fn apply_native_rounded_corners(
    hwnd: NativeWindowId,
    dark: bool,
    border_rgb: (u8, u8, u8),
) -> bool {
    #[cfg(windows)]
    {
        imp::apply_native_rounded_corners(hwnd, dark, border_rgb)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, dark, border_rgb);
        false
    }
}

pub fn disable_dwm_blur_behind(hwnd: NativeWindowId) {
    #[cfg(windows)]
    imp::disable_dwm_blur_behind(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn cursor_screen_pos_physical() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        imp::cursor_screen_pos_physical()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn window_rect_physical(hwnd: NativeWindowId) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        imp::window_rect_physical(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

/// Whether nobody can see the window at any of these points of its client area, in physical pixels: it is in the
/// tray, or other windows lie on top there.
pub fn is_covered(hwnd: NativeWindowId, points: &[(i32, i32)]) -> bool {
    #[cfg(windows)]
    {
        hwnd != 0 && imp::is_covered(hwnd, points)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, points);
        false
    }
}

/// Offset of the client area inside the window rect, in physical pixels.
pub fn client_offset_physical(hwnd: NativeWindowId) -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        imp::client_offset_physical(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

pub fn apply_hud_window_style(hwnd: NativeWindowId, editable: bool) {
    #[cfg(windows)]
    imp::apply_hud_window_style(hwnd, editable);
    #[cfg(not(windows))]
    let _ = (hwnd, editable);
}

pub fn set_window_position_no_activate(
    hwnd: NativeWindowId,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    topmost: bool,
) {
    #[cfg(windows)]
    imp::set_window_position_no_activate(hwnd, x, y, w, h, topmost);
    #[cfg(not(windows))]
    let _ = (hwnd, x, y, w, h, topmost);
}

pub fn move_window_no_activate(hwnd: NativeWindowId, x: i32, y: i32, topmost: bool) {
    #[cfg(windows)]
    imp::move_window_no_activate(hwnd, x, y, topmost);
    #[cfg(not(windows))]
    let _ = (hwnd, x, y, topmost);
}

pub fn window_monitor_work_area(hwnd: NativeWindowId) -> MonitorInfo {
    #[cfg(windows)]
    {
        imp::window_monitor_work_area(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        default_monitor()
    }
}

pub fn is_shell_taskbar_window(hwnd: usize) -> bool {
    #[cfg(windows)]
    {
        if hwnd == 0 {
            return false;
        }
        imp::is_shell_taskbar_hwnd(windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void))
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

#[cfg(windows)]
pub(crate) fn is_shell_taskbar_hwnd(hwnd: windows::Win32::Foundation::HWND) -> bool {
    imp::is_shell_taskbar_hwnd(hwnd)
}

pub fn show_error_dialog(title: &str, message: &str) {
    #[cfg(windows)]
    imp::show_error_dialog(title, message);
    #[cfg(not(windows))]
    eprintln!("{title}: {message}");
}

pub fn confirm_error_dialog(title: &str, message: &str) -> bool {
    #[cfg(windows)]
    {
        imp::confirm_error_dialog(title, message)
    }
    #[cfg(not(windows))]
    {
        eprintln!("{title}: {message}");
        false
    }
}

pub fn all_monitors() -> Vec<MonitorInfo> {
    #[cfg(windows)]
    {
        imp::all_monitors()
    }
    #[cfg(not(windows))]
    {
        vec![default_monitor()]
    }
}

pub fn current_monitor_work_area() -> MonitorInfo {
    #[cfg(windows)]
    {
        imp::current_monitor_work_area()
    }
    #[cfg(not(windows))]
    {
        default_monitor()
    }
}

/// Monitor that contains a point in physical pixels.
pub fn monitor_at(x: i32, y: i32) -> MonitorInfo {
    #[cfg(windows)]
    {
        imp::monitor_at(x, y)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        default_monitor()
    }
}

pub fn find_own_window_by_title(title: &str) -> Option<NativeWindowId> {
    #[cfg(windows)]
    {
        imp::find_own_window_by_title(title)
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

pub fn focus_existing_window_by_title(title_substr: &str) -> bool {
    #[cfg(windows)]
    {
        imp::focus_existing_window_by_title(title_substr)
    }
    #[cfg(not(windows))]
    {
        let _ = title_substr;
        false
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    let parsed = validate_open_url(url)?;
    #[cfg(windows)]
    {
        imp::shell_open(parsed.as_str())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(parsed.as_str())
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开链接：{0}", &[&e.to_string()]))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(parsed.as_str())
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开链接：{0}", &[&e.to_string()]))
    }
}

pub fn open_system_mic_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::shell_open("ms-settings:privacy-microphone")
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开系统麦克风设置：{0}", &[&e.to_string()]))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Err("当前平台暂不支持自动打开麦克风设置".to_string())
    }
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::open_folder(path)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开文件夹：{0}", &[&e.to_string()]))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| qingyu_core::ui_text_fmt("无法打开文件夹：{0}", &[&e.to_string()]))
    }
}

pub fn set_app_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::set_app_autostart(enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("开机自启仅在 Windows 上支持".to_string())
    }
}

pub fn is_app_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        imp::is_app_autostart_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        imp::system_prefers_dark()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Whether something may keep moving on its own. Not while "Animation effects" is off in Windows, nor on
/// battery saver. Asked every frame, so the answer is kept for two seconds.
pub fn ambient_motion_allowed() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match *last {
        Some((at, allowed)) if at.elapsed() < Duration::from_secs(2) => allowed,
        _ => {
            #[cfg(windows)]
            let allowed = imp::ambient_motion_allowed();
            #[cfg(not(windows))]
            let allowed = true;
            *last = Some((Instant::now(), allowed));
            allowed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_enforces_https_and_literal_loopback() {
        assert!(validate_open_url("https://github.com/cloveric/tarovoice").is_ok());
        assert!(validate_open_url("https://bailian.console.aliyun.com/?apiKey=1").is_ok());
        assert!(validate_open_url("http://127.0.0.1:8412/health").is_ok());
        assert!(validate_open_url("http://localhost:18412/health").is_ok());
        assert!(validate_open_url("http://[::1]:8412/health").is_ok());

        assert!(validate_open_url("http://example.com").is_err());
        assert!(validate_open_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(validate_open_url("javascript:alert(1)").is_err());
        assert!(validate_open_url("ms-settings:privacy-microphone").is_err());
        assert!(validate_open_url("http://127.1:8412/health").is_err());
        assert!(validate_open_url("http://2130706433:8412/health").is_err());
        assert!(validate_open_url("https://user:pass@example.com").is_err());
        assert!(validate_open_url("https://example.com\nfoo").is_err());
    }

    #[test]
    fn win32_raw_window_handle_extracts_hwnd() {
        let hwnd = std::num::NonZeroIsize::new(0x1234).unwrap();
        let raw = RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(hwnd));
        assert_eq!(window_handle_from_raw(raw), Some(0x1234));
    }

    #[test]
    fn shell_surfaces_are_never_dictation_targets() {
        for class in [
            "Shell_TrayWnd",
            "TopLevelWindowForOverflowXamlIsland",
            "XamlExplorerHostIslandWindow",
            "ForegroundStaging",
            "QingYuSystemTrayWindow",
        ] {
            assert!(is_shell_window_class(class), "{class}");
        }
        for class in ["Notepad", "CabinetWClass", "Chrome_WidgetWin_1", "ConsoleWindowClass", ""] {
            assert!(!is_shell_window_class(class), "{class}");
        }
    }

    #[test]
    fn nudged_cursor_position_moves_one_pixel_and_keeps_y() {
        let pack = |x: i16, y: i16| ((y as u16 as isize) << 16) | (x as u16 as isize);
        assert_eq!(nudged_client_lparam(pack(40, 12)), pack(39, 12));
        assert_eq!(nudged_client_lparam(pack(0, 12)), pack(1, 12));
        assert_eq!(nudged_client_lparam(pack(1, 0)), pack(0, 0));
        assert_eq!(nudged_client_lparam(pack(-3, 7)), pack(-2, 7));
    }

    #[test]
    fn frameless_window_resizes_by_its_edges_and_corners() {
        let hit = |x, y| resize_hit(x, y, 1000, 700, 5);
        assert_eq!((hit(0, 350), hit(999, 350)), (Some(10), Some(11)));
        assert_eq!((hit(500, 0), hit(500, 699)), (Some(12), Some(15)));
        assert_eq!((hit(0, 0), hit(999, 0)), (Some(13), Some(14)));
        assert_eq!((hit(0, 699), hit(999, 699)), (Some(16), Some(17)));
        // Corners reach 10 pixels along the edge, but not into the window.
        assert_eq!((hit(9, 2), hit(10, 2)), (Some(13), Some(12)));
        assert_eq!((hit(5, 5), hit(977, 24), hit(500, 350)), (None, None, None));
        assert_eq!((hit(-1, 350), hit(1000, 350)), (None, None));
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_monitor_fallback() {
        let mons = all_monitors();
        assert_eq!(mons.len(), 1);
        assert!(mons[0].is_primary);
        assert_eq!(mons[0].work_area.width, 1440.0);
        assert_eq!(mons[0].work_area.height, 900.0);
    }
}
