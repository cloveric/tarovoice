use qingyu_core::{CustomHotkey, DictationAction, HotkeyPreset};

use crate::INJECTED_EVENT_MARKER;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    TogglePressed,
    HoldStarted,
    /// Ends a hold of any key.
    HoldEnded,
    ActionToggled(DictationAction),
    ActionHoldStarted(DictationAction),
    /// A feature shortcut was pressed while another key is held down to talk. That hold goes on.
    ActionDuringHold(DictationAction),
    /// The key held for a feature shortcut was only the start of the dictation shortcut, such as
    /// Right Alt in Alt+Space. The hold is over and this is an ordinary dictation.
    ToggledDuringHold,
    Captured(CustomHotkey),
    CancelCapture,
    CancelDictation(uuid::Uuid),
}

#[allow(dead_code)]
pub(crate) mod vk {
    pub const SHIFT: u32 = 0x10;
    pub const CONTROL: u32 = 0x11;
    pub const MENU: u32 = 0x12;
    pub const SPACE: u32 = 0x20;
    pub const LWIN: u32 = 0x5B;
    pub const RWIN: u32 = 0x5C;
    pub const LSHIFT: u32 = 0xA0;
    pub const RSHIFT: u32 = 0xA1;
    pub const LCONTROL: u32 = 0xA2;
    pub const RCONTROL: u32 = 0xA3;
    pub const LMENU: u32 = 0xA4;
    pub const RMENU: u32 = 0xA5;
}

const ALTGR_SYNTHETIC_WINDOW_MS: u64 = 50;
#[cfg(any(windows, test))]
const RESYNC_GAP_MS: u64 = 1_000;

#[derive(Debug, Clone, Copy)]
pub(crate) struct KeyInput {
    pub vk_code: u32,
    pub is_key_down: bool,
    pub is_extended: bool,
    pub is_injected: bool,
    pub extra_info: usize,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyDecision {
    pub event: Option<HotkeyEvent>,
    pub suppress: bool,
}

impl KeyDecision {
    const fn pass() -> Self {
        Self {
            event: None,
            suppress: false,
        }
    }
}

/// Pure, platform-independent state machine for global hotkey matching and AltGr filtering.
#[derive(Debug)]
pub(crate) struct HotkeyStateMachine {
    preset: HotkeyPreset,
    enabled: bool,
    lctrl_down: bool,
    rctrl_down: bool,
    tap_down_ms: Option<u64>,
    first_release_ms: Option<u64>,
    lctrl_is_synthetic_altgr: bool,
    last_non_ext_lctrl_down_ms: Option<u64>,
    lshift_down: bool,
    rshift_down: bool,
    lalt_down: bool,
    ralt_down: bool,
    lwin_down: bool,
    rwin_down: bool,
    hold_active: bool,
    alt_gr_consumed: bool,
    toggle_latch: bool,
    custom: Option<CustomHotkey>,
    capture_window: isize,
    capture_modifier: Option<u32>,
    consumed: [bool; 256],
    modifier_tap: Option<u32>,
    cancel: Option<(uuid::Uuid, CustomHotkey)>,
    cancel_tap: bool,
    cancelled_modifier: Option<u32>,
    shortcuts: Vec<(DictationAction, CustomHotkey)>,
    shortcut_tap: Option<(DictationAction, CustomHotkey)>,
    /// The hold in progress belongs to this feature shortcut.
    hold_shortcut: Option<(DictationAction, CustomHotkey)>,
    #[cfg(any(windows, test))]
    last_key_ms: Option<u64>,
}

/// Releasing Alt or Win after nothing else was pressed opens the app's menu or Start, and the paste
/// would then land there. Call for a release this program used as a shortcut.
#[cfg(any(windows, test))]
fn release_opens_menu(input: &KeyInput, decision: &KeyDecision) -> bool {
    !input.is_key_down
        && decision.event.is_some()
        && matches!(input.vk_code, vk::MENU | vk::LMENU | vk::RMENU | vk::LWIN | vk::RWIN)
}

impl HotkeyStateMachine {
    #[allow(dead_code)]
    pub(crate) fn new(preset: HotkeyPreset, enabled: bool) -> Self {
        Self {
            preset,
            enabled,
            lctrl_down: false,
            rctrl_down: false,
            tap_down_ms: None,
            first_release_ms: None,
            lctrl_is_synthetic_altgr: false,
            last_non_ext_lctrl_down_ms: None,
            lshift_down: false,
            rshift_down: false,
            lalt_down: false,
            ralt_down: false,
            lwin_down: false,
            rwin_down: false,
            hold_active: false,
            alt_gr_consumed: false,
            toggle_latch: false,
            custom: None,
            capture_window: 0,
            capture_modifier: None,
            consumed: [false; 256],
            modifier_tap: None,
            cancel: None,
            cancel_tap: false,
            cancelled_modifier: None,
            shortcuts: Vec::new(),
            shortcut_tap: None,
            hold_shortcut: None,
            #[cfg(any(windows, test))]
            last_key_ms: None,
        }
    }

    /// The lock screen, Ctrl+Alt+Del and UAC prompts swallow key-ups. Forgets every key still
    /// believed to be down, otherwise shortcuts stop matching or a plain Space starts dictation.
    #[cfg(any(windows, test))]
    fn release_all(&mut self) -> Option<HotkeyEvent> {
        let ended = self.finish_hold();
        *self = Self {
            preset: self.preset,
            enabled: self.enabled,
            custom: self.custom,
            cancel: self.cancel,
            shortcuts: std::mem::take(&mut self.shortcuts),
            capture_window: self.capture_window,
            last_key_ms: self.last_key_ms,
            ..Self::new(self.preset, self.enabled)
        };
        ended
    }

    /// Second guard for a missed key-up. Asks the system only after a pause, never inside a chord.
    #[cfg(any(windows, test))]
    fn resync(&mut self, input: &KeyInput, is_down: impl Fn(u32) -> bool) -> Option<HotkeyEvent> {
        let previous = self.last_key_ms.replace(input.timestamp_ms);
        let paused = previous.is_some_and(|t| input.timestamp_ms.abs_diff(t) > RESYNC_GAP_MS);
        if !input.is_key_down || !paused {
            return None;
        }
        let stale = [
            (self.lctrl_down && !self.lctrl_is_synthetic_altgr, vk::LCONTROL),
            (self.rctrl_down, vk::RCONTROL),
            (self.lshift_down, vk::LSHIFT),
            (self.rshift_down, vk::RSHIFT),
            (self.lalt_down, vk::LMENU),
            (self.ralt_down, vk::RMENU),
            (self.lwin_down, vk::LWIN),
            (self.rwin_down, vk::RWIN),
        ]
        .into_iter()
        .any(|(believed, code)| believed && code != input.vk_code && !is_down(code));
        if stale { self.release_all() } else { None }
    }

    #[allow(dead_code)]
    pub(crate) fn update(&mut self, preset: HotkeyPreset, enabled: bool) -> Option<HotkeyEvent> {
        self.configure(preset, None, Vec::new(), enabled, 0)
    }

    fn configure(&mut self, preset: HotkeyPreset, custom: Option<CustomHotkey>, shortcuts: Vec<(DictationAction, CustomHotkey)>,
                 enabled: bool, capture_window: isize) -> Option<HotkeyEvent> {
        let changed = self.preset != preset || self.custom != custom || self.shortcuts != shortcuts
            || self.capture_window != capture_window;
        self.preset = preset;
        self.enabled = enabled;
        self.custom = custom;
        self.shortcuts = shortcuts;
        self.capture_window = capture_window;
        if !enabled || changed {
            self.tap_down_ms = None;
            self.first_release_ms = None;
            self.capture_modifier = None;
            self.modifier_tap = None;
            self.cancel_tap = false;
            self.shortcut_tap = None;
            return self.finish_hold();
        }
        None
    }

    #[allow(dead_code)]
    pub(crate) fn finish_hold(&mut self) -> Option<HotkeyEvent> {
        if self.hold_active {
            self.hold_active = false;
            self.hold_shortcut = None;
            self.alt_gr_consumed = false;
            Some(HotkeyEvent::HoldEnded)
        } else {
            None
        }
    }

