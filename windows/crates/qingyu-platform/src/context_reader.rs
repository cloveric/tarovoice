// One bounded UIA snapshot, on the context worker's own COM apartment.
use super::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::COINIT_MULTITHREADED;
use windows::Win32::UI::Accessibility::{
    IUIAutomationTreeWalker, UIA_ComboBoxControlTypeId, UIA_CustomControlTypeId,
    UIA_DataGridControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_GroupControlTypeId, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_PaneControlTypeId, UIA_TableControlTypeId, UIA_TextControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_GETTEXT, WM_GETTEXTLENGTH};

fn preceding(field: &IUIAutomationElement) -> Option<String> {
    unsafe {
        // Standard Edit controls can expose stale UIA text after an equal-length edit.
        if let Some(hwnd) = draft::legacy_edit(field) {
            let length = draft::edit_message(hwnd, WM_GETTEXTLENGTH, 0, 0)?;
            if length <= 512 {
                let end = draft::edit_selection(hwnd)?.location;
                let mut buf = vec![0u16; length + 1];
                if draft::edit_message(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)? != length
                    || end > length { return None; }
                return Some(String::from_utf16_lossy(&buf[end.saturating_sub(240)..end]));
            }
        }
        let pattern: IUIAutomationTextPattern = field.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let selection = pattern.GetSelection().ok()?;
        if selection.Length().ok()? != 1 { return None; }
        let caret = selection.GetElement(0).ok()?;
        let range = caret.Clone().ok()?;
        range.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start).ok()?;
        range.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -240).ok()?;
        let text = range.GetText(240).ok()?;
        (text.len() <= 480).then(|| text.to_string())
    }
}

fn intersection(a: RECT, b: RECT) -> Option<RECT> {
    let r = RECT { left: a.left.max(b.left), right: a.right.min(b.right),
                   top: a.top.max(b.top), bottom: a.bottom.min(b.bottom) };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

struct Visible<'a> {
    walker: IUIAutomationTreeWalker,
    active: &'a dyn Fn() -> bool,
    pid: i32,
    column: RECT,
    visited: usize,
    text: String,
}

impl Visible<'_> {
    fn visit(&mut self, parent: &IUIAutomationElement, clip: RECT, depth: usize) {
        if depth >= 8 || !(self.active)() { return; }
        unsafe {
            let mut next = self.walker.GetLastChildElement(parent);
            while let Ok(child) = next {
                if self.visited >= 64 || self.text.len() >= 4608 || !(self.active)() { break; }
                self.visited += 1;
                self.inspect(&child, clip, depth);
                if !(self.active)() { break; }
                next = self.walker.GetPreviousSiblingElement(&child);
            }
        }
    }

    fn inspect(&mut self, child: &IUIAutomationElement, clip: RECT, depth: usize) {
        unsafe {
            let Ok(kind) = child.CurrentControlType() else { return };
            // No other text boxes, menu items or window controls.
            let container = [UIA_GroupControlTypeId, UIA_PaneControlTypeId, UIA_ListControlTypeId,
                UIA_ListItemControlTypeId, UIA_TableControlTypeId, UIA_DataGridControlTypeId,
                UIA_DataItemControlTypeId, UIA_CustomControlTypeId].contains(&kind);
            if !container && kind != UIA_TextControlTypeId { return; }
            let Ok(rect) = child.CurrentBoundingRectangle() else { return };
            let Some(bounds) = intersection(rect, clip) else { return };
            let width = |r: RECT| i64::from(r.right) - i64::from(r.left);
            // A sliver of a neighbouring column is not a message in the current one.
            if !container && 2 * width(bounds) < width(rect).min(width(self.column)) { return; }
            if child.CurrentProcessId().ok() != Some(self.pid)
                || !child.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
                || !child.CurrentIsPassword().is_ok_and(|v| !v.as_bool()) { return; }
            if container {
                self.visit(child, bounds, depth + 1);
            } else if let Ok(name) = child.CurrentName() {
                self.text.extend(name.to_string().chars().take(256));
                self.text.push('\n');
            }
        }
    }
}

pub(crate) fn read_window_context(
    focus: &FocusSnapshot, live: &dyn Fn() -> bool, mut publish: impl FnMut(&str, &str, &str),
) {
    if focus.is_password || focus.is_elevated || focus.target.pid <= 0 || focus.hwnd == 0 { return; }
    let started = Instant::now();
    let active = || live() && started.elapsed() < Duration::from_millis(250) && foreground_hwnd() == focus.hwnd;
    if !active() { return; }
    let hwnd = HWND(focus.hwnd as *mut c_void);
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid as i32 != focus.target.pid { return; }
    let _com = ComGuard(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
    let Some(uia) = automation_client() else { return };
    unsafe {
        if let Ok(limits) = uia.cast::<IUIAutomation2>() {
            let _ = limits.SetConnectionTimeout(100);
            let _ = limits.SetTransactionTimeout(100);
        }
        let Ok(field) = uia.GetFocusedElement() else { return };
        let Ok(kind) = field.CurrentControlType() else { return };
        if ![UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_ComboBoxControlTypeId, UIA_GroupControlTypeId].contains(&kind)
            || field.CurrentProcessId().ok() != Some(focus.target.pid)
            || !field.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
            || (focus.element_runtime_id.is_some() && focus.element_runtime_id != read_runtime_id(&field))
            || !active() { return; }
        let before = preceding(&field);
        if kind == UIA_GroupControlTypeId && before.is_none() { return; }
        let before = before.unwrap_or_default();
        let same = || active() && uia.GetFocusedElement().is_ok_and(|current| {
            uia.CompareElements(&current, &field).is_ok_and(|v| v.as_bool())
                && current.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
        });
        if !active() { return; }
        let mut buf = [0u16; 129];
        let length = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        let title = String::from_utf16_lossy(&buf[..length]);
        if !same() { return; }
        publish(&before, &title, "");
        if !active() || focus.caret.is_some_and(|c| c.location > 512) { return; }
        let Ok(window) = uia.ElementFromHandle(hwnd) else { return };
        let (Ok(rect), Ok(frame)) = (field.CurrentBoundingRectangle(), window.CurrentBoundingRectangle()) else { return };
        if intersection(rect, frame).is_none() { return; }
        let Some(column) = intersection(frame, RECT { top: frame.top, bottom: rect.top, ..rect }) else { return };
        let Ok(walker) = uia.ControlViewWalker() else { return };
        let mut visible = Visible { walker, active: &active, pid: focus.target.pid, column, visited: 0, text: String::new() };
        visible.visit(&window, column, 0);
        if !visible.text.is_empty() && same() { publish(&before, &title, &visible.text); }
    }
}
