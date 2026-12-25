// Reads the text field that the edit observer follows.
use super::*;
use crate::edit_observer::{FieldReader, Reading, MAX_FIELD_UNITS};
use qingyu_core::field_units;
use windows::core::BSTR;
use windows::Win32::System::Com::COINIT_MULTITHREADED;
use windows::Win32::UI::Accessibility::{
    IUIAutomationTextRange, IUIAutomationValuePattern, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_GroupControlTypeId, UIA_ValuePatternId, UIA_E_ELEMENTNOTAVAILABLE,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_GETTEXT, WM_GETTEXTLENGTH};

pub(crate) struct UiaFields {
    kept: Option<Field>,
    last: Option<Field>,
    uia: IUIAutomation,
    _com: ComGuard, // Last, so that COM outlives everything above.
}

#[derive(Clone)]
struct Field {
    element: IUIAutomationElement,
    source: Source,
}

#[derive(Clone)]
enum Source {
    Text(IUIAutomationTextPattern),
    Edit(HWND),
    Value(IUIAutomationValuePattern),
}

pub(crate) fn field_reader() -> Option<UiaFields> {
    let _com = ComGuard(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
    Some(UiaFields { kept: None, last: None, uia: automation_client()?, _com })
}

type Read = windows::core::Result<Option<(Vec<u16>, Option<usize>)>>;

/// Web pages report an object without text, a bare line break for example, as this character.
const OBJECT: u16 = 0xFFFC;

fn limited(text: BSTR) -> Option<Vec<u16>> {
    (text.len() <= MAX_FIELD_UNITS).then(|| {
        let mut units = field_units(text.as_wide());
        units.retain(|&unit| unit != OBJECT);
        units
    })
}

/// Always from the start: even a long document answers this in a few milliseconds, while moving a range
/// through it character by character takes the other app half a second.
fn range_text(range: &IUIAutomationTextRange) -> windows::core::Result<Option<Vec<u16>>> {
    Ok(limited(unsafe { range.GetText(MAX_FIELD_UNITS as i32 + 1) }?))
}

/// The caret as an index into the text of the field. Reading what comes before it is the only count
/// that agrees with the text, because a provider's "character" may be more than one unit.
fn caret_index(pattern: &IUIAutomationTextPattern) -> Option<usize> {
    unsafe {
        let selection = pattern.GetSelection().ok()?;
        let caret = selection.GetElement(0).ok()?;
        let width = caret.CompareEndpoints(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_End).ok()?;
        let before = pattern.DocumentRange().ok().filter(|_| width == 0)?;
        before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start).ok()?;
        range_text(&before).ok()?.map(|units| units.len())
    }
}

impl Field {
    /// Password fields and anything that cannot be edited are refused before their text is asked for.
    fn of(element: IUIAutomationElement) -> Option<Self> {
        unsafe {
            if element.CurrentIsPassword().ok()?.as_bool() {
                return None;
            }
            let kind = element.CurrentControlType().ok()?;
            let field = [UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind);
            if !field && kind != UIA_GroupControlTypeId {
                return None;
            }
            let value: Option<IUIAutomationValuePattern> = element.GetCurrentPatternAs(UIA_ValuePatternId).ok();
            if value.as_ref().is_some_and(|v| v.CurrentIsReadOnly().is_ok_and(|r| r.as_bool())) {
                return None;
            }
            let source = if let Some(edit) = draft::legacy_edit(&element).filter(|_| field) {
                // Ask the control itself. UI Automation keeps a copy of its text, and goes on returning the old one
                // after a correction of the same length, such as one Chinese name for another.
                Source::Edit(edit)
            } else if let Ok(pattern) = element.GetCurrentPatternAs(UIA_TextPatternId) {
                Source::Text(pattern)
            } else if !field {
                return None; // A group is an editable part of a web page when its text can be read, otherwise just a group.
            } else {
                Source::Value(value?)
            };
            Some(Self { element, source })
        }
    }

    /// `None` when the text cannot be followed. The caret is only looked up for a new text.
    fn read(&self, look_for_caret: bool) -> Read {
        match &self.source {
            Source::Value(value) => Ok(limited(unsafe { value.CurrentValue() }?).map(|units| (units, None))),
            Source::Edit(edit) => {
                let ask = |message, w, l| {
                    unsafe { draft::edit_message(*edit, message, w, l) }.ok_or_else(windows::core::Error::from_win32)
                };
                let length = ask(WM_GETTEXTLENGTH, 0, 0)?;
                if length > MAX_FIELD_UNITS {
                    return Ok(None);
                }
                let mut text = vec![0u16; length + 1];
                let length = ask(WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)?;
                text.truncate(length);
                let caret = draft::edit_selection(*edit).filter(|c| look_for_caret && c.length == 0);
                let caret = caret.and_then(|c| text.get(..c.location)).map(|before| field_units(before).len());
                Ok(Some((field_units(&text), caret)))
            }
            Source::Text(pattern) => {
                let units = range_text(&unsafe { pattern.DocumentRange() }?)?;
                Ok(units.map(|units| (units, if look_for_caret { caret_index(pattern) } else { None })))
            }
        }
    }
}

impl FieldReader for UiaFields {
    fn read(&mut self, hwnd: usize, focused: bool) -> Reading {
        if !focused {
            let Some(field) = &self.kept else { return Reading::Gone };
            return match field.read(false) {
                Ok(Some((units, caret))) => Reading::Text { units, caret, moved: false },
                Ok(None) => Reading::Gone,
                Err(e) if e.code().0 as u32 == UIA_E_ELEMENTNOTAVAILABLE => Reading::Gone,
                Err(_) => Reading::Nothing,
            };
        }
        if foreground_hwnd() != hwnd {
            return Reading::Nothing;
        }
        let Ok(element) = (unsafe { self.uia.GetFocusedElement() }) else { return Reading::Nothing };
        let same = |f: &&Field| unsafe { self.uia.CompareElements(&f.element, &element) }.is_ok_and(|same| same.as_bool());
        let known = self.kept.as_ref().filter(same).cloned();
        let moved = self.kept.is_some() && known.is_none();
        let Some(field) = known.or_else(|| Field::of(element)) else { return Reading::Nothing };
        let Ok(Some((units, caret))) = field.read(true) else { return Reading::Nothing };
        if moved {
            self.kept = None;
        }
        self.last = Some(field);
        Reading::Text { units, caret, moved }
    }

    fn keep(&mut self) {
        self.kept = self.last.take();
    }

    fn release(&mut self) {
        (self.kept, self.last) = (None, None);
    }
}