    // Space is consumed, but the foreground app has already seen Alt-down.
    // Only mask a bare Alt for a recognized toggle, once per physical press.
    #[cfg(any(windows, test))]
    fn mask_alt_menu(&self, decision: &KeyDecision) -> bool {
        decision.suppress && (self.alt() || self.win()) && decision.event.is_some()
    }

    fn real_ctrl(&self) -> bool {
        (self.lctrl_down && !self.lctrl_is_synthetic_altgr) || self.rctrl_down
    }

    fn shift(&self) -> bool {
        self.lshift_down || self.rshift_down
    }

    fn alt(&self) -> bool {
        self.lalt_down || self.ralt_down
    }

    fn win(&self) -> bool {
        self.lwin_down || self.rwin_down
    }

    fn modifiers(&self) -> u8 {
        (self.real_ctrl() as u8) | ((self.alt() as u8) << 1)
            | ((self.shift() as u8) << 2) | ((self.win() as u8) << 3)
    }

    fn capture(&mut self, code: u32, down: bool) -> KeyDecision {
        let mut shortcut = CustomHotkey { key: code as u16, modifiers: self.modifiers(), hold: false };
        if shortcut.is_modifier() {
            if down {
                self.capture_modifier = Some(code);
                return KeyDecision::pass();
            }
            if self.capture_modifier != Some(code) || self.modifiers() != 0 {
                return KeyDecision::pass();
            }
            shortcut.hold = true;
        } else if down {
            self.consumed[code as usize] = true;
        } else {
            return KeyDecision::pass();
        }
        self.capture_modifier = None;
        let event = if code == 27 { HotkeyEvent::CancelCapture } else { HotkeyEvent::Captured(shortcut) };
        KeyDecision { event: Some(event), suppress: !shortcut.is_modifier() }
    }

    fn match_custom(&mut self, shortcut: CustomHotkey, code: u32, down: bool) -> KeyDecision {
        if code != u32::from(shortcut.key) {
            if down { self.modifier_tap = None; }
            return KeyDecision::pass();
        }
        let modifier = shortcut.is_modifier();
        if !down {
            let event = if self.modifier_tap.take() == Some(code) {
                Some(HotkeyEvent::TogglePressed)
            } else if self.hold_shortcut.is_some() {
                None
            } else {
                self.finish_hold()
            };
            return KeyDecision { event, suppress: false };
        }
        // A feature key being held may be the start of this combination.
        let starts_here = self.hold_shortcut.is_some() && !modifier && !shortcut.hold;
        if self.hold_active && !starts_here || self.lctrl_is_synthetic_altgr { return KeyDecision::pass(); }
        let event = if modifier {
            if self.modifiers().count_ones() != 1 { return KeyDecision::pass(); }
            if !shortcut.hold {
                self.modifier_tap = Some(code);
                return KeyDecision::pass();
            }
            self.hold_active = true;
            HotkeyEvent::HoldStarted
        } else {
            if self.modifiers() != shortcut.modifiers { return KeyDecision::pass(); }
            self.consumed[code as usize] = true;
            if shortcut.hold {
                self.hold_active = true;
                HotkeyEvent::HoldStarted
            } else {
                HotkeyEvent::TogglePressed
            }
        };
        KeyDecision { event: Some(event), suppress: !modifier }
    }

    /// The key being held down to talk.
    fn hold_key(&self) -> Option<CustomHotkey> {
        const RIGHT_ALT: CustomHotkey = CustomHotkey { key: 165, modifiers: 0, hold: true };
        if !self.hold_active { return None; }
        Some(self.hold_shortcut.map_or(self.custom.unwrap_or(RIGHT_ALT), |(_, key)| key))
    }

    fn held_modifiers(&self) -> u8 {
        self.hold_key().map_or(0, CustomHotkey::held_modifiers)
    }

    /// Right Alt is held for the preset. Unlike a custom key, any other key ends that hold.
    fn preset_hold(&self) -> bool {
        self.hold_active && self.hold_shortcut.is_none() && self.custom.is_none()
    }

    /// Lets users finish a chord during a Right Alt hold instead of ending it at the first modifier.
    fn builds_chord(&self, code: u32, key: CustomHotkey) -> bool {
        self.preset_hold() && matches!(code, 0x5B | 0x5C | 0xA0..=0xA5)
            && self.modifiers() & !(self.held_modifiers() | key.modifiers) == 0
    }

    /// Runs before the dictation shortcut, whose own key may be part of these chords or held meanwhile.
    fn match_shortcut(&mut self, code: u32, down: bool) -> Option<KeyDecision> {
        let is_key = |key: CustomHotkey| u32::from(key.key) == code;
        if !down {
            // Only modifiers get here. Other keys are paired with their release by `consumed`.
            let event = if let Some((action, _)) = self.shortcut_tap.take_if(|(_, key)| is_key(*key)) {
                if self.hold_active { HotkeyEvent::ActionDuringHold(action) } else { HotkeyEvent::ActionToggled(action) }
            } else if self.hold_shortcut.is_some_and(|(_, key)| is_key(key)) {
                self.finish_hold()?
            } else {
                return None;
            };
            return Some(KeyDecision { event: Some(event), suppress: false });
        }
        self.shortcut_tap.take_if(|(_, key)| !is_key(*key));
        if !self.shortcuts.iter().any(|(_, key)| is_key(*key)) {
            return self.shortcuts.iter().any(|(_, key)| self.builds_chord(code, *key)).then(KeyDecision::pass);
        }
        // As in match_cancel: a synthetic Ctrl is not a key press, and AltGr types characters.
        if self.lctrl_is_synthetic_altgr && (code == vk::LCONTROL || !self.preset_hold()) {
            self.shortcut_tap = None;
            return None;
        }
        if self.hold_shortcut.is_some_and(|(_, key)| is_key(key)) { return Some(KeyDecision::pass()); }
        let (now, held) = (self.modifiers(), self.held_modifiers());
        // The exact combination first. Otherwise leave out what is down only because of the hold.
        let matching = |extra: u8| self.shortcuts.iter().copied().find(|(_, key)| {
            is_key(*key) && if key.is_modifier() { (now & !held).count_ones() == 1 } else { now == key.modifiers | extra }
        });
        let shortcut = matching(0).or_else(|| matching(held))?;
        let (action, key) = shortcut;
        self.modifier_tap = None;
        if key.is_modifier() {
            if self.hold_active || !key.hold {
                self.shortcut_tap = Some(shortcut);
                return Some(KeyDecision::pass());
            }
        } else {
            self.consumed[code as usize] = true;
        }
        let event = if self.hold_active {
            HotkeyEvent::ActionDuringHold(action)
        } else if key.hold {
            self.hold_active = true;
            self.hold_shortcut = Some(shortcut);
            HotkeyEvent::ActionHoldStarted(action)
        } else {
            HotkeyEvent::ActionToggled(action)
        };
        Some(KeyDecision { event: Some(event), suppress: !key.is_modifier() })
    }

    /// Modifier keys pass through to the OS. Ignore their repeats until release, just as
    /// `consumed` already does for other keys.
    fn abandon_hold(&mut self) {
        if let Some(key) = self.hold_key() {
            self.cancelled_modifier = key.is_modifier().then_some(u32::from(key.key));
        }
        self.finish_hold();
    }

    fn match_cancel(&mut self, code: u32, down: bool) -> Option<KeyDecision> {
        let (session, key) = self.cancel?;
        let held = self.held_modifiers();
        // Some layouts prefix Right Alt with a synthetic left Ctrl. If Right
        // Alt started this hold, Esc is still Cancel, never HoldEnded. Ignore
        // the synthetic Ctrl itself and leave unrelated AltGr chords alone.
        if self.lctrl_is_synthetic_altgr
            && (code == vk::LCONTROL || !self.preset_hold())
        {
            self.cancel_tap = false;
            return None;
        }
        if code != u32::from(key.key) {
            if down { self.cancel_tap = false; }
            return (down && self.builds_chord(code, key)).then(KeyDecision::pass);
        }
        if key.is_modifier() {
            if down {
                self.cancel_tap = (self.modifiers() & !held).count_ones() == 1;
                return self.cancel_tap.then_some(KeyDecision::pass());
            }
            if !std::mem::take(&mut self.cancel_tap) { return None; }
        } else {
            if !down || (self.modifiers() != key.modifiers && self.modifiers() != (key.modifiers | held)) {
                return None;
            }
            self.consumed[code as usize] = true;
        }
        self.modifier_tap = None;
        self.shortcut_tap = None;
        self.abandon_hold();
        self.cancel = None;
        Some(KeyDecision { event: Some(HotkeyEvent::CancelDictation(session)), suppress: !key.is_modifier() })
    }

