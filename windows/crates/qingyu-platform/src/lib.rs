pub mod audio;
pub mod clipboard;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod edit_observer;
pub mod hotkey;
pub mod injector;
pub mod local_service;
pub mod locale;
pub mod secrets;
pub mod tray;
pub mod updater;
pub mod window_style;

#[cfg(windows)]
pub(crate) mod win_util;

pub use audio::{AudioLevelSample, AudioRecorder, MicPermissionStatus, RecordedAudio};
pub use clipboard::{system_clipboard, Clipboard, ClipboardContents, ClipboardMark, ClipboardWatch, MemoryClipboard};
pub use edit_observer::EditObserver;
pub use hotkey::{HotkeyEvent, HotkeyManager};
pub use injector::{CaretRange, FocusSnapshot, InjectionOutcome, TextInjector};
pub use local_service::{LocalServiceController, LocalServiceStatus};
pub use locale::{computer_name, system_ui_languages};
pub use secrets::{default_secret_store, is_persistent_store_available, MemberVault, WindowsCredentialStore};
pub use tray::{
    clear_tray_captured_window, last_external_foreground_window, take_tray_captured_window,
    SingleInstanceGuard, SystemTray, TrayEvent,
};
pub use updater::{current_process_id, detect_windows_install_dir, launch_windows_silent_installer};
pub use window_style::{
    all_monitors, apply_hud_window_style, apply_native_rounded_corners,
    client_offset_physical, confirm_error_dialog, current_monitor_work_area, monitor_at,
    cursor_screen_pos_physical, disable_dwm_blur_behind, enable_per_pixel_transparency,
    find_own_window_by_title, is_covered, focus_existing_window_by_title, install_main_window_subclass,
    is_app_autostart_enabled, is_shell_taskbar_window, move_window_no_activate, open_folder,
    open_system_mic_settings, open_url, request_hide_main_window, request_show_main_window,
    prepare_see_through, set_app_autostart, set_click_through, set_window_position_no_activate, show_error_dialog, ambient_motion_allowed, system_prefers_dark,
    take_show_main_requested, wake_window_paint, window_handle_from_raw, window_monitor_work_area,
    window_rect_physical, window_title, MonitorInfo, NativeWindowId,
};

pub const INJECTED_EVENT_MARKER: usize = 0x5159_5531;

/// Quotes a single argument following Windows `CommandLineToArgvW` / `CreateProcessW` rules.
/// Rejects embedded NUL or line-break control characters so callers cannot smuggle arguments
/// into a registry `Run` command line.
pub(crate) fn quote_windows_arg(arg: &str) -> Result<String, String> {
    if arg.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
        return Err(qingyu_core::ui_text("路径或参数包含非法控制字符"));
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('"');
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_handles_are_send_sync() {
        assert_send_sync::<AudioRecorder>();
        assert_send_sync::<HotkeyManager>();
        assert_send_sync::<TextInjector>();
        assert_send_sync::<WindowsCredentialStore>();
        assert_send_sync::<SystemTray>();
        assert_send_sync::<SingleInstanceGuard>();
    }

    #[test]
    fn quote_windows_arg_handles_spaces_quotes_and_trailing_slashes() {
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\QingYu\QingYu.exe").unwrap(),
            r#""C:\Program Files\QingYu\QingYu.exe""#
        );
        assert_eq!(
            quote_windows_arg(r"C:\Models\Qwen3-ASR\").unwrap(),
            r#""C:\Models\Qwen3-ASR\\""#
        );
        assert_eq!(
            quote_windows_arg(r#"a\"b"#).unwrap(),
            r#""a\\\"b""#
        );
        assert!(quote_windows_arg("bad\0path").is_err());
        assert!(quote_windows_arg("bad\npath").is_err());
        assert!(quote_windows_arg("bad\rpath").is_err());
    }
}
