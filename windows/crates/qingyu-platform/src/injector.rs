use qingyu_core::{FocusTarget, TerminalPaste};

/// Only match the executable. A browser title can contain an arbitrary terminal name.
#[cfg(any(windows, test))]
fn paste_plan(executable: &str, preferred: TerminalPaste) -> (TerminalPaste, u64) {
    let name = executable.to_ascii_lowercase();
    let terminal = matches!(name.as_str(),
        "windowsterminal.exe" | "windowsterminalpreview.exe" | "wt.exe" | "conhost.exe" |
        "openconsole.exe" | "powershell.exe" | "pwsh.exe" | "cmd.exe" | "mintty.exe" |
        "putty.exe" | "kitty.exe" | "wezterm-gui.exe" | "alacritty.exe" | "tabby.exe" |
        "securecrt.exe" | "xshell.exe" | "mobaxterm.exe" | "termius.exe" |
        "finalshell.exe" | "windterm.exe" | "rustdesk.exe" | "mstsc.exe" | "msrdc.exe");
    if terminal { (preferred, 1500) } else { (TerminalPaste::CtrlV, NORMAL_RESTORE_MS) }
}

#[cfg(any(windows, test))]
const NORMAL_RESTORE_MS: u64 = 450;

/// `CF_UNICODETEXT` uses CR-LF, and classic text boxes show a bare LF as nothing at all.
/// Terminals get the text unchanged: there a line ending can run a command.
#[cfg(any(windows, test))]
fn clipboard_line_endings(text: &str, terminal: bool) -> std::borrow::Cow<'_, str> {
    if terminal || !text.contains('\n') {
        return text.into();
    }
    text.replace("\r\n", "\n").replace('\n', "\r\n").into()
}