    #[allow(dead_code)]
    pub(crate) fn handle(&mut self, input: KeyInput) -> KeyDecision {
        if input.is_injected || input.extra_info == INJECTED_EVENT_MARKER {
            return KeyDecision::pass();
        }

        let code = match input.vk_code {
            vk::CONTROL if input.is_extended => vk::RCONTROL,
            vk::CONTROL => vk::LCONTROL,
            vk::SHIFT => vk::LSHIFT,
            vk::MENU if input.is_extended => vk::RMENU,
            vk::MENU => vk::LMENU,
            code => code,
        };
        if code >= self.consumed.len() as u32 { return KeyDecision::pass(); }
        let was_rctrl_down = self.rctrl_down;
        if code != vk::RCONTROL {
            self.tap_down_ms = None;
            self.first_release_ms = None;
        }
        let mut is_synthetic_altgr_lctrl_repeat = false;

        match code {
            vk::LCONTROL | vk::CONTROL => {
                if input.is_key_down {
                    if !input.is_extended {
                        if self.ralt_down && self.lctrl_is_synthetic_altgr {
                            is_synthetic_altgr_lctrl_repeat = true;
                        } else {
                            self.last_non_ext_lctrl_down_ms = Some(input.timestamp_ms);
                        }
                    } else {
                        self.last_non_ext_lctrl_down_ms = None;
                        self.lctrl_is_synthetic_altgr = false;
                    }
                    self.lctrl_down = true;
                } else {
                    self.lctrl_down = false;
                    self.lctrl_is_synthetic_altgr = false;
                    self.last_non_ext_lctrl_down_ms = None;
                }
            }
            vk::RCONTROL => self.rctrl_down = input.is_key_down,
            vk::LSHIFT | vk::SHIFT => self.lshift_down = input.is_key_down,
            vk::RSHIFT => self.rshift_down = input.is_key_down,
            vk::LMENU | vk::MENU => self.lalt_down = input.is_key_down,
            vk::RMENU => {
                if input.is_key_down {
                    if self.lctrl_down && !self.lctrl_is_synthetic_altgr {
                        if let Some(t) = self.last_non_ext_lctrl_down_ms {
                            if input.timestamp_ms.saturating_sub(t) <= ALTGR_SYNTHETIC_WINDOW_MS {
                                self.lctrl_is_synthetic_altgr = true;
                            }
                        }
                    }
                    self.ralt_down = true;
                } else {
                    self.ralt_down = false;
                    self.lctrl_is_synthetic_altgr = false;
                }
            }
            vk::LWIN => self.lwin_down = input.is_key_down,
            vk::RWIN => self.rwin_down = input.is_key_down,
            _ => {}
        }

        if self.cancelled_modifier == Some(code) {
            if !input.is_key_down { self.cancelled_modifier = None; }
            return KeyDecision::pass();
        }

        // A held Space can repeat after Alt is released. Keep the whole
        // press suppressed until key-up so a literal space cannot leak out.
        if code == vk::SPACE && self.toggle_latch {
            if !input.is_key_down { self.toggle_latch = false; }
            return KeyDecision { event: None, suppress: true };
        }

        // Pair a consumed key-down with repeats and the eventual key-up even
        // when modifiers are released first or capture stops in the meantime.
        if self.consumed[code as usize] {
            let event = if input.is_key_down { None } else {
                self.consumed[code as usize] = false;
                if self.hold_key().is_some_and(|k| u32::from(k.key) == code) { self.finish_hold() } else { None }
            };
            return KeyDecision { event, suppress: true };
        }
        if self.capture_window != 0 {
            return self.capture(code, input.is_key_down);
        }
        if !self.enabled {
            return self.finish_hold().map_or(KeyDecision::pass(), |event| KeyDecision {
                event: Some(event),
                suppress: false,
            });
        }

        if let Some(decision) = self.match_cancel(code, input.is_key_down) {
            return decision;
        }
        if let Some(decision) = self.match_shortcut(code, input.is_key_down) {
            return decision;
        }
        let mut decision = match self.custom {
            Some(shortcut) => self.match_custom(shortcut, code, input.is_key_down),
            None => self.match_preset(code, &input, was_rctrl_down, is_synthetic_altgr_lctrl_repeat),
        };
        if self.hold_shortcut.is_some() && decision.event == Some(HotkeyEvent::TogglePressed) {
            self.abandon_hold();
            decision.event = Some(HotkeyEvent::ToggledDuringHold);
        }
        decision
    }

    fn match_preset(&mut self, code: u32, input: &KeyInput, was_rctrl_down: bool,
                    is_synthetic_altgr_lctrl_repeat: bool) -> KeyDecision {
        match self.preset {
            // Only its own key ends the hold of a feature shortcut.
            HotkeyPreset::RightOptionHold if self.hold_shortcut.is_some() => KeyDecision::pass(),
            HotkeyPreset::RightControlDoubleTap => {
                if code != vk::RCONTROL || self.lctrl_down || self.shift() || self.alt() || self.win() {
                    return KeyDecision::pass();
                }
                if input.is_key_down {
                    if !was_rctrl_down {
                        self.tap_down_ms = Some(input.timestamp_ms);
                    }
                } else if let Some(start) = self.tap_down_ms.take() {
                    let first = self.first_release_ms.take();
                    if input.timestamp_ms.checked_sub(start).is_some_and(|ms| ms <= 300) {
                        if first.and_then(|t| start.checked_sub(t)).is_some_and(|ms| ms <= 360) {
                            return KeyDecision { event: Some(HotkeyEvent::TogglePressed), suppress: false };
                        }
                        self.first_release_ms = Some(input.timestamp_ms);
                    }
                }
                KeyDecision::pass()
            }
            HotkeyPreset::RightOptionHold => {
                if code == vk::RMENU {
                    if input.is_key_down {
                        if !self.hold_active
                            && !self.alt_gr_consumed
                            && !self.real_ctrl()
                            && !self.shift()
                            && !self.lalt_down
                            && !self.win()
                        {
                            self.hold_active = true;
                            return KeyDecision {
                                event: Some(HotkeyEvent::HoldStarted),
                                suppress: false,
                            };
                        }
                    } else {
                        let was_active = self.hold_active;
                        self.hold_active = false;
                        self.alt_gr_consumed = false;
                        if was_active {
                            return KeyDecision {
                                event: Some(HotkeyEvent::HoldEnded),
                                suppress: false,
                            };
                        }
                    }
                } else if input.is_key_down && self.hold_active && !is_synthetic_altgr_lctrl_repeat
                {
                    // Another key was pressed while holding Right Alt (e.g. AltGr+E or Alt+Tab):
                    // end the hold once and mark consumed so releasing Right Alt won't fire twice.
                    self.hold_active = false;
                    self.alt_gr_consumed = true;
                    return KeyDecision {
                        event: Some(HotkeyEvent::HoldEnded),
                        suppress: false,
                    };
                }
                KeyDecision::pass()
            }
            HotkeyPreset::OptionSpace | HotkeyPreset::ControlShiftSpace => {
                let chord = if self.preset == HotkeyPreset::OptionSpace {
                    self.alt() && !self.real_ctrl() && !self.shift()
                } else {
                    self.real_ctrl() && self.shift() && !self.alt()
                };
                if code == vk::SPACE && input.is_key_down && chord && !self.win() {
                    self.toggle_latch = true;
                    return KeyDecision { event: Some(HotkeyEvent::TogglePressed), suppress: true };
                }
                KeyDecision::pass()
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{mpsc, Arc, Mutex, OnceLock};
    use std::thread::JoinHandle;

    use qingyu_core::{CustomHotkey, DictationAction, HotkeyPreset};
    use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, PeekMessageW, PostThreadMessageW,
        SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
        LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER,
    };

    use super::{HotkeyEvent, HotkeyStateMachine, KeyInput};

    struct ActiveHook {
        generation: u64,
        machine: HotkeyStateMachine,
        tx: mpsc::Sender<HotkeyEvent>,
    }

    static NEXT_GEN: AtomicU64 = AtomicU64::new(1);
    static HOOK_SLOT: OnceLock<Mutex<Option<ActiveHook>>> = OnceLock::new();

    fn slot() -> &'static Mutex<Option<ActiveHook>> {
        HOOK_SLOT.get_or_init(|| Mutex::new(None))
    }

    /// winit asks for raw keyboard input that nothing here reads. While one of our own windows is in
    /// front, Windows then stops calling a keyboard hook of the same process: no shortcut could be
    /// recorded in the settings, and the dictation key did nothing there. Ordinary key messages stay.
    fn give_back_raw_keyboard() {
        use windows::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
        let keyboard = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_REMOVE, ..Default::default() };
        let _ = unsafe { RegisterRawInputDevices(&[keyboard], std::mem::size_of::<RAWINPUTDEVICE>() as u32) };
    }

    unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam.0 != 0 {
            let msg = wparam.0 as u32;
            let is_down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
            let is_up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
            if is_down || is_up {
                let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let flags = info.flags.0;
                let input = KeyInput {
                    vk_code: info.vkCode,
                    is_key_down: is_down,
                    is_extended: (flags & LLKHF_EXTENDED.0) != 0,
                    is_injected: (flags & (LLKHF_INJECTED.0 | LLKHF_LOWER_IL_INJECTED.0)) != 0,
                    extra_info: info.dwExtraInfo,
                    timestamp_ms: info.time as u64,
                };
                if let Ok(mut guard) = slot().lock() {
                    if let Some(active) = guard.as_mut() {
                        let target = active.machine.capture_window;
                        if target != 0 && GetForegroundWindow().0 as isize != target {
                            active.machine.capture_window = 0;
                            let _ = active.tx.send(HotkeyEvent::CancelCapture);
                        }
                        let is_down = |code: u32| (unsafe { GetAsyncKeyState(code as i32) } as u16 & 0x8000) != 0;
                        if !input.is_injected {
                            if let Some(ev) = active.machine.resync(&input, is_down) {
                                let _ = active.tx.send(ev);
                            }
                        }
                        let decision = active.machine.handle(input);
                        let mask = active.machine.mask_alt_menu(&decision)
                            || super::release_opens_menu(&input, &decision);
                        let pending = decision.event.map(|ev| (active.tx.clone(), ev));
                        // SendInput can reenter the hook. Never hold the hook lock across it.
                        drop(guard);
                        if mask {
                            crate::injector::mask_alt_menu();
                        }
                        if let Some((tx, ev)) = pending {
                            let _ = tx.send(ev);
                        }
                        if decision.suppress {
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }

    /// `report` ends a hold in progress. Leave it out when something else stops the recording.
    pub(crate) fn release_all_keys(report: bool) {
        if let Ok(mut guard) = slot().lock() {
            if let Some(active) = guard.as_mut() {
                if let Some(ev) = active.machine.release_all().filter(|_| report) {
                    let _ = active.tx.send(ev);
                }
            }
        }
    }

    struct Inner {
        thread_id: u32,
        hook_thread: Option<JoinHandle<()>>,
        dispatch_thread: Option<JoinHandle<()>>,
    }

    pub(super) struct PlatformHotkeyManager {
        generation: u64,
        installed: Arc<AtomicBool>,
        enabled: AtomicBool,
        inner: Mutex<Option<Inner>>,
    }

    impl PlatformHotkeyManager {
        pub(super) fn start(
            preset: HotkeyPreset,
            enabled: bool,
            on_event: impl Fn(HotkeyEvent) + Send + Sync + 'static,
        ) -> Result<Self, String> {
            give_back_raw_keyboard();
            let generation = NEXT_GEN.fetch_add(1, Ordering::Relaxed);
            let (ev_tx, ev_rx) = mpsc::channel::<HotkeyEvent>();
            let callback = Arc::new(on_event);
            let dispatch_cb = Arc::clone(&callback);
            let dispatch_thread = std::thread::Builder::new()
                .name("qingyu-hotkey-dispatch".to_string())
                .spawn(move || {
                    while let Ok(ev) = ev_rx.recv() {
                        dispatch_cb(ev);
                    }
                })
                .map_err(|e| qingyu_core::ui_text_fmt("无法启动快捷键分发线程：{0}", &[&e.to_string()]))?;

            {
                let mut guard = slot().lock().map_err(|_| qingyu_core::ui_text("快捷键状态锁异常"))?;
                *guard = Some(ActiveHook {
                    generation,
                    machine: HotkeyStateMachine::new(preset, enabled),
                    tx: ev_tx,
                });
            }

            let installed = Arc::new(AtomicBool::new(false));
            let installed_bg = Arc::clone(&installed);
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);

            let hook_thread = std::thread::Builder::new()
                .name("qingyu-hotkey-hook".to_string())
                .spawn(move || {
                    unsafe {
                        // Force-create the thread message queue before reporting readiness.
                        let mut dummy = MSG::default();
                        let _ = PeekMessageW(&mut dummy, None, WM_USER, WM_USER, PM_NOREMOVE);

                        let hmod = GetModuleHandleW(None)
                            .map(|m| HINSTANCE(m.0))
                            .unwrap_or_default();
                        let hook = match SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(ll_keyboard_proc),
                            hmod,
                            0,
                        ) {
                            Ok(h) => h,
                            Err(e) => {
                                let _ = ready_tx.send(Err(qingyu_core::ui_text_fmt("无法注册全局快捷键钩子：{0}", &[&e.to_string()])));
                                return;
                            }
                        };

                        installed_bg.store(true, Ordering::Release);
                        let tid = GetCurrentThreadId();
                        let _ = ready_tx.send(Ok(tid));

                        let mut msg = MSG::default();
                        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }

                        installed_bg.store(false, Ordering::Release);
                        let _ = UnhookWindowsHookEx(hook);
                    }
                })
                .map_err(|e| {
                    Self::clear_slot(generation);
                    qingyu_core::ui_text_fmt("无法启动快捷键监听线程：{0}", &[&e.to_string()])
                })?;

            match ready_rx.recv() {
                Ok(Ok(thread_id)) => Ok(Self {
                    generation,
                    installed,
                    enabled: AtomicBool::new(enabled),
                    inner: Mutex::new(Some(Inner {
                        thread_id,
                        hook_thread: Some(hook_thread),
                        dispatch_thread: Some(dispatch_thread),
                    })),
                }),
                Ok(Err(err)) => {
                    Self::clear_slot(generation);
                    let _ = hook_thread.join();
                    let _ = dispatch_thread.join();
                    Err(err)
                }
                Err(_) => {
                    Self::clear_slot(generation);
                    let _ = hook_thread.join();
                    let _ = dispatch_thread.join();
                    Err(qingyu_core::ui_text("快捷键监听线程意外退出"))
                }
            }
        }

        fn clear_slot(generation: u64) {
            if let Ok(mut guard) = slot().lock() {
                if guard.as_ref().is_some_and(|a| a.generation == generation) {
                    if let Some(mut active) = guard.take() {
                        if let Some(ev) = active.machine.finish_hold() {
                            let _ = active.tx.send(ev);
                        }
                    }
                }
            }
        }

        pub(super) fn configure(&self, preset: HotkeyPreset, custom: Option<CustomHotkey>,
                                shortcuts: Vec<(DictationAction, CustomHotkey)>, enabled: bool, window: isize) {
            self.enabled.store(enabled, Ordering::Release);
            if let Ok(mut guard) = slot().lock() {
                if let Some(active) = guard.as_mut() {
                    if active.generation == self.generation {
                        if let Some(ev) = active.machine.configure(preset, custom, shortcuts, enabled, window) {
                            let _ = active.tx.send(ev);
                        }
                    }
                }
            }
        }

        pub(super) fn set_cancel(&self, binding: Option<(uuid::Uuid, CustomHotkey)>) {
            if let Ok(mut guard) = slot().lock() {
                if let Some(active) = guard.as_mut().filter(|a| a.generation == self.generation) {
                    active.machine.cancel = binding;
                    active.machine.cancel_tap = false;
                }
            }
        }

        pub(super) fn is_active(&self) -> bool {
            self.installed.load(Ordering::Acquire) && self.enabled.load(Ordering::Acquire)
        }

        pub(super) fn stop(&self) {
            Self::clear_slot(self.generation);
            self.installed.store(false, Ordering::Release);
            let inner = self.inner.lock().ok().and_then(|mut g| g.take());
            if let Some(mut inner) = inner {
                unsafe {
                    let _ = PostThreadMessageW(inner.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                if let Some(handle) = inner.hook_thread.take() {
                    if handle.thread().id() != std::thread::current().id() {
                        let _ = handle.join();
                    }
                }
                if let Some(handle) = inner.dispatch_thread.take() {
                    if handle.thread().id() != std::thread::current().id() {
                        let _ = handle.join();
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
pub(crate) use imp::release_all_keys;

pub struct HotkeyManager {
    #[cfg(windows)]
    inner: imp::PlatformHotkeyManager,
    #[cfg(not(windows))]
    _private: (),
}

impl HotkeyManager {
    pub fn start(
        preset: HotkeyPreset,
        enabled: bool,
        on_event: impl Fn(HotkeyEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: imp::PlatformHotkeyManager::start(preset, enabled, on_event)?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (preset, enabled, on_event);
            Ok(Self { _private: () })
        }
    }

    pub fn configure(&self, preset: HotkeyPreset, custom: Option<CustomHotkey>,
                     shortcuts: Vec<(DictationAction, CustomHotkey)>, capture_window: isize) {
        #[cfg(windows)]
        {
            self.inner.configure(preset, custom, shortcuts, capture_window == 0, capture_window);
        }
        #[cfg(not(windows))]
        {
            let _ = (preset, custom, shortcuts, capture_window);
        }
    }

    pub fn set_cancel(&self, binding: Option<(uuid::Uuid, CustomHotkey)>) {
        #[cfg(windows)]
        self.inner.set_cancel(binding);
        #[cfg(not(windows))]
        let _ = binding;
    }

    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.inner.is_active()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn stop(&self) {
        #[cfg(windows)]
        {
            self.inner.stop();
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qingyu_core::{RewriteToneStyle, TranslationLanguage};

    fn key(vk_code: u32, down: bool, t: u64) -> KeyInput {
        KeyInput {
            vk_code,
            is_key_down: down,
            is_extended: vk_code == vk::RMENU,
            is_injected: false,
            extra_info: 0,
            timestamp_ms: t,
        }
    }

    #[test]
    fn cancel_key_is_scoped_to_dictation_and_does_not_end_a_cancelled_hold() {
        let id = uuid::Uuid::new_v4();
        for trigger in [None, Some(CustomHotkey { key: 163, modifiers: 0, hold: true }),
                        Some(CustomHotkey { key: 120, modifiers: 0, hold: true })] {
            let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
            sm.configure(sm.preset, trigger, vec![], true, 0);
            let code = trigger.map_or(vk::RMENU, |k| u32::from(k.key));
            assert_eq!(sm.handle(key(27, true, 0)), KeyDecision::pass());
            sm.handle(key(27, false, 1));
            assert_eq!(sm.handle(key(code, true, 2)).event, Some(HotkeyEvent::HoldStarted));
            sm.cancel = Some((id, CustomHotkey::ESCAPE));
            let mut injected = key(27, true, 3);
            injected.is_injected = true;
            assert_eq!(sm.handle(injected), KeyDecision::pass());
            let cancel = sm.handle(key(27, true, 4));
            assert_eq!(cancel.event, Some(HotkeyEvent::CancelDictation(id)));
            assert!(cancel.suppress);
            assert_eq!(sm.handle(key(code, true, 5)).event, None);
            assert_eq!(sm.handle(key(code, false, 5)).event, None);
            let repeat = sm.handle(key(27, true, 6));
            assert!(repeat.suppress && repeat.event.is_none());
            assert!(sm.handle(key(27, false, 7)).suppress);
            assert_eq!(sm.handle(key(27, true, 8)), KeyDecision::pass());
            assert_eq!(sm.handle(key(code, true, 9)).event, Some(HotkeyEvent::HoldStarted));
            assert_eq!(sm.handle(key(code, false, 10)).event, Some(HotkeyEvent::HoldEnded));
        }
    }

    const ENGLISH: DictationAction = DictationAction::Translate(TranslationLanguage::English);
    const WARM: DictationAction = DictationAction::Style(RewriteToneStyle::Warm);

    fn with_keys(preset: HotkeyPreset, custom: Option<CustomHotkey>, keys: &[(DictationAction, u16, u8, bool)]) -> HotkeyStateMachine {
        let mut sm = HotkeyStateMachine::new(preset, true);
        let keys = keys.iter().map(|(action, key, modifiers, hold)| (*action, CustomHotkey { key: *key, modifiers: *modifiers, hold: *hold }));
        sm.configure(preset, custom, keys.collect(), true, 0);
        sm
    }

    fn with_key(preset: HotkeyPreset, custom: Option<CustomHotkey>, k: u16, modifiers: u8, hold: bool) -> HotkeyStateMachine {
        with_keys(preset, custom, &[(ENGLISH, k, modifiers, hold)])
    }

    /// Feeds key presses and returns the events they caused.
    fn events(sm: &mut HotkeyStateMachine, keys: &[(u32, bool)]) -> Vec<HotkeyEvent> {
        keys.iter().enumerate().filter_map(|(i, (code, down))| sm.handle(key(*code, *down, 1_000 + i as u64 * 60)).event).collect()
    }

    #[test]
    fn a_feature_key_works_next_to_every_dictation_key() {
        use HotkeyEvent::*;
        let (alt, space) = (vk::LMENU, vk::SPACE);
        // Alt+Shift+Space translates, Alt+Space still only dictates.
        let mut sm = with_key(HotkeyPreset::OptionSpace, None, 32, 6, false);
        assert_eq!(events(&mut sm, &[(alt, true), (space, true), (space, true), (space, false), (alt, false)]), [TogglePressed]);
        assert_eq!(events(&mut sm, &[(alt, true), (vk::LSHIFT, true), (space, true), (space, true), (space, false),
                                     (vk::LSHIFT, false), (alt, false)]), [ActionToggled(ENGLISH)]);
        // The first key of the chord is also the dictation key: only the chord counts.
        let tap = Some(CustomHotkey { key: 164, modifiers: 0, hold: false });
        let mut sm = with_key(HotkeyPreset::OptionSpace, tap, 32, 2, false);
        assert_eq!(events(&mut sm, &[(alt, true), (space, true), (space, false), (alt, false)]), [ActionToggled(ENGLISH)]);
        assert_eq!(events(&mut sm, &[(alt, true), (alt, false)]), [TogglePressed]);

        // Held to talk, and other keys do not end it.
        for (code, modifiers) in [(vk::RCONTROL, 0), (120, 0)] {
            for preset in HotkeyPreset::ALL {
                if preset == HotkeyPreset::RightControlDoubleTap && code == vk::RCONTROL { continue; }
                let mut sm = with_key(preset, None, code as u16, modifiers, true);
                assert_eq!(events(&mut sm, &[(code, true), (code, true), (65, true), (65, false), (vk::RMENU, true), (vk::RMENU, false)]),
                           [ActionHoldStarted(ENGLISH)], "{preset:?}");
                assert_eq!(events(&mut sm, &[(code, false)]), [HoldEnded], "{preset:?}");
                assert_eq!(events(&mut sm, &[(code, false)]), [], "{preset:?}");
            }
        }
        // A dictation key tapped meanwhile neither ends nor restarts the hold.
        let tap = Some(CustomHotkey { key: 163, modifiers: 0, hold: false });
        let mut sm = with_key(HotkeyPreset::OptionSpace, tap, 120, 0, true);
        assert_eq!(events(&mut sm, &[(120, true), (vk::RCONTROL, true), (vk::RCONTROL, false), (120, false)]),
                   [ActionHoldStarted(ENGLISH), HoldEnded]);
        assert_eq!(sm.release_all(), None);
        assert_eq!(events(&mut sm, &[(120, true)]), [ActionHoldStarted(ENGLISH)]);
        assert_eq!(sm.release_all(), Some(HoldEnded));
        assert_eq!(events(&mut sm, &[(120, true), (120, false)]), [ActionHoldStarted(ENGLISH), HoldEnded], "the key survives a reset");
    }

    #[test]
    fn a_feature_key_joins_a_dictation_being_held() {
        use HotkeyEvent::*;
        let right_alt = vk::RMENU;
        // Hold Right Alt to dictate, add Space to translate. Letting go of Right Alt ends either.
        let mut sm = with_key(HotkeyPreset::RightOptionHold, None, 32, 2, false);
        assert_eq!(events(&mut sm, &[(right_alt, true), (right_alt, false)]), [HoldStarted, HoldEnded]);
        assert_eq!(events(&mut sm, &[(right_alt, true), (vk::SPACE, true), (vk::SPACE, true), (vk::SPACE, false)]),
                   [HoldStarted, ActionDuringHold(ENGLISH)]);
        assert_eq!(events(&mut sm, &[(right_alt, false)]), [HoldEnded]);
        assert_eq!(events(&mut sm, &[(right_alt, true), (65, true), (65, false), (right_alt, false)]), [HoldStarted, HoldEnded],
                   "any other key still ends the hold");

        // Keyboard layouts where Right Alt is AltGr send a Ctrl first.
        assert_eq!(sm.handle(key(vk::LCONTROL, true, 100)).event, None);
        assert_eq!(sm.handle(key(right_alt, true, 101)).event, Some(HoldStarted));
        let space = sm.handle(key(vk::SPACE, true, 300));
        assert_eq!((space.event, space.suppress), (Some(ActionDuringHold(ENGLISH)), true));
        sm.handle(key(vk::SPACE, false, 320));
        assert_eq!(sm.handle(key(vk::LCONTROL, false, 400)).event, None);
        assert_eq!(sm.handle(key(right_alt, false, 401)).event, Some(HoldEnded));
        // Without that hold, AltGr is for typing characters.
        let mut sm = with_key(HotkeyPreset::ControlShiftSpace, None, 69, 2, false);
        sm.handle(key(vk::LCONTROL, true, 100));
        sm.handle(key(right_alt, true, 101));
        assert_eq!(sm.handle(key(69, true, 200)), KeyDecision::pass());

        // A chord with further modifiers, a single modifier, and a custom held key.
        let mut sm = with_key(HotkeyPreset::RightOptionHold, None, 84, 5, false);
        assert_eq!(events(&mut sm, &[(right_alt, true), (vk::LCONTROL, true), (vk::LSHIFT, true), (84, true), (84, false),
                                     (vk::LSHIFT, false), (vk::LCONTROL, false), (right_alt, false)]),
                   [HoldStarted, ActionDuringHold(ENGLISH), HoldEnded]);
        for hold in [false, true] {
            let mut sm = with_key(HotkeyPreset::RightOptionHold, None, 163, 0, hold);
            assert_eq!(events(&mut sm, &[(right_alt, true), (vk::RCONTROL, true), (vk::RCONTROL, true), (vk::RCONTROL, false), (right_alt, false)]),
                       [HoldStarted, ActionDuringHold(ENGLISH), HoldEnded]);
        }
        let held = Some(CustomHotkey { key: 163, modifiers: 0, hold: true });
        let mut sm = with_key(HotkeyPreset::OptionSpace, held, 32, 2, false);
        assert_eq!(events(&mut sm, &[(vk::RCONTROL, true), (vk::LMENU, true), (vk::SPACE, true), (vk::SPACE, false), (vk::LMENU, false),
                                     (vk::RCONTROL, false)]), [HoldStarted, ActionDuringHold(ENGLISH), HoldEnded]);
    }

    #[test]
    fn several_feature_keys_each_do_their_own_thing() {
        use HotkeyEvent::*;
        let (alt, one, two) = (vk::LMENU, 49, 50);
        let mut sm = with_keys(HotkeyPreset::OptionSpace, None, &[(ENGLISH, 49, 2, false), (WARM, 50, 2, true)]);
        assert_eq!(events(&mut sm, &[(alt, true), (one, true), (one, false), (two, true), (two, false), (vk::SPACE, true), (vk::SPACE, false), (alt, false)]),
                   [ActionToggled(ENGLISH), ActionHoldStarted(WARM), HoldEnded, TogglePressed]);
        assert_eq!(events(&mut sm, &[(one, true), (one, false)]), [], "without Alt it is only a digit");
        // Pressed during another's hold, the later one counts and the hold goes on.
        assert_eq!(events(&mut sm, &[(alt, true), (two, true), (one, true), (one, false), (two, false), (alt, false)]),
                   [ActionHoldStarted(WARM), ActionDuringHold(ENGLISH), HoldEnded]);
        // The same key with other modifiers is another shortcut, also while a modifier is held to talk.
        let mut sm = with_keys(HotkeyPreset::RightOptionHold, None, &[(ENGLISH, 49, 0, false), (WARM, 49, 2, false)]);
        assert_eq!(events(&mut sm, &[(vk::RMENU, true), (one, true), (one, false), (vk::RMENU, false), (one, true), (one, false)]),
                   [HoldStarted, ActionDuringHold(WARM), HoldEnded, ActionToggled(ENGLISH)]);
        // Two bare modifiers.
        let mut sm = with_keys(HotkeyPreset::OptionSpace, None, &[(ENGLISH, 163, 0, false), (WARM, 161, 0, false)]);
        assert_eq!(events(&mut sm, &[(vk::RCONTROL, true), (vk::RCONTROL, false), (vk::RSHIFT, true), (vk::RSHIFT, false)]),
                   [ActionToggled(ENGLISH), ActionToggled(WARM)]);
        assert_eq!(events(&mut sm, &[(vk::RCONTROL, true), (vk::RSHIFT, true), (vk::RSHIFT, false), (vk::RCONTROL, false)]), []);
    }

    #[test]
    fn a_held_feature_key_can_start_the_dictation_shortcut() {
        use HotkeyEvent::*;
        // Right Alt alone translates while held, and Alt+Space keeps toggling dictation with either Alt key.
        let custom = Some(CustomHotkey { key: 90, modifiers: 2, hold: false });
        for (custom, code) in [(None, vk::SPACE), (custom, 90)] {
            let mut sm = with_key(HotkeyPreset::OptionSpace, custom, 165, 0, true);
            let right_alt = vk::RMENU;
            assert_eq!(events(&mut sm, &[(right_alt, true), (right_alt, false)]), [ActionHoldStarted(ENGLISH), HoldEnded]);
            assert_eq!(events(&mut sm, &[(right_alt, true), (code, true), (code, true), (code, false), (right_alt, true), (right_alt, false)]),
                       [ActionHoldStarted(ENGLISH), ToggledDuringHold]);
            assert_eq!(events(&mut sm, &[(vk::LMENU, true), (code, true), (code, false), (vk::LMENU, false)]), [TogglePressed]);
        }
    }

    #[test]
    fn cancelling_a_held_feature_key_ignores_the_key_until_it_is_released() {
        let id = uuid::Uuid::new_v4();
        for code in [vk::RCONTROL, 120] {
            let mut sm = with_key(HotkeyPreset::RightOptionHold, None, code as u16, 0, true);
            assert_eq!(events(&mut sm, &[(code, true)]), [HotkeyEvent::ActionHoldStarted(ENGLISH)]);
            sm.cancel = Some((id, CustomHotkey::ESCAPE));
            assert_eq!(events(&mut sm, &[(27, true), (27, false), (code, true), (code, false)]), [HotkeyEvent::CancelDictation(id)]);
            assert_eq!(events(&mut sm, &[(code, true), (code, false)]), [HotkeyEvent::ActionHoldStarted(ENGLISH), HotkeyEvent::HoldEnded]);
        }
    }

    #[test]
    fn cancel_supports_a_chord_during_alt_hold_and_clean_modifier_taps() {
        let id = uuid::Uuid::new_v4();
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        sm.handle(key(vk::RMENU, true, 1));
        sm.cancel = Some((id, CustomHotkey { key: 75, modifiers: 5, hold: false }));
        assert_eq!(sm.handle(key(vk::RCONTROL, true, 2)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RSHIFT, true, 3)), KeyDecision::pass());
        assert_eq!(sm.handle(key(75, true, 4)).event, Some(HotkeyEvent::CancelDictation(id)));
        assert_eq!(sm.handle(key(vk::RMENU, false, 5)).event, None);
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        sm.cancel = Some((id, CustomHotkey { key: 163, modifiers: 0, hold: false }));
        sm.handle(key(vk::RCONTROL, true, 1));
        sm.handle(key(67, true, 2));
        assert_eq!(sm.handle(key(vk::RCONTROL, false, 3)).event, None);
        sm.handle(key(vk::RCONTROL, true, 4));
        assert_eq!(sm.handle(key(vk::RCONTROL, false, 5)).event, Some(HotkeyEvent::CancelDictation(id)));
    }

    #[test]
    fn custom_chord_capture_exact_match_repeat_and_early_modifier_release() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, false);
        let mut k = CustomHotkey { key: 75, modifiers: 5, hold: false };
        sm.configure(sm.preset, None, vec![], false, 1);
        sm.handle(key(vk::LCONTROL, true, 1));
        sm.handle(key(vk::RSHIFT, true, 2));
        assert_eq!(sm.handle(key(75, true, 3)).event, Some(HotkeyEvent::Captured(k)));
        assert!(sm.handle(key(75, false, 4)).suppress);
        assert!(sm.handle(key(vk::RSHIFT, false, 5)).event.is_none());
        k.hold = true;
        sm.configure(sm.preset, Some(k), vec![], true, 0);
        assert_eq!(sm.handle(key(75, true, 6)), KeyDecision::pass());
        sm.handle(key(75, false, 7));
        sm.handle(key(vk::RSHIFT, true, 8));
        assert_eq!(sm.handle(key(75, true, 9)).event, Some(HotkeyEvent::HoldStarted));
        sm.handle(key(vk::RSHIFT, false, 10));
        let repeat = sm.handle(key(75, true, 11));
        assert!(repeat.suppress && repeat.event.is_none());
        assert_eq!(sm.handle(key(75, false, 12)).event, Some(HotkeyEvent::HoldEnded));
        sm.handle(key(vk::RSHIFT, true, 13));
        k.hold = false;
        sm.configure(sm.preset, Some(k), vec![], true, 0);
        assert_eq!(sm.handle(key(75, true, 14)).event, Some(HotkeyEvent::TogglePressed));
        assert!(sm.handle(key(75, true, 15)).event.is_none());
        assert!(sm.handle(key(75, false, 16)).suppress);
    }

    #[test]
    fn custom_control_hold_is_independent_of_double_tap() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightControlDoubleTap, false);
        let k = CustomHotkey { key: 163, modifiers: 0, hold: true };
        sm.configure(sm.preset, None, vec![], false, 1);
        assert!(sm.handle(key(vk::RCONTROL, true, 0)).event.is_none());
        assert_eq!(sm.handle(key(vk::RCONTROL, false, 1)).event, Some(HotkeyEvent::Captured(k)));
        sm.configure(sm.preset, Some(k), vec![], true, 0);
        assert_eq!(sm.handle(key(vk::RCONTROL, true, 2)).event, Some(HotkeyEvent::HoldStarted));
        assert_eq!(sm.configure(sm.preset, None, vec![], true, 0), Some(HotkeyEvent::HoldEnded));
        assert_eq!(sm.handle(key(vk::RCONTROL, false, 3)), KeyDecision::pass());
        sm.configure(sm.preset, None, vec![], false, 1);
        assert_eq!(sm.handle(key(27, true, 4)).event, Some(HotkeyEvent::CancelCapture));
    }

    #[test]
    fn only_two_clean_right_control_taps_toggle_on_release() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightControlDoubleTap, true);
        let tap = |sm: &mut HotkeyStateMachine, t| {
            assert_eq!(sm.handle(key(vk::RCONTROL, true, t)), KeyDecision::pass());
            let up = sm.handle(key(vk::RCONTROL, false, t + 55));
            assert!(!up.suppress);
            up.event
        };
        assert_eq!(tap(&mut sm, 0), None);
        assert_eq!(tap(&mut sm, 135), Some(HotkeyEvent::TogglePressed));
        assert_eq!(tap(&mut sm, 235), None);
        assert_eq!(tap(&mut sm, 725), None);
        for vk in [vk::LCONTROL, vk::LSHIFT, vk::RMENU, 0x43, 0x56] {
            for (code, down) in [(vk::RCONTROL, true), (vk, true), (vk, false), (vk::RCONTROL, false)] {
                assert_eq!(sm.handle(key(code, down, 800)), KeyDecision::pass());
            }
            assert_eq!(tap(&mut sm, 850), None);
        }
        assert_eq!(sm.handle(key(vk::RCONTROL, true, 950)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RCONTROL, true, 1260)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RCONTROL, false, 1270)), KeyDecision::pass());
        assert_eq!(tap(&mut sm, 1320), None);
        sm.update(HotkeyPreset::RightControlDoubleTap, false);
        sm.update(HotkeyPreset::RightControlDoubleTap, true);
        assert_eq!(tap(&mut sm, 1450), None);
        let mut event = key(vk::CONTROL, true, 1570);
        event.is_extended = true;
        assert_eq!(sm.handle(event), KeyDecision::pass());
        event.is_key_down = false;
        event.timestamp_ms += 40;
        assert_eq!(sm.handle(event).event, Some(HotkeyEvent::TogglePressed));
    }

    #[test]
    fn alt_mask_only_on_recognized_chord_and_repeat_never_leaks_space() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        for code in [vk::LMENU, vk::RMENU] {
            assert_eq!(sm.handle(key(code, true, 10)), KeyDecision::pass());
            let chord = sm.handle(key(vk::SPACE, true, 12));
            assert!(sm.mask_alt_menu(&chord));
            assert_eq!(sm.handle(key(code, false, 15)), KeyDecision::pass());
            let repeat = sm.handle(key(vk::SPACE, true, 18));
            assert!(repeat.suppress && !sm.mask_alt_menu(&repeat));
            assert!(sm.handle(key(vk::SPACE, false, 21)).suppress);
            assert_eq!(sm.handle(key(vk::SPACE, true, 30)), KeyDecision::pass());
            assert_eq!(sm.handle(key(vk::SPACE, false, 36)), KeyDecision::pass());
        }
        sm.handle(key(vk::LMENU, true, 40));
        let tab = sm.handle(key(9, true, 42));
        assert!(!sm.mask_alt_menu(&tab) && !tab.suppress);
        sm.handle(key(vk::LMENU, false, 44));
        sm.update(HotkeyPreset::ControlShiftSpace, true);
        sm.handle(key(vk::LCONTROL, true, 50));
        sm.handle(key(vk::LSHIFT, true, 52));
        let ctrl = sm.handle(key(vk::SPACE, true, 54));
        assert!(ctrl.suppress && !sm.mask_alt_menu(&ctrl));
    }

    #[test]
    fn missed_key_ups_neither_kill_the_shortcut_nor_arm_a_plain_space() {
        let up = |_: u32| false;
        let press = |sm: &mut HotkeyStateMachine, code, down, t, is_down: &dyn Fn(u32) -> bool| {
            let input = key(code, down, t);
            let resynced = sm.resync(&input, is_down);
            (resynced, sm.handle(input))
        };
        // Win+L: the lock screen gets the Win key-up.
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        press(&mut sm, vk::LWIN, true, 100, &up);
        press(&mut sm, 0x4C, true, 150, &up);
        press(&mut sm, vk::LMENU, true, 60_000, &up);
        let held = |code| code == vk::LMENU;
        assert_eq!(press(&mut sm, vk::SPACE, true, 60_100, &held).1.event, Some(HotkeyEvent::TogglePressed));

        // Ctrl+Alt+Del, then Ctrl+C, then a plain Space.
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        press(&mut sm, vk::LCONTROL, true, 100, &up);
        press(&mut sm, vk::LMENU, true, 150, &up);
        for (code, down, t) in [(vk::LCONTROL, true, 60_000), (0x43, true, 60_100), (0x43, false, 60_150), (vk::LCONTROL, false, 60_200)] {
            press(&mut sm, code, down, t, &up);
        }
        let space = press(&mut sm, vk::SPACE, true, 60_500, &up).1;
        assert_eq!((space.event, space.suppress), (None, false));

        // Keys that are really held are left alone, even after a long pause.
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        press(&mut sm, vk::LMENU, true, 100, &up);
        assert_eq!(press(&mut sm, vk::SPACE, true, 9_000, &held).1.event, Some(HotkeyEvent::TogglePressed));

        // A UAC prompt during hold-to-talk ends the hold once.
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        press(&mut sm, vk::RMENU, true, 100, &up);
        assert_eq!(sm.release_all(), Some(HotkeyEvent::HoldEnded));
        assert_eq!(sm.release_all(), None);
        assert_eq!(press(&mut sm, vk::RMENU, true, 5_000, &up).1.event, Some(HotkeyEvent::HoldStarted));
        assert_eq!(press(&mut sm, 0x41, true, 9_000, &up).0, Some(HotkeyEvent::HoldEnded));
    }

    #[test]
    fn releasing_a_held_alt_does_not_open_the_menu() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        let down = key(vk::RMENU, true, 100);
        let decision = sm.handle(down);
        assert!(!release_opens_menu(&down, &decision), "a mask before the key-down has no effect");
        let up = key(vk::RMENU, false, 900);
        let decision = sm.handle(up);
        assert!(release_opens_menu(&up, &decision));
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        sm.handle(key(vk::LMENU, true, 100));
        let up = key(vk::LMENU, false, 200);
        let decision = sm.handle(up);
        assert!(!release_opens_menu(&up, &decision), "an ordinary Alt press still opens the menu");
    }