/// Formats worth putting back after a paste. Each is a plain block of memory that keeps its meaning
/// without the program that copied it. Handles (bitmaps, metafiles) and OLE objects do not, but
/// Windows rebuilds a bitmap from `CF_DIB` by itself.
#[cfg(any(windows, test))]
fn restorable_format(id: u32, name: &str) -> bool {
    const CF_DIB: u32 = 8;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const CF_LOCALE: u32 = 16;
    const CF_DIBV5: u32 = 17;
    matches!(id, CF_DIB | CF_UNICODETEXT | CF_HDROP | CF_LOCALE | CF_DIBV5)
        || (id >= 0xC000
            && matches!(
                name,
                "HTML Format" | "Rich Text Format" | "Csv" | "XML Spreadsheet" | "PNG" | "JFIF" | "GIF"
                    | "image/svg+xml" | "Preferred DropEffect" | "Shell IDList Array" | "FileNameW"
                    | "UniformResourceLocatorW" | "ExcludeClipboardContentFromMonitorProcessing"
                    | "Clipboard Viewer Ignore" | "Chromium Web Custom MIME Data Format"
            ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaretRange {
    pub location: usize,
    pub length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub target: FocusTarget,
    pub is_password: bool,
    pub element_runtime_id: Option<Vec<i32>>,
    pub caret: Option<CaretRange>,
    pub hwnd: usize,
    pub is_elevated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InjectionOutcome {
    PasteRequested {
        can_undo: bool,
        inserted_utf16_len: usize,
        expected_after_caret: Option<CaretRange>,
        target: FocusSnapshot,
    },
    CopiedOnly(String),
    FocusMismatch,
    ClipboardChanged,
    NoPermission(String),
    PasswordField,
    Failed(String),
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TextInjector;

#[allow(dead_code)]
fn compute_expected_after_caret(
    before: Option<CaretRange>,
    inserted_utf16_len: usize,
) -> Option<CaretRange> {
    before.map(|c| CaretRange {
        location: c.location.saturating_add(inserted_utf16_len),
        length: 0,
    })
}

#[allow(dead_code)]
fn runtime_ids_conflict(a: &Option<Vec<i32>>, b: &Option<Vec<i32>>) -> bool {
    matches!((a, b), (Some(lhs), Some(rhs)) if lhs != rhs)
}

#[allow(dead_code)]
fn caret_matches_undo(current: Option<CaretRange>, want: CaretRange) -> bool {
    current.is_some_and(|c| c.location == want.location && c.length == want.length)
}

#[cfg(windows)]
pub(crate) use imp::{field_reader, mask_alt_menu, WindowsClipboard};

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use qingyu_core::{ui_text, FocusTarget, SharedClip, TerminalPaste};
    use windows::core::{w, Interface, PCWSTR};
    use windows::Win32::Foundation::{
        GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, RPC_E_CHANGED_MODE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW,
        GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Ole::{
        CF_UNICODETEXT, SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetElemsize,
        SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype, SafeArrayUnaccessData,
    };
    use windows::Win32::System::Variant::VT_I4;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
        TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
        UIA_TextPatternId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
        VK_RSHIFT, VK_RWIN, VK_V, VK_Z, VK_SHIFT, VK_INSERT, KEYEVENTF_EXTENDEDKEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    use super::{
        caret_matches_undo, compute_expected_after_caret, runtime_ids_conflict, CaretRange,
        FocusSnapshot, InjectionOutcome,
    };
    use crate::clipboard::{Clipboard, ClipboardContents, ClipboardMark};
    use crate::win_util::{
        from_wide_slice, open_process_query_limited, process_exe_basename_if_alive,
        query_process_exe_basename, to_wide,
    };
    use crate::INJECTED_EVENT_MARKER;

    const MAX_CARET_PROBE_CHARS: i32 = 100_000;

    /// What the user had copied: (format, bytes) in the order the program offered them.
    type SavedClipboard = Arc<Vec<(u32, Vec<u8>)>>;
    static PENDING_RESTORE: OnceLock<Mutex<Option<(u32, SavedClipboard)>>> = OnceLock::new();
    const MAX_SAVED_BYTES: usize = 64 * 1024 * 1024;
    const MAX_SAVE_TIME: Duration = Duration::from_millis(400);

    /// Held while dictation or the shared clipboard works on the contents, so that neither gets in the way of the other.
    static IN_USE: Mutex<()> = Mutex::new(());

    /// 清语 put it there itself. 1: dictation takes it away again in a moment.
    const OWN_TEXT: PCWSTR = w!("TaroVoice Own Text");

    fn pending_restore() -> &'static Mutex<Option<(u32, SavedClipboard)>> {
        PENDING_RESTORE.get_or_init(|| Mutex::new(None))
    }

    struct ComGuard(bool);

    impl ComGuard {
        fn init_sta() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            // Only uninitialize when CoInitializeEx returned S_OK or S_FALSE.
            // Never uninitialize on RPC_E_CHANGED_MODE (thread already MTA).
            Self(hr.is_ok() && hr != RPC_E_CHANGED_MODE)
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    struct ClipboardGuard;

    impl ClipboardGuard {
        fn open() -> Result<Self, String> {
            for attempt in 0..5 {
                if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
                    return Ok(Self);
                }
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            let err = unsafe { GetLastError() };
            Err(qingyu_core::ui_text_fmt("无法打开剪贴板（错误码 {0}）", &[&err.0.to_string()]))
        }
    }

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    fn read_runtime_id(elem: &IUIAutomationElement) -> Option<Vec<i32>> {
        let psa = unsafe { elem.GetRuntimeId() }.ok()?;
        if psa.is_null() {
            return None;
        }
        struct SafeArrayGuard(*mut windows::Win32::System::Com::SAFEARRAY);
        impl Drop for SafeArrayGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        let _ = SafeArrayDestroy(self.0);
                    }
                }
            }
        }
        let _guard = SafeArrayGuard(psa);
        unsafe {
            let vt = SafeArrayGetVartype(psa).ok()?;
            if vt != VT_I4 || SafeArrayGetElemsize(psa) != std::mem::size_of::<i32>() as u32 {
                return None;
            }
            let lbound = SafeArrayGetLBound(psa, 1).ok()?;
            let ubound = SafeArrayGetUBound(psa, 1).ok()?;
            if ubound < lbound {
                return Some(Vec::new());
            }
            let count = (ubound - lbound + 1) as usize;
            if count > 256 {
                return None;
            }
            let mut data: *mut c_void = std::ptr::null_mut();
            SafeArrayAccessData(psa, &mut data).ok()?;
            let out = if data.is_null() {
                None
            } else {
                Some(std::slice::from_raw_parts(data as *const i32, count).to_vec())
            };
            let _ = SafeArrayUnaccessData(psa);
            out
        }
    }

    /// Reads only selection offset metadata via UIA `TextPattern` without ever reading field text.
    fn read_caret_range(elem: &IUIAutomationElement) -> Option<CaretRange> {
        let pattern: IUIAutomationTextPattern =
            unsafe { elem.GetCurrentPatternAs(UIA_TextPatternId) }.ok()?;
        let selections = unsafe { pattern.GetSelection() }.ok()?;
        let len = unsafe { selections.Length() }.ok()?;
        if len < 1 {
            return None;
        }
        let active = unsafe { selections.GetElement(0) }.ok()?;
        let doc = unsafe { pattern.DocumentRange() }.ok()?;

        let probe_start = unsafe { active.Clone() }.ok()?;
        let moved_start = unsafe {
            probe_start.MoveEndpointByUnit(
                TextPatternRangeEndpoint_Start,
                TextUnit_Character,
                -MAX_CARET_PROBE_CHARS,
            )
        }
        .ok()?;
        // Confirm we reached document start so huge documents never yield a truncated offset.
        let at_start = unsafe {
            probe_start.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &doc,
                TextPatternRangeEndpoint_Start,
            )
        }
        .ok()?;
        if at_start != 0 || moved_start > 0 {
            return None;
        }
        let location = moved_start.unsigned_abs() as usize;

        let cmp_sel = unsafe {
            active.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &active,
                TextPatternRangeEndpoint_End,
            )
        }
        .ok()?;
        let length = if cmp_sel == 0 {
            0
        } else {
            let probe_end = unsafe { active.Clone() }.ok()?;
            let moved_end = unsafe {
                probe_end.MoveEndpointByUnit(
                    TextPatternRangeEndpoint_End,
                    TextUnit_Character,
                    -MAX_CARET_PROBE_CHARS,
                )
            }
            .ok()?;
            let end_at_start = unsafe {
                probe_end.CompareEndpoints(
                    TextPatternRangeEndpoint_End,
                    &doc,
                    TextPatternRangeEndpoint_Start,
                )
            }
            .ok()?;
            if end_at_start != 0 || moved_end > 0 {
                return None;
            }
            (moved_end.unsigned_abs() as usize).saturating_sub(location)
        };
        Some(CaretRange { location, length })
    }

    // The old client uses an MSAA proxy for standard Edit controls, losing TextPattern.
    fn automation_client() -> Option<IUIAutomation> {
        unsafe {
            let client: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                .ok()?;
            // This runs before recording starts. The defaults let an app that hangs block it for 20 s.
            if let Ok(limits) = client.cast::<IUIAutomation2>() {
                let _ = limits.SetConnectionTimeout(500);
                let _ = limits.SetTransactionTimeout(1_000);
            }
            Some(client)
        }
    }

    fn query_uia_focus() -> (bool, Option<Vec<i32>>, Option<CaretRange>) {
        let _com = ComGuard::init_sta();
        let Some(uia) = automation_client() else { return (false, None, None) };
        let Ok(elem) = (unsafe { uia.GetFocusedElement() }) else {
            return (false, None, None);
        };
        let is_password = unsafe { elem.CurrentIsPassword() }
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let runtime_id = read_runtime_id(&elem);
        let caret = if is_password {
            None
        } else {
            read_caret_range(&elem).or_else(|| draft::legacy_caret(&elem))
        };
        (is_password, runtime_id, caret)
    }

    pub(super) fn capture_focus() -> Option<FocusSnapshot> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        capture_focus_inner(hwnd, true)
    }

    pub(super) fn capture_focus_for_hwnd(raw_hwnd: usize) -> Option<FocusSnapshot> {
        if raw_hwnd == 0 {
            return None;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let fg = unsafe { GetForegroundWindow() };
        capture_focus_inner(hwnd, fg == hwnd)
    }

    fn capture_focus_inner(hwnd: HWND, is_foreground: bool) -> Option<FocusSnapshot> {
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 {
            return None;
        }

        let self_elevated = crate::win_util::is_current_process_elevated();
        let (bundle_id, is_elevated) = match open_process_query_limited(pid) {
            Ok(handle) => {
                let base = query_process_exe_basename(handle.0).unwrap_or_default();
                let target_elevated = match crate::win_util::is_process_elevated(handle.0) {
                    Ok(v) => v,
                    Err(access_denied) => access_denied,
                };
                (base, target_elevated && !self_elevated)
            }
            Err(access_denied) => (String::new(), access_denied && !self_elevated),
        };

        let mut title_buf = [0u16; 512];
        let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) } as usize;
        let window_title = from_wide_slice(&title_buf[..title_len.min(title_buf.len())]);
        let app_name = if !window_title.trim().is_empty() {
            window_title
        } else if !bundle_id.is_empty() {
            bundle_id
                .strip_suffix(".exe")
                .unwrap_or(&bundle_id)
                .to_string()
        } else {
            ui_text("当前应用")
        };

        let (is_password, element_runtime_id, caret) = if is_foreground {
            query_uia_focus()
        } else {
            (false, None, None)
        };
        Some(FocusSnapshot {
            target: FocusTarget::new(pid as i32, bundle_id, app_name),
            is_password,
            element_runtime_id,
            caret,
            hwnd: hwnd.0 as usize,
            is_elevated,
        })
    }

    mod draft {
        include!("inline_preview.rs");
    }
    pub(super) use draft::replace_draft;

    mod fields {
        include!("field_reader.rs");
    }
    pub(crate) use fields::field_reader;

    pub(super) fn foreground_hwnd() -> usize {
        unsafe { GetForegroundWindow() }.0 as usize
    }

    pub(super) fn activate_window(hwnd: usize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let h = HWND(hwnd as *mut c_void);
        unsafe {
            if !IsWindow(h).as_bool() {
                return false;
            }
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h).as_bool()
        }
    }

    /// The clipboard must be open.
    fn read_open_clipboard(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
        let handle = unsafe { GetClipboardData(format) }.ok()?;
        if handle.0.is_null() {
            return None;
        }
        let hglobal = HGLOBAL(handle.0);
        let len = unsafe { GlobalSize(hglobal) };
        if len > max_bytes {
            return None;
        }
        let ptr = unsafe { GlobalLock(hglobal) } as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        unsafe {
            let _ = GlobalUnlock(hglobal);
        }
        Some(bytes)
    }

    fn read_clipboard_text() -> Option<String> {
        let _guard = ClipboardGuard::open().ok()?;
        read_open_text(usize::MAX)
    }

    fn read_open_text(max_bytes: usize) -> Option<String> {
        let bytes = read_open_clipboard(CF_UNICODETEXT.0 as u32, max_bytes)?;
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_ne_bytes([b[0], b[1]])).collect();
        Some(from_wide_slice(&units))
    }

    /// Everything that can be put back. Empty when there is nothing, so the dictated text gets removed.
    fn save_clipboard() -> Option<SavedClipboard> {
        let _guard = ClipboardGuard::open().ok()?;
        let started = Instant::now();
        let mut saved = Vec::new();
        let mut room = MAX_SAVED_BYTES;
        let mut format = 0;
        loop {
            format = unsafe { EnumClipboardFormats(format) };
            // Some programs only produce the data when asked, which can take long.
            if format == 0 || started.elapsed() > MAX_SAVE_TIME {
                break;
            }
            let mut name = [0u16; 128];
            let len = if format >= 0xC000 { unsafe { GetClipboardFormatNameW(format, &mut name) } } else { 0 };
            if !super::restorable_format(format, &from_wide_slice(&name[..len.max(0) as usize])) {
                continue;
            }
            if let Some(bytes) = read_open_clipboard(format, room) {
                room -= bytes.len();
                saved.push((format, bytes));
            }
        }
        // Slow or oversized content must not cost the user the plain text that was saved before.
        let text = CF_UNICODETEXT.0 as u32;
        if !saved.iter().any(|(format, _)| *format == text) {
            saved.extend(read_open_clipboard(text, room).map(|bytes| (text, bytes)));
        }
        Some(Arc::new(saved))
    }

    fn restore_if_unchanged(previous: &SavedClipboard, seq: u32) {
        // Check under the clipboard lock, including after retries to open a busy clipboard.
        if let Ok(_guard) = ClipboardGuard::open() {
            if unsafe { GetClipboardSequenceNumber() } == seq && unsafe { EmptyClipboard() }.is_ok() {
                for (format, bytes) in previous.iter() {
                    let _ = set_open_clipboard(*format, bytes);
                }
                // It is in the clipboard history already, if it was allowed there.
                if !previous.is_empty() {
                    keep_out_of_clipboard_history(false);
                }
            }
        }
    }

    /// Dictated text that stays on the clipboard for a moment should not pile up in Win+V, sync to
    /// other devices or reach clipboard managers. The marks are documented by Microsoft.
    fn keep_out_of_clipboard_history(temporary: bool) {
        mark(w!("CanIncludeInClipboardHistory"), 0);
        mark(w!("CanUploadToCloudClipboard"), 0);
        if temporary {
            mark(w!("ExcludeClipboardContentFromMonitorProcessing"), 0);
        }
        mark(OWN_TEXT, temporary.into());
    }

    fn mark(name: PCWSTR, value: u32) {
        let format = unsafe { RegisterClipboardFormatW(name) };
        if format != 0 {
            let _ = set_open_clipboard(format, &value.to_ne_bytes());
        }
    }

    /// Whether the mark is there, and whether it says yes.
    fn read_mark(name: PCWSTR) -> Option<bool> {
        let format = unsafe { RegisterClipboardFormatW(name) };
        unsafe { IsClipboardFormatAvailable(format) }.ok()?;
        Some(read_open_clipboard(format, 1024).is_some_and(|value| value.iter().any(|byte| *byte != 0)))
    }

    fn write_open_clipboard(text: &str) -> Result<(), String> {
        unsafe { EmptyClipboard() }.map_err(|e| qingyu_core::ui_text_fmt("清空剪贴板失败：{0}", &[&e.to_string()]))?;
        let bytes: Vec<u8> = to_wide(text).iter().flat_map(|unit| unit.to_ne_bytes()).collect();
        set_open_clipboard(CF_UNICODETEXT.0 as u32, &bytes)
    }

    fn set_open_clipboard(format: u32, bytes: &[u8]) -> Result<(), String> {
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }
            .map_err(|e| qingyu_core::ui_text_fmt("分配剪贴板内存失败：{0}", &[&e.to_string()]))?;
        let ptr = unsafe { GlobalLock(hmem) } as *mut u8;
        if ptr.is_null() {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err(qingyu_core::ui_text("锁定剪贴板内存失败"));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(hmem);
        }
        if let Err(e) = unsafe { SetClipboardData(format, HANDLE(hmem.0)) } {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err(qingyu_core::ui_text_fmt("写入剪贴板失败：{0}", &[&e.to_string()]));
        }
        Ok(())
    }

    /// `own`: not something the owner copied, so it stays on this computer.
    pub(super) fn copy_to_clipboard(text: &str, own: bool) -> Result<(), String> {
        if let Ok(mut g) = pending_restore().lock() {
            *g = None;
        }
        let _guard = ClipboardGuard::open()?;
        write_open_clipboard(&super::clipboard_line_endings(text, false))?;
        if own {
            mark(OWN_TEXT, 0);
        }
        Ok(())
    }

    pub(crate) struct WindowsClipboard;

    impl Clipboard for WindowsClipboard {
        fn sequence(&self) -> u32 {
            unsafe { GetClipboardSequenceNumber() }
        }

        fn read(&self) -> Option<ClipboardContents> {
            /// Twice the longest text that is shared, in UTF-16.
            const MAX_BYTES: usize = 4 * SharedClip::LONGEST;
            let _free = IN_USE.try_lock().ok()?;
            let _guard = ClipboardGuard::open().ok()?;
            let there = |name| read_mark(name).is_some();
            let mark = match read_mark(OWN_TEXT) {
                Some(true) => ClipboardMark::Borrowed,
                Some(false) => ClipboardMark::Ours,
                None if there(w!("ExcludeClipboardContentFromMonitorProcessing"))
                    || there(w!("Clipboard Viewer Ignore"))
                    || read_mark(w!("CanIncludeInClipboardHistory")) == Some(false)
                    || read_mark(w!("CanUploadToCloudClipboard")) == Some(false) =>
                {
                    ClipboardMark::Secret
                }
                None => ClipboardMark::None,
            };
            let (mut text, mut apps) = (None, Vec::new());
            if mark == ClipboardMark::None {
                // The program may only write the text now. That counts as a change too.
                text = read_open_text(MAX_BYTES);
                let app = |window: HWND| {
                    let mut pid = 0;
                    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
                    process_exe_basename_if_alive(pid)
                };
                apps.extend(app(unsafe { GetForegroundWindow() }));
                apps.extend(unsafe { GetClipboardOwner() }.ok().and_then(app));
            }
            Some(ClipboardContents { sequence: self.sequence(), mark, text, apps })
        }

        fn write(&self, text: &str, sequence: u32) -> bool {
            let Ok(_free) = IN_USE.try_lock() else { return false };
            let Ok(_guard) = ClipboardGuard::open() else { return false };
            if self.sequence() != sequence || write_open_clipboard(&super::clipboard_line_endings(text, false)).is_err() {
                return false;
            }
            mark(w!("CanUploadToCloudClipboard"), 0);
            mark(OWN_TEXT, 0);
            true
        }
    }

    fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: (if key_up { KEYEVENTF_KEYUP } else { Default::default() })
                        | if vk == VK_INSERT { KEYEVENTF_EXTENDEDKEY } else { Default::default() },
                    time: 0,
                    dwExtraInfo: INJECTED_EVENT_MARKER,
                },
            },
        }
    }

    pub(crate) fn mask_alt_menu() {
        // A balanced, unassigned virtual key makes this a chord to the
        // receiving app. It does not type a character or release Alt.
        let mask = VIRTUAL_KEY(0xE8);
        let keys = [key_input(mask, false), key_input(mask, true)];
        unsafe {
            let size = std::mem::size_of::<INPUT>() as i32;
            if SendInput(&keys, size) == 1 {
                let _ = SendInput(&keys[1..], size);
            }
        }
    }

    fn release_held_modifiers() {
        const MODS: [VIRTUAL_KEY; 8] = [
            VK_LMENU,
            VK_RMENU,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LWIN,
            VK_RWIN,
            VK_LCONTROL,
            VK_RCONTROL,
        ];
        let held = MODS.into_iter().filter(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0);
        let inputs: Vec<_> = held.map(|vk| key_input(vk, true)).collect();
        if inputs.iter().any(|i| matches!(unsafe { i.Anonymous.ki.wVk }, VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN)) {
            // Otherwise this release opens the app's menu or Start, and the paste goes there.
            mask_alt_menu();
        }
        if !inputs.is_empty() {
            unsafe {
                let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        }
    }

    fn send_chord(keys: &[VIRTUAL_KEY]) -> bool {
        let inputs: Vec<_> = keys.iter().map(|&key| key_input(key, false))
            .chain(keys.iter().rev().map(|&key| key_input(key, true))).collect();
        let size = std::mem::size_of::<INPUT>() as i32;
        let sent = unsafe { SendInput(&inputs, size) } as usize;
        if sent == inputs.len() { return true; }
        // In a partial dispatch only release keys that were actually pressed.
        let held = sent.min(inputs.len().saturating_sub(sent));
        if held > 0 {
            unsafe { SendInput(&inputs[inputs.len() - held..], size); }
        }
        false
    }

    pub(super) fn paste_text(
        text: &str,
        expected: Option<&FocusSnapshot>,
        restore_clipboard: bool,
        terminal_paste: TerminalPaste,
    ) -> InjectionOutcome {
        let current = capture_focus();
        let target_snap = if let Some(exp) = expected {
            if exp.is_elevated {
                let _ = copy_to_clipboard(text, true);
                return InjectionOutcome::NoPermission(ui_text(
                    "目标窗口为管理员权限，已复制到剪贴板，请手动 Ctrl+V 粘贴。",
                ));
            }
            if exp.is_password {
                return InjectionOutcome::PasswordField;
            }
            let Some(cur) = current else {
                return InjectionOutcome::FocusMismatch;
            };
            if cur.is_elevated {
                let _ = copy_to_clipboard(text, true);
                return InjectionOutcome::NoPermission(ui_text(
                    "目标窗口为管理员权限，已复制到剪贴板，请手动 Ctrl+V 粘贴。",
                ));
            }
            if cur.is_password {
                return InjectionOutcome::PasswordField;
            }
            if cur.hwnd != exp.hwnd || cur.target.pid != exp.target.pid {
                return InjectionOutcome::FocusMismatch;
            }
            if runtime_ids_conflict(&exp.element_runtime_id, &cur.element_runtime_id) {
                return InjectionOutcome::FocusMismatch;
            }
            if let (Some(a), Some(b)) = (exp.caret, cur.caret) {
                if a != b {
                    return InjectionOutcome::FocusMismatch;
                }
            }
            cur
        } else {
            let Some(cur) = current else {
                return InjectionOutcome::Failed(ui_text("无法获取当前前台窗口"));
            };
            if cur.is_elevated {
                let _ = copy_to_clipboard(text, true);
                return InjectionOutcome::NoPermission(ui_text(
                    "目标窗口为管理员权限，已复制到剪贴板，请手动 Ctrl+V 粘贴。",
                ));
            }
            if cur.is_password {
                return InjectionOutcome::PasswordField;
            }
            cur
        };

        let (shortcut, delay_ms) = super::paste_plan(&target_snap.target.bundle_id, terminal_paste);
        let terminal = delay_ms > super::NORMAL_RESTORE_MS;
        let clip_text = super::clipboard_line_endings(text, terminal);
        let _in_use = IN_USE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let initial_seq = unsafe { GetClipboardSequenceNumber() };
        let saved = if restore_clipboard {
            let prior = pending_restore()
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .filter(|(seq, _)| *seq == initial_seq)
                .map(|(_, s)| s);
            prior.or_else(save_clipboard)
        } else {
            if let Ok(mut g) = pending_restore().lock() {
                *g = None;
            }
            None
        };

        {
            let _guard = match ClipboardGuard::open() {
                Ok(guard) => guard,
                Err(err) => return InjectionOutcome::Failed(err),
            };
            if unsafe { GetClipboardSequenceNumber() } != initial_seq {
                return InjectionOutcome::ClipboardChanged;
            }
            if let Err(err) = write_open_clipboard(&clip_text) {
                return InjectionOutcome::Failed(err);
            }
            if restore_clipboard {
                keep_out_of_clipboard_history(true);
            } else {
                mark(OWN_TEXT, 0);
            }
        }
        // CloseClipboard finalizes synthesized formats and may bump the sequence.
        // Check the actual text too: a different copy can win just after close.
        let seq = unsafe { GetClipboardSequenceNumber() };
        if read_clipboard_text().as_deref() != Some(&*clip_text) || unsafe { GetClipboardSequenceNumber() } != seq {
            return InjectionOutcome::ClipboardChanged;
        }

        let keys: &[VIRTUAL_KEY] = match shortcut {
            TerminalPaste::CtrlV => &[VK_CONTROL, VK_V],
            TerminalPaste::CtrlShiftV => &[VK_CONTROL, VK_SHIFT, VK_V],
            TerminalPaste::ShiftInsert => &[VK_SHIFT, VK_INSERT],
        };
        release_held_modifiers();
        if unsafe { GetForegroundWindow() }.0 as usize != target_snap.hwnd {
            if let Some(prev) = saved { restore_if_unchanged(&prev, seq); }
            return InjectionOutcome::FocusMismatch;
        }
        if unsafe { GetClipboardSequenceNumber() } != seq {
            return InjectionOutcome::ClipboardChanged;
        }
        if !send_chord(keys) {
            return InjectionOutcome::NoPermission(ui_text("已复制到剪贴板，请手动粘贴。"));
        }

        if let Some(prev) = saved {
            if let Ok(mut g) = pending_restore().lock() {
                *g = Some((seq, prev.clone()));
            }
            let _ = std::thread::Builder::new()
                .name("qingyu-clip-restore".to_string())
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    let should_restore = pending_restore()
                        .lock()
                        .ok()
                        .map(|mut g| {
                            if g.as_ref().is_some_and(|(s, _)| *s == seq) {
                                *g = None;
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if should_restore {
                        restore_if_unchanged(&prev, seq);
                    }
                });
        }

        let inserted_utf16_len = text.encode_utf16().count();
        let base_caret = expected.and_then(|s| s.caret).or(target_snap.caret);
        let expected_after_caret = compute_expected_after_caret(base_caret, inserted_utf16_len);
        let can_undo = expected_after_caret.is_some() && inserted_utf16_len > 0;
        InjectionOutcome::PasteRequested {
            can_undo,
            inserted_utf16_len,
            expected_after_caret,
            target: target_snap,
        }
    }

    pub(super) fn undo_last(
        expected: &FocusSnapshot,
        expected_after_caret: Option<CaretRange>,
    ) -> Result<bool, String> {
        // Never send a blind Ctrl+Z without a verified post-paste caret offset.
        let Some(want) = expected_after_caret else {
            return Ok(false);
        };
        let Some(cur) = capture_focus() else {
            return Ok(false);
        };
        if cur.is_password || cur.is_elevated {
            return Ok(false);
        }
        if cur.hwnd != expected.hwnd
            || cur.target.pid != expected.target.pid
            || !expected.target.matches(Some(&cur.target))
        {
            return Ok(false);
        }
        if runtime_ids_conflict(&expected.element_runtime_id, &cur.element_runtime_id) {
            return Ok(false);
        }
        if !caret_matches_undo(cur.caret, CaretRange { location: want.location, length: 0 }) {
            return Ok(false);
        }
        if unsafe { GetForegroundWindow() }.0 as usize != expected.hwnd {
            return Ok(false);
        }
        release_held_modifiers();
        Ok(send_chord(&[VK_CONTROL, VK_Z]))
    }
}

impl TextInjector {
    pub fn new() -> Self {
        Self
    }

    pub fn self_bundle_id() -> &'static str {
        if cfg!(windows) {
            "qingyu.exe"
        } else {
            "com.tarobird.qingyu"
        }
    }

    pub fn capture_focus() -> Option<FocusSnapshot> {
        #[cfg(windows)]
        {
            imp::capture_focus()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn capture_focus_for_hwnd(hwnd: usize) -> Option<FocusSnapshot> {
        #[cfg(windows)]
        {
            imp::capture_focus_for_hwnd(hwnd)
        }
        #[cfg(not(windows))]
        {
            let _ = hwnd;
            None
        }
    }

    pub fn is_process_alive(pid: i32) -> bool {
        if pid <= 0 {
            return false;
        }
        #[cfg(windows)]
        {
            crate::win_util::is_pid_alive(pid as u32)
        }
        #[cfg(not(windows))]
        {
            true
        }
    }

    /// Foreground window handle without any UI Automation work, cheap enough to poll.
    pub fn foreground_hwnd() -> Option<usize> {
        #[cfg(windows)]
        {
            Some(imp::foreground_hwnd()).filter(|&h| h != 0)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Compare the original control, caret and our exact draft immediately before editing.
    pub fn replace_draft(expected: &FocusSnapshot, old: &str, new: &str) -> bool {
        #[cfg(windows)]
        { imp::replace_draft(expected, old, new) }
        #[cfg(not(windows))]
        { let _ = (expected, old, new); false }
    }

    pub fn activate_window(hwnd: usize) -> bool {
        #[cfg(windows)]
        {
            imp::activate_window(hwnd)
        }
        #[cfg(not(windows))]
        {
            let _ = hwnd;
            false
        }
    }

    /// For text that 清语 leaves there by itself. The shared clipboard does not pass it on.
    pub fn leave_in_clipboard(text: &str) -> Result<(), String> {
        #[cfg(windows)]
        return imp::copy_to_clipboard(text, true);
        #[cfg(not(windows))]
        Self::copy_to_clipboard(text)
    }

    pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            imp::copy_to_clipboard(text, false)
        }
        #[cfg(target_os = "macos")]
        {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut child = Command::new("pbcopy")
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| format!("无法调用 pbcopy：{e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(text.as_bytes())
                    .map_err(|e| qingyu_core::ui_text_fmt("写入剪贴板失败：{0}", &[&e.to_string()]))?;
            }
            let status = child.wait().map_err(|e| format!("等待 pbcopy 失败：{e}"))?;
            if status.success() {
                Ok(())
            } else {
                Err("pbcopy 返回非零状态".to_string())
            }
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            let _ = text;
            Err("当前平台暂不支持剪贴板写入".to_string())
        }
    }

    pub fn paste_text(
        text: &str,
        expected: Option<&FocusSnapshot>,
        restore_clipboard: bool,
        terminal_paste: TerminalPaste,
    ) -> InjectionOutcome {
        #[cfg(windows)]
        {
            imp::paste_text(text, expected, restore_clipboard, terminal_paste)
        }
        #[cfg(not(windows))]
        {
            let _ = (expected, restore_clipboard, terminal_paste);
            match Self::copy_to_clipboard(text) {
                Ok(()) => InjectionOutcome::CopiedOnly(qingyu_core::ui_text(
                    "已复制到剪贴板，请手动粘贴。",
                )),
                Err(e) => InjectionOutcome::Failed(e),
            }
        }
    }

    pub fn undo_last(
        expected: &FocusSnapshot,
        expected_after_caret: Option<CaretRange>,
    ) -> Result<bool, String> {
        #[cfg(windows)]
        {
            imp::undo_last(expected, expected_after_caret)
        }
        #[cfg(not(windows))]
        {
            let _ = (expected, expected_after_caret);
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_shortcuts_do_not_change_regular_app_paste() {
        for key in [TerminalPaste::CtrlV, TerminalPaste::ShiftInsert, TerminalPaste::CtrlShiftV] {
            for app in ["WindowsTerminal.exe", "mstsc.exe", "PuTTY.EXE", "Xshell.exe", "MobaXterm.exe"] {
                assert_eq!(paste_plan(app, key), (key, 1500));
            }
            for app in ["", "chrome.exe", "PuTTY.exe - editor", "Code.exe", "notepad.exe"] {
                assert_eq!(paste_plan(app, key), (TerminalPaste::CtrlV, 450));
            }
        }
    }

    #[test]
    fn clipboard_keeps_lists_apart_and_other_formats_alive() {
        assert_eq!(clipboard_line_endings("一\n二\r\n三", false), "一\r\n二\r\n三");
        assert_eq!(clipboard_line_endings("ls\npwd", true), "ls\npwd", "terminals get no extra line endings");
        for (id, name) in [(8, ""), (13, ""), (15, ""), (17, ""), (0xC123, "HTML Format"), (0xC124, "PNG")] {
            assert!(restorable_format(id, name), "{id} {name}");
        }
        // GDI handles, private formats and live OLE objects cannot be copied as bytes.
        for (id, name) in [(2, ""), (3, ""), (9, ""), (14, ""), (0x80, ""), (0x201, ""), (0xC125, "DataObject"), (0xC126, "Embed Source")] {
            assert!(!restorable_format(id, name), "{id} {name}");
        }
    }

    #[test]
    fn expected_after_caret_uses_utf16_units() {
        // CJK = 1 UTF-16 unit each; emoji '🚀' = 2 UTF-16 units.
        let text = "你好🚀";
        assert_eq!(text.encode_utf16().count(), 4);
        let after = compute_expected_after_caret(
            Some(CaretRange {
                location: 10,
                length: 3,
            }),
            text.encode_utf16().count(),
        );
        assert_eq!(
            after,
            Some(CaretRange {
                location: 14,
                length: 0,
            })
        );
        assert_eq!(compute_expected_after_caret(None, 4), None);
    }

    #[test]
    fn undo_never_fires_without_verified_caret() {
        let snap = FocusSnapshot {
            target: FocusTarget::new(1234, "notepad.exe", "Notepad"),
            is_password: false,
            element_runtime_id: Some(vec![42, 1]),
            caret: Some(CaretRange {
                location: 5,
                length: 0,
            }),
            hwnd: 0x100,
            is_elevated: false,
        };
        assert_eq!(TextInjector::undo_last(&snap, None).unwrap(), false);
        assert!(caret_matches_undo(
            Some(CaretRange {
                location: 9,
                length: 0,
            }),
            CaretRange {
                location: 9,
                length: 0,
            }
        ));
        assert!(!caret_matches_undo(
            Some(CaretRange {
                location: 10,
                length: 0,
            }),
            CaretRange {
                location: 9,
                length: 0,
            }
        ));
        assert!(!caret_matches_undo(
            Some(CaretRange {
                location: 9,
                length: 2,
            }),
            CaretRange {
                location: 9,
                length: 0,
            }
        ));
        assert!(!runtime_ids_conflict(&Some(vec![1, 2]), &None));
        assert!(runtime_ids_conflict(&Some(vec![1, 2]), &Some(vec![1, 3])));
        assert!(!TextInjector::is_process_alive(0));
        assert!(!TextInjector::is_process_alive(-5));
    }
}