    #[test]
    fn option_space_toggles_and_suppresses_without_repeat() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::OptionSpace, true);
        assert_eq!(sm.handle(key(vk::LMENU, true, 10)), KeyDecision::pass());
        assert_eq!(
            sm.handle(key(vk::SPACE, true, 20)),
            KeyDecision {
                event: Some(HotkeyEvent::TogglePressed),
                suppress: true,
            }
        );
        // Auto-repeat while held must not re-fire, still suppressed.
        assert_eq!(
            sm.handle(key(vk::SPACE, true, 80)),
            KeyDecision {
                event: None,
                suppress: true,
            }
        );
        assert_eq!(
            sm.handle(key(vk::SPACE, false, 100)),
            KeyDecision {
                event: None,
                suppress: true,
            }
        );
        // With extra Ctrl held, must NOT trigger.
        assert_eq!(sm.handle(key(vk::LCONTROL, true, 110)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::SPACE, true, 120)), KeyDecision::pass());
    }

    #[test]
    fn control_shift_space_toggles_only_with_exact_modifiers() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::ControlShiftSpace, true);
        assert_eq!(sm.handle(key(vk::LCONTROL, true, 10)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::SPACE, true, 20)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::SPACE, false, 30)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::LSHIFT, true, 40)), KeyDecision::pass());
        assert_eq!(
            sm.handle(key(vk::SPACE, true, 50)),
            KeyDecision {
                event: Some(HotkeyEvent::TogglePressed),
                suppress: true,
            }
        );
        assert_eq!(
            sm.handle(key(vk::SPACE, false, 60)),
            KeyDecision {
                event: None,
                suppress: true,
            }
        );
        // Adding Alt blocks Ctrl+Shift+Space.
        assert_eq!(sm.handle(key(vk::LMENU, true, 70)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::SPACE, true, 80)), KeyDecision::pass());
    }

    #[test]
    fn cancelling_altgr_hold_never_submits_or_restarts_the_utterance() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        let id = uuid::Uuid::new_v4();
        sm.handle(key(vk::LCONTROL, true, 1));
        assert_eq!(sm.handle(key(vk::RMENU, true, 2)).event, Some(HotkeyEvent::HoldStarted));
        sm.cancel = Some((id, CustomHotkey::ESCAPE));
        assert_eq!(sm.handle(key(27, true, 3)), KeyDecision {
            event: Some(HotkeyEvent::CancelDictation(id)), suppress: true,
        });
        assert!(sm.handle(key(27, false, 4)).suppress);
        assert_eq!(sm.handle(key(vk::LCONTROL, true, 5)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RMENU, true, 6)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::LCONTROL, false, 7)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RMENU, false, 8)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RMENU, true, 10)).event, Some(HotkeyEvent::HoldStarted));
        assert_eq!(sm.handle(key(vk::RMENU, false, 11)).event, Some(HotkeyEvent::HoldEnded));
    }

    #[test]
    fn right_option_hold_and_altgr_cancel_behavior() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        // Synthetic AltGr: non-extended LCONTROL within 50ms before RMENU.
        let mut lc = key(vk::LCONTROL, true, 100);
        lc.is_extended = false;
        assert_eq!(sm.handle(lc), KeyDecision::pass());
        assert_eq!(
            sm.handle(key(vk::RMENU, true, 110)),
            KeyDecision {
                event: Some(HotkeyEvent::HoldStarted),
                suppress: false,
            }
        );
        // Synthetic AltGr repeat of LCONTROL does not cancel hold.
        let mut lc_rep = key(vk::LCONTROL, true, 200);
        lc_rep.is_extended = false;
        assert_eq!(sm.handle(lc_rep), KeyDecision::pass());
        sm.cancel = Some((uuid::Uuid::new_v4(), CustomHotkey::ESCAPE));
        // Pressing another key (e.g. 'E' = 0x45) ends hold once.
        assert_eq!(
            sm.handle(key(0x45, true, 210)),
            KeyDecision {
                event: Some(HotkeyEvent::HoldEnded),
                suppress: false,
            }
        );
        // Releasing RMENU afterwards does NOT emit a second HoldEnded.
        assert_eq!(sm.handle(key(vk::LCONTROL, false, 230)), KeyDecision::pass());
        assert_eq!(sm.handle(key(vk::RMENU, false, 235)), KeyDecision::pass());

        // Subsequent clean Right Alt hold fires start and end once.
        assert_eq!(
            sm.handle(key(vk::RMENU, true, 500)),
            KeyDecision {
                event: Some(HotkeyEvent::HoldStarted),
                suppress: false,
            }
        );
        assert_eq!(sm.handle(key(vk::RMENU, true, 600)), KeyDecision::pass());
        assert_eq!(
            sm.handle(key(vk::RMENU, false, 900)),
            KeyDecision {
                event: Some(HotkeyEvent::HoldEnded),
                suppress: false,
            }
        );
    }

    #[test]
    fn ignores_injected_and_marked_events() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        let mut injected = key(vk::RMENU, true, 10);
        injected.is_injected = true;
        assert_eq!(sm.handle(injected), KeyDecision::pass());

        let mut marked = key(vk::RMENU, true, 20);
        marked.extra_info = INJECTED_EVENT_MARKER;
        assert_eq!(sm.handle(marked), KeyDecision::pass());
    }

    #[test]
    fn update_ends_active_hold_when_disabled_or_switched() {
        let mut sm = HotkeyStateMachine::new(HotkeyPreset::RightOptionHold, true);
        assert_eq!(
            sm.handle(key(vk::RMENU, true, 10)).event,
            Some(HotkeyEvent::HoldStarted)
        );
        assert_eq!(
            sm.update(HotkeyPreset::OptionSpace, true),
            Some(HotkeyEvent::HoldEnded)
        );
        assert_eq!(sm.update(HotkeyPreset::OptionSpace, false), None);
    }
}
