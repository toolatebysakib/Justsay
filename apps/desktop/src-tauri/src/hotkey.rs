use kotha_core::AppConfig;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[cfg(not(windows))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Wait window during which pressing Right Ctrl after Right Alt promotes a PTT hold
/// into a Hands-Free toggle session cleanly (for staggered two-key chord presses).
const CHORD_PROMOTE_WINDOW: Duration = Duration::from_millis(280);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTrigger {
    None,
    PushToTalk,
    Toggle,
    Translate,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PhysicalKey {
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    LeftShift,
    RightShift,
    LeftWin,
    RightWin,
    Space,
    Tab,
    Enter,
    Escape,
    Backspace,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    CapsLock,
    Backquote,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Letter(u8), // b'A'..=b'Z'
    Digit(u8),  // b'0'..=b'9'
    FnKey(u8),  // 1..=24
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyMatcher {
    Exact(PhysicalKey),
    AnyCtrl,
    AnyAlt,
    AnyShift,
    AnyWin,
}

impl KeyMatcher {
    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::AnyCtrl
                | Self::AnyAlt
                | Self::AnyShift
                | Self::AnyWin
                | Self::Exact(
                    PhysicalKey::LeftCtrl
                        | PhysicalKey::RightCtrl
                        | PhysicalKey::LeftAlt
                        | PhysicalKey::RightAlt
                        | PhysicalKey::LeftShift
                        | PhysicalKey::RightShift
                        | PhysicalKey::LeftWin
                        | PhysicalKey::RightWin
                )
        )
    }

    pub fn is_sided_modifier(self) -> bool {
        matches!(
            self,
            Self::Exact(
                PhysicalKey::LeftCtrl
                    | PhysicalKey::RightCtrl
                    | PhysicalKey::LeftAlt
                    | PhysicalKey::RightAlt
                    | PhysicalKey::LeftShift
                    | PhysicalKey::RightShift
                    | PhysicalKey::LeftWin
                    | PhysicalKey::RightWin
            )
        )
    }

    pub fn matches_key(self, key: PhysicalKey) -> bool {
        match self {
            Self::Exact(k) => k == key,
            Self::AnyCtrl => matches!(key, PhysicalKey::LeftCtrl | PhysicalKey::RightCtrl),
            Self::AnyAlt => matches!(key, PhysicalKey::LeftAlt | PhysicalKey::RightAlt),
            Self::AnyShift => matches!(key, PhysicalKey::LeftShift | PhysicalKey::RightShift),
            Self::AnyWin => matches!(key, PhysicalKey::LeftWin | PhysicalKey::RightWin),
        }
    }

    fn sort_rank(self) -> (u8, u8) {
        match self {
            Self::AnyCtrl => (1, 0),
            Self::Exact(PhysicalKey::LeftCtrl) => (1, 1),
            Self::Exact(PhysicalKey::RightCtrl) => (1, 2),
            Self::AnyAlt => (2, 0),
            Self::Exact(PhysicalKey::LeftAlt) => (2, 1),
            Self::Exact(PhysicalKey::RightAlt) => (2, 2),
            Self::AnyShift => (3, 0),
            Self::Exact(PhysicalKey::LeftShift) => (3, 1),
            Self::Exact(PhysicalKey::RightShift) => (3, 2),
            Self::AnyWin => (4, 0),
            Self::Exact(PhysicalKey::LeftWin) => (4, 1),
            Self::Exact(PhysicalKey::RightWin) => (4, 2),
            Self::Exact(_) => (5, 0),
        }
    }

    pub fn display_token(self) -> String {
        match self {
            Self::AnyCtrl => "Ctrl".into(),
            Self::AnyAlt => "Alt".into(),
            Self::AnyShift => "Shift".into(),
            Self::AnyWin => "Super".into(),
            Self::Exact(k) => match k {
                PhysicalKey::LeftCtrl => "Left Ctrl".into(),
                PhysicalKey::RightCtrl => "Right Ctrl".into(),
                PhysicalKey::LeftAlt => "Left Alt".into(),
                PhysicalKey::RightAlt => "Right Alt".into(),
                PhysicalKey::LeftShift => "Left Shift".into(),
                PhysicalKey::RightShift => "Right Shift".into(),
                PhysicalKey::LeftWin => "Left Super".into(),
                PhysicalKey::RightWin => "Right Super".into(),
                PhysicalKey::Space => "Space".into(),
                PhysicalKey::Tab => "Tab".into(),
                PhysicalKey::Enter => "Enter".into(),
                PhysicalKey::Escape => "Escape".into(),
                PhysicalKey::Backspace => "Backspace".into(),
                PhysicalKey::Insert => "Insert".into(),
                PhysicalKey::Delete => "Delete".into(),
                PhysicalKey::Home => "Home".into(),
                PhysicalKey::End => "End".into(),
                PhysicalKey::PageUp => "PageUp".into(),
                PhysicalKey::PageDown => "PageDown".into(),
                PhysicalKey::Up => "Up".into(),
                PhysicalKey::Down => "Down".into(),
                PhysicalKey::Left => "Left".into(),
                PhysicalKey::Right => "Right".into(),
                PhysicalKey::CapsLock => "CapsLock".into(),
                PhysicalKey::Backquote => "`".into(),
                PhysicalKey::Minus => "-".into(),
                PhysicalKey::Equal => "=".into(),
                PhysicalKey::BracketLeft => "[".into(),
                PhysicalKey::BracketRight => "]".into(),
                PhysicalKey::Backslash => "\\".into(),
                PhysicalKey::Semicolon => ";".into(),
                PhysicalKey::Quote => "'".into(),
                PhysicalKey::Comma => ",".into(),
                PhysicalKey::Period => ".".into(),
                PhysicalKey::Slash => "/".into(),
                PhysicalKey::Letter(c) => (c as char).to_string(),
                PhysicalKey::Digit(d) => (d as char).to_string(),
                PhysicalKey::FnKey(n) => format!("F{n}"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub matchers: Vec<KeyMatcher>,
    pub canonical: String,
}

impl ParsedShortcut {
    pub fn is_satisfied_by(&self, held: &HashSet<PhysicalKey>) -> bool {
        if self.matchers.is_empty() {
            return false;
        }
        // Every matcher must match a currently held physical key
        if !self
            .matchers
            .iter()
            .all(|m| held.iter().any(|&k| m.matches_key(k)))
        {
            return false;
        }
        // Forbid extra unrelated modifiers so e.g. Right Ctrl+Right Alt doesn't match Right Alt alone
        let held_mods: Vec<PhysicalKey> = held
            .iter()
            .copied()
            .filter(|k| KeyMatcher::Exact(*k).is_modifier())
            .collect();
        held_mods
            .iter()
            .all(|&mod_key| self.matchers.iter().any(|m| m.matches_key(mod_key)))
    }

    pub fn is_single_standalone_key(&self) -> bool {
        self.matchers.len() == 1
    }

    pub fn requires_native_hook(&self) -> bool {
        let has_non_mod = self.matchers.iter().any(|m| !m.is_modifier());
        let has_sided = self.matchers.iter().any(|m| m.is_sided_modifier());
        !has_non_mod || has_sided
    }

    pub fn canonical_contains_non_modifier(&self) -> bool {
        self.matchers.iter().any(|m| !m.is_modifier())
    }
}

fn parse_token(raw: &str) -> Result<KeyMatcher, String> {
    let norm = raw
        .trim()
        .to_ascii_lowercase()
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("");

    match norm.as_str() {
        "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => Ok(KeyMatcher::AnyCtrl),
        "rctrl" | "rightctrl" | "rightcontrol" | "controlright" | "ctrlright" => {
            Ok(KeyMatcher::Exact(PhysicalKey::RightCtrl))
        }
        "lctrl" | "leftctrl" | "leftcontrol" | "controlleft" | "ctrlleft" => {
            Ok(KeyMatcher::Exact(PhysicalKey::LeftCtrl))
        }
        "alt" | "option" => Ok(KeyMatcher::AnyAlt),
        "ralt" | "rightalt" | "altright" | "altgr" | "rightoption" | "optionright" => {
            Ok(KeyMatcher::Exact(PhysicalKey::RightAlt))
        }
        "lalt" | "leftalt" | "altleft" | "leftoption" | "optionleft" => {
            Ok(KeyMatcher::Exact(PhysicalKey::LeftAlt))
        }
        "shift" => Ok(KeyMatcher::AnyShift),
        "rshift" | "rightshift" | "shiftright" => Ok(KeyMatcher::Exact(PhysicalKey::RightShift)),
        "lshift" | "leftshift" | "shiftleft" => Ok(KeyMatcher::Exact(PhysicalKey::LeftShift)),
        "super" | "meta" | "win" | "cmd" | "command" | "os" => Ok(KeyMatcher::AnyWin),
        "rwin" | "rightwin" | "rsuper" | "rightsuper" | "superright" | "metaright"
        | "rightmeta" | "osright" => Ok(KeyMatcher::Exact(PhysicalKey::RightWin)),
        "lwin" | "leftwin" | "lsuper" | "leftsuper" | "superleft" | "metaleft"
        | "leftmeta" | "osleft" => Ok(KeyMatcher::Exact(PhysicalKey::LeftWin)),
        "space" | "spacebar" => Ok(KeyMatcher::Exact(PhysicalKey::Space)),
        "tab" => Ok(KeyMatcher::Exact(PhysicalKey::Tab)),
        "enter" | "return" => Ok(KeyMatcher::Exact(PhysicalKey::Enter)),
        "esc" | "escape" => Ok(KeyMatcher::Exact(PhysicalKey::Escape)),
        "backspace" | "bksp" => Ok(KeyMatcher::Exact(PhysicalKey::Backspace)),
        "insert" | "ins" => Ok(KeyMatcher::Exact(PhysicalKey::Insert)),
        "delete" | "del" => Ok(KeyMatcher::Exact(PhysicalKey::Delete)),
        "home" => Ok(KeyMatcher::Exact(PhysicalKey::Home)),
        "end" => Ok(KeyMatcher::Exact(PhysicalKey::End)),
        "pageup" | "pgup" => Ok(KeyMatcher::Exact(PhysicalKey::PageUp)),
        "pagedown" | "pgdn" => Ok(KeyMatcher::Exact(PhysicalKey::PageDown)),
        "up" | "arrowup" => Ok(KeyMatcher::Exact(PhysicalKey::Up)),
        "down" | "arrowdown" => Ok(KeyMatcher::Exact(PhysicalKey::Down)),
        "left" | "arrowleft" => Ok(KeyMatcher::Exact(PhysicalKey::Left)),
        "right" | "arrowright" => Ok(KeyMatcher::Exact(PhysicalKey::Right)),
        "capslock" => Ok(KeyMatcher::Exact(PhysicalKey::CapsLock)),
        "backquote" | "grave" | "`" => Ok(KeyMatcher::Exact(PhysicalKey::Backquote)),
        "minus" | "-" => Ok(KeyMatcher::Exact(PhysicalKey::Minus)),
        "equal" | "equals" | "=" => Ok(KeyMatcher::Exact(PhysicalKey::Equal)),
        "bracketleft" | "[" => Ok(KeyMatcher::Exact(PhysicalKey::BracketLeft)),
        "bracketright" | "]" => Ok(KeyMatcher::Exact(PhysicalKey::BracketRight)),
        "backslash" | "\\" => Ok(KeyMatcher::Exact(PhysicalKey::Backslash)),
        "semicolon" | ";" => Ok(KeyMatcher::Exact(PhysicalKey::Semicolon)),
        "quote" | "'" => Ok(KeyMatcher::Exact(PhysicalKey::Quote)),
        "comma" | "," => Ok(KeyMatcher::Exact(PhysicalKey::Comma)),
        "period" | "." => Ok(KeyMatcher::Exact(PhysicalKey::Period)),
        "slash" | "/" => Ok(KeyMatcher::Exact(PhysicalKey::Slash)),
        other => {
            if other.len() == 1 {
                let b = other.as_bytes()[0];
                if b.is_ascii_alphabetic() {
                    return Ok(KeyMatcher::Exact(PhysicalKey::Letter(b.to_ascii_uppercase())));
                }
                if b.is_ascii_digit() {
                    return Ok(KeyMatcher::Exact(PhysicalKey::Digit(b)));
                }
            }
            if let Some(rest) = other.strip_prefix('f') {
                if let Ok(n) = rest.parse::<u8>() {
                    if (1..=24).contains(&n) {
                        return Ok(KeyMatcher::Exact(PhysicalKey::FnKey(n)));
                    }
                }
            }
            Err(format!("Unrecognized key token '{raw}'"))
        }
    }
}

pub fn parse_shortcut(raw: &str) -> Result<ParsedShortcut, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Shortcut cannot be empty".into());
    }

    let mut matchers = Vec::new();
    let mut non_mod_count = 0usize;

    for part in trimmed.split('+') {
        let m = parse_token(part)?;
        if !m.is_modifier() {
            non_mod_count += 1;
        }
        if !matchers.contains(&m) {
            matchers.push(m);
        }
    }

    if matchers.is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    if non_mod_count > 1 {
        return Err(format!(
            "Shortcut '{raw}' cannot contain more than one primary non-modifier key"
        ));
    }

    matchers.sort_by_key(|m| (m.sort_rank(), m.display_token()));
    let canonical = matchers
        .iter()
        .map(|m| m.display_token())
        .collect::<Vec<_>>()
        .join("+");

    Ok(ParsedShortcut {
        matchers,
        canonical,
    })
}

pub fn normalize_shortcut(raw: &str) -> String {
    if let Ok(parsed) = parse_shortcut(raw) {
        return parsed.canonical;
    }
    raw.split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

pub fn validate_shortcut(raw: &str) -> Result<String, String> {
    let parsed = parse_shortcut(raw)?;
    Ok(parsed.canonical)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookAction {
    StartPtt,
    StopPtt,
    StartTranslate,
    StopTranslate,
    PromotePttToToggle,
    ToggleDictation,
    CancelDictation,
}

#[derive(Debug, Clone)]
pub struct HookOutcome {
    pub action: Option<HookAction>,
    pub suppress_event: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookSessionState {
    Idle,
    PttHeld,
    TranslateHeld,
    HandsFreeActive,
}

#[derive(Debug)]
pub struct HookStateMachine {
    pub ptt: Option<ParsedShortcut>,
    pub toggle: Option<ParsedShortcut>,
    pub translate: Option<ParsedShortcut>,
    pub escape_enabled: bool,
    pub suspended: bool,
    pub session_state: HookSessionState,
    held: HashSet<PhysicalKey>,
    suppressed_keys: HashSet<PhysicalKey>,
    ptt_started_at: Option<Instant>,
    wait_toggle_release: bool,
}

impl HookStateMachine {
    pub fn new(ptt: Option<ParsedShortcut>, toggle: Option<ParsedShortcut>) -> Self {
        Self::with_translate(ptt, toggle, None)
    }

    pub fn with_translate(
        ptt: Option<ParsedShortcut>,
        toggle: Option<ParsedShortcut>,
        translate: Option<ParsedShortcut>,
    ) -> Self {
        Self {
            ptt,
            toggle,
            translate,
            escape_enabled: false,
            suspended: false,
            session_state: HookSessionState::Idle,
            held: HashSet::new(),
            suppressed_keys: HashSet::new(),
            ptt_started_at: None,
            wait_toggle_release: false,
        }
    }

    pub fn update_shortcuts(&mut self, ptt: Option<ParsedShortcut>, toggle: Option<ParsedShortcut>) {
        self.ptt = ptt;
        self.toggle = toggle;
    }

    pub fn update_all_shortcuts(
        &mut self,
        ptt: Option<ParsedShortcut>,
        toggle: Option<ParsedShortcut>,
        translate: Option<ParsedShortcut>,
    ) {
        self.ptt = ptt;
        self.toggle = toggle;
        self.translate = translate;
    }

    pub fn set_suspended(&mut self, suspended: bool) {
        if self.suspended != suspended {
            self.suspended = suspended;
            self.held.clear();
            self.suppressed_keys.clear();
            self.wait_toggle_release = false;
        }
    }

    pub fn set_escape_enabled(&mut self, enabled: bool) {
        self.escape_enabled = enabled;
        if !enabled && self.session_state == HookSessionState::HandsFreeActive {
            self.session_state = HookSessionState::Idle;
        }
    }

    pub fn reset_active_state(&mut self) {
        self.session_state = HookSessionState::Idle;
        self.ptt_started_at = None;
        self.escape_enabled = false;
        self.wait_toggle_release = false;
    }

    fn matches_ptt(&self) -> bool {
        self.ptt
            .as_ref()
            .is_some_and(|s| s.is_satisfied_by(&self.held))
    }

    fn matches_toggle(&self) -> bool {
        self.toggle
            .as_ref()
            .is_some_and(|s| s.is_satisfied_by(&self.held))
    }

    fn matches_translate(&self) -> bool {
        self.translate
            .as_ref()
            .is_some_and(|s| s.is_satisfied_by(&self.held))
    }

    fn should_suppress_single_key(shortcut: &Option<ParsedShortcut>, key: PhysicalKey) -> bool {
        if let Some(sc) = shortcut {
            if sc.is_single_standalone_key() && sc.matchers[0].matches_key(key) {
                return matches!(
                    key,
                    PhysicalKey::LeftAlt
                        | PhysicalKey::RightAlt
                        | PhysicalKey::LeftWin
                        | PhysicalKey::RightWin
                ) || !KeyMatcher::Exact(key).is_modifier();
            }
        }
        false
    }

    fn should_suppress_single_ptt_key(&self, key: PhysicalKey) -> bool {
        Self::should_suppress_single_key(&self.ptt, key)
    }

    fn should_suppress_single_translate_key(&self, key: PhysicalKey) -> bool {
        Self::should_suppress_single_key(&self.translate, key)
    }

    fn record_down_outcome(
        &mut self,
        key: PhysicalKey,
        action: Option<HookAction>,
        suppress_event: bool,
    ) -> HookOutcome {
        if suppress_event {
            self.suppressed_keys.insert(key);
        }
        HookOutcome {
            action,
            suppress_event,
        }
    }

    pub fn on_key_event(&mut self, key: PhysicalKey, is_down: bool, now: Instant) -> HookOutcome {
        if self.suspended {
            return HookOutcome {
                action: None,
                suppress_event: false,
            };
        }

        if is_down {
            // Ignore OS auto-repeat while key stays held down
            if !self.held.insert(key) {
                return HookOutcome {
                    action: None,
                    suppress_event: self.suppressed_keys.contains(&key),
                };
            }

            if self.escape_enabled && key == PhysicalKey::Escape {
                self.reset_active_state();
                return self.record_down_outcome(key, Some(HookAction::CancelDictation), true);
            }

            // Check Toggle first so Right Ctrl+Right Alt also promotes a just-started Right Alt hold
            if self.matches_toggle() {
                if self.wait_toggle_release {
                    return self.record_down_outcome(key, None, true);
                }
                self.wait_toggle_release = true;

                if self.session_state == HookSessionState::PttHeld {
                    let within_promote = self
                        .ptt_started_at
                        .is_some_and(|t| now.saturating_duration_since(t) <= CHORD_PROMOTE_WINDOW);
                    if within_promote {
                        self.session_state = HookSessionState::HandsFreeActive;
                        self.escape_enabled = true;
                        self.ptt_started_at = None;
                        return self.record_down_outcome(
                            key,
                            Some(HookAction::PromotePttToToggle),
                            true,
                        );
                    }
                }

                if self.session_state == HookSessionState::HandsFreeActive {
                    self.session_state = HookSessionState::Idle;
                    self.escape_enabled = false;
                } else {
                    self.session_state = HookSessionState::HandsFreeActive;
                    self.escape_enabled = true;
                }
                return self.record_down_outcome(key, Some(HookAction::ToggleDictation), true);
            }

            if self.session_state == HookSessionState::Idle && self.matches_translate() {
                self.session_state = HookSessionState::TranslateHeld;
                let suppress = self.should_suppress_single_translate_key(key)
                    || self
                        .translate
                        .as_ref()
                        .is_some_and(|p| p.canonical_contains_non_modifier());
                return self.record_down_outcome(key, Some(HookAction::StartTranslate), suppress);
            }

            if self.session_state == HookSessionState::Idle && self.matches_ptt() {
                self.session_state = HookSessionState::PttHeld;
                self.ptt_started_at = Some(now);
                let suppress = self.should_suppress_single_ptt_key(key)
                    || self
                        .ptt
                        .as_ref()
                        .is_some_and(|p| p.canonical_contains_non_modifier());
                return self.record_down_outcome(key, Some(HookAction::StartPtt), suppress);
            }

            let suppress = (self.should_suppress_single_ptt_key(key) && self.matches_ptt())
                || (self.should_suppress_single_translate_key(key) && self.matches_translate());
            return self.record_down_outcome(key, None, suppress);
        }

        // KEY UP: Always match down suppression pairs using suppressed_keys
        self.held.remove(&key);
        if self.wait_toggle_release && !self.matches_toggle() {
            self.wait_toggle_release = false;
        }
        let suppress_event = self.suppressed_keys.remove(&key);

        if self.session_state == HookSessionState::TranslateHeld && !self.matches_translate() {
            self.session_state = HookSessionState::Idle;
            return HookOutcome {
                action: Some(HookAction::StopTranslate),
                suppress_event,
            };
        }

        if self.session_state == HookSessionState::PttHeld && !self.matches_ptt() {
            self.session_state = HookSessionState::Idle;
            self.ptt_started_at = None;
            return HookOutcome {
                action: Some(HookAction::StopPtt),
                suppress_event,
            };
        }

        HookOutcome {
            action: None,
            suppress_event,
        }
    }
}

pub struct HotkeyController {
    active_trigger: Mutex<ActiveTrigger>,
    registered_ptt: Mutex<Option<String>>,
    registered_toggle: Mutex<Option<String>>,
    registered_translate: Mutex<Option<String>>,
    hook_state: Arc<Mutex<HookStateMachine>>,
    #[cfg(windows)]
    hook_started: Mutex<bool>,
}

impl Default for HotkeyController {
    fn default() -> Self {
        Self {
            active_trigger: Mutex::new(ActiveTrigger::None),
            registered_ptt: Mutex::new(None),
            registered_toggle: Mutex::new(None),
            registered_translate: Mutex::new(None),
            hook_state: Arc::new(Mutex::new(HookStateMachine::with_translate(None, None, None))),
            #[cfg(windows)]
            hook_started: Mutex::new(false),
        }
    }
}

impl HotkeyController {
    pub fn active_trigger(&self) -> ActiveTrigger {
        *self.active_trigger.lock().unwrap()
    }

    pub fn set_active_trigger(&self, trig: ActiveTrigger) {
        *self.active_trigger.lock().unwrap() = trig;
    }

    pub fn clear_if_matches(&self, expected: ActiveTrigger) {
        let mut guard = self.active_trigger.lock().unwrap();
        if *guard == expected {
            *guard = ActiveTrigger::None;
        }
    }

    pub fn reset(&self) {
        *self.active_trigger.lock().unwrap() = ActiveTrigger::None;
        if let Ok(mut hs) = self.hook_state.lock() {
            hs.reset_active_state();
        }
    }

    pub fn set_suspended(&self, suspended: bool) {
        if let Ok(mut hs) = self.hook_state.lock() {
            hs.set_suspended(suspended);
        }
    }
}

fn has_display_server() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

pub fn register_escape_cancel(app: &AppHandle) {
    let ctrl = app.state::<HotkeyController>();
    if let Ok(mut hs) = ctrl.hook_state.lock() {
        hs.set_escape_enabled(true);
    };

    #[cfg(not(windows))]
    {
        if !has_display_server() {
            return;
        }
        if let Ok(esc) = "Escape".parse::<Shortcut>() {
            if !app.global_shortcut().is_registered(esc) {
                let _ = app.global_shortcut().on_shortcut(esc, |app_handle, _, event| {
                    if event.state == ShortcutState::Pressed {
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            crate::hotkey_cancel_dictation(handle).await;
                        });
                    }
                });
            }
        }
    }
}

pub fn unregister_escape_cancel(app: &AppHandle) {
    let ctrl = app.state::<HotkeyController>();
    if let Ok(mut hs) = ctrl.hook_state.lock() {
        hs.set_escape_enabled(false);
    };

    #[cfg(not(windows))]
    {
        if !has_display_server() {
            return;
        }
        if let Ok(esc) = "Escape".parse::<Shortcut>() {
            if app.global_shortcut().is_registered(esc) {
                let _ = app.global_shortcut().unregister(esc);
            }
        }
    }
}

#[cfg(windows)]
fn dispatch_hook_action(app_handle: &AppHandle, action: HookAction) {
    let ctrl = app_handle.state::<HotkeyController>();
    match action {
        HookAction::StartPtt => {
            if ctrl.active_trigger() == ActiveTrigger::None {
                ctrl.set_active_trigger(ActiveTrigger::PushToTalk);
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    crate::hotkey_start_dictation(handle, ActiveTrigger::PushToTalk).await;
                });
            }
        }
        HookAction::StopPtt => {
            if ctrl.active_trigger() == ActiveTrigger::PushToTalk {
                ctrl.clear_if_matches(ActiveTrigger::PushToTalk);
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    crate::hotkey_stop_dictation(handle).await;
                });
            }
        }
        HookAction::StartTranslate => {
            if ctrl.active_trigger() == ActiveTrigger::None {
                ctrl.set_active_trigger(ActiveTrigger::Translate);
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    crate::hotkey_start_dictation(handle, ActiveTrigger::Translate).await;
                });
            }
        }
        HookAction::StopTranslate => {
            if ctrl.active_trigger() == ActiveTrigger::Translate {
                ctrl.clear_if_matches(ActiveTrigger::Translate);
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    crate::hotkey_stop_dictation(handle).await;
                });
            }
        }
        HookAction::PromotePttToToggle => {
            ctrl.set_active_trigger(ActiveTrigger::Toggle);
        }
        HookAction::ToggleDictation => {
            let handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                crate::hotkey_toggle_dictation(handle).await;
            });
        }
        HookAction::CancelDictation => {
            ctrl.reset();
            let handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                crate::hotkey_cancel_dictation(handle).await;
            });
        }
    }
}

#[cfg(windows)]
mod win_hook {
    use super::*;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    struct HookRuntime {
        app_handle: AppHandle,
        state: Arc<Mutex<HookStateMachine>>,
    }

    static HOOK_RUNTIME: OnceLock<HookRuntime> = OnceLock::new();

    fn map_vk_to_physical_key(vk: u32, flags: u32) -> Option<PhysicalKey> {
        let extended = (flags & LLKHF_EXTENDED) != 0;
        match vk as u16 {
            VK_CONTROL => Some(if extended {
                PhysicalKey::RightCtrl
            } else {
                PhysicalKey::LeftCtrl
            }),
            VK_LCONTROL => Some(if extended {
                PhysicalKey::RightCtrl
            } else {
                PhysicalKey::LeftCtrl
            }),
            VK_RCONTROL => Some(PhysicalKey::RightCtrl),
            VK_MENU => Some(if extended {
                PhysicalKey::RightAlt
            } else {
                PhysicalKey::LeftAlt
            }),
            VK_LMENU => Some(if extended {
                PhysicalKey::RightAlt
            } else {
                PhysicalKey::LeftAlt
            }),
            VK_RMENU => Some(PhysicalKey::RightAlt),
            VK_SHIFT => Some(PhysicalKey::LeftShift),
            VK_LSHIFT => Some(PhysicalKey::LeftShift),
            VK_RSHIFT => Some(PhysicalKey::RightShift),
            VK_LWIN => Some(PhysicalKey::LeftWin),
            VK_RWIN => Some(PhysicalKey::RightWin),
            VK_SPACE => Some(PhysicalKey::Space),
            VK_TAB => Some(PhysicalKey::Tab),
            VK_RETURN => Some(PhysicalKey::Enter),
            VK_ESCAPE => Some(PhysicalKey::Escape),
            VK_BACK => Some(PhysicalKey::Backspace),
            VK_INSERT => Some(PhysicalKey::Insert),
            VK_DELETE => Some(PhysicalKey::Delete),
            VK_HOME => Some(PhysicalKey::Home),
            VK_END => Some(PhysicalKey::End),
            VK_PRIOR => Some(PhysicalKey::PageUp),
            VK_NEXT => Some(PhysicalKey::PageDown),
            VK_UP => Some(PhysicalKey::Up),
            VK_DOWN => Some(PhysicalKey::Down),
            VK_LEFT => Some(PhysicalKey::Left),
            VK_RIGHT => Some(PhysicalKey::Right),
            VK_CAPITAL => Some(PhysicalKey::CapsLock),
            VK_OEM_3 => Some(PhysicalKey::Backquote),
            VK_OEM_MINUS => Some(PhysicalKey::Minus),
            VK_OEM_PLUS => Some(PhysicalKey::Equal),
            VK_OEM_4 => Some(PhysicalKey::BracketLeft),
            VK_OEM_6 => Some(PhysicalKey::BracketRight),
            VK_OEM_5 => Some(PhysicalKey::Backslash),
            VK_OEM_1 => Some(PhysicalKey::Semicolon),
            VK_OEM_7 => Some(PhysicalKey::Quote),
            VK_OEM_COMMA => Some(PhysicalKey::Comma),
            VK_OEM_PERIOD => Some(PhysicalKey::Period),
            VK_OEM_2 => Some(PhysicalKey::Slash),
            code if (b'A' as u16..=b'Z' as u16).contains(&code) => {
                Some(PhysicalKey::Letter(code as u8))
            }
            code if (b'0' as u16..=b'9' as u16).contains(&code) => {
                Some(PhysicalKey::Digit(code as u8))
            }
            code if (VK_F1..=VK_F24).contains(&code) => {
                Some(PhysicalKey::FnKey((code - VK_F1 + 1) as u8))
            }
            _ => None,
        }
    }

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            // Ignore synthetic keystrokes (e.g. our own Ctrl+V) and Windows AltGr synthetic VK_LCONTROL
            let is_altgr_fake_lctrl = kb.vkCode == VK_LCONTROL as u32
                && ((kb.scanCode & 0x200) != 0 || kb.scanCode == 0x21D);
            if (kb.flags & LLKHF_INJECTED) == 0 && !is_altgr_fake_lctrl {
                let is_down = match wparam as u32 {
                    WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                    WM_KEYUP | WM_SYSKEYUP => Some(false),
                    _ => None,
                };
                if let Some(down) = is_down {
                    if let Some(phys_key) = map_vk_to_physical_key(kb.vkCode, kb.flags) {
                        if let Some(rt) = HOOK_RUNTIME.get() {
                            let outcome = {
                                if let Ok(mut guard) = rt.state.lock() {
                                    guard.on_key_event(phys_key, down, Instant::now())
                                } else {
                                    HookOutcome {
                                        action: None,
                                        suppress_event: false,
                                    }
                                }
                            };
                            if let Some(action) = outcome.action {
                                dispatch_hook_action(&rt.app_handle, action);
                            }
                            if outcome.suppress_event {
                                return 1;
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    pub fn ensure_started(app: &AppHandle, hook_state: Arc<Mutex<HookStateMachine>>) {
        let ctrl = app.state::<HotkeyController>();
        let mut started = ctrl.hook_started.lock().unwrap();
        if *started {
            return;
        }
        let _ = HOOK_RUNTIME.set(HookRuntime {
            app_handle: app.clone(),
            state: hook_state,
        });
        std::thread::Builder::new()
            .name("kotha-ll-keyboard-hook".into())
            .spawn(|| unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), std::ptr::null_mut(), 0);
                if hook.is_null() {
                    tracing::error!("Failed to install Windows WH_KEYBOARD_LL hook");
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                UnhookWindowsHookEx(hook);
            })
            .ok();
        *started = true;
    }
}

pub fn sync_shortcuts(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let ptt_parsed = parse_shortcut(&config.push_to_talk_shortcut)?;
    let toggle_parsed = parse_shortcut(&config.toggle_shortcut)?;
    let translate_parsed = parse_shortcut(&config.translate_shortcut)?;

    if ptt_parsed.canonical.eq_ignore_ascii_case(&toggle_parsed.canonical)
        || ptt_parsed.canonical.eq_ignore_ascii_case(&translate_parsed.canonical)
        || toggle_parsed.canonical.eq_ignore_ascii_case(&translate_parsed.canonical)
    {
        return Err("Push-to-Talk, Hands-Free, and Translate hotkeys must be different".into());
    }

    let ctrl = app.state::<HotkeyController>();
    {
        let mut hs = ctrl.hook_state.lock().unwrap();
        hs.update_all_shortcuts(
            Some(ptt_parsed.clone()),
            Some(toggle_parsed.clone()),
            Some(translate_parsed.clone()),
        );
    }
    *ctrl.registered_ptt.lock().unwrap() = Some(ptt_parsed.canonical.clone());
    *ctrl.registered_toggle.lock().unwrap() = Some(toggle_parsed.canonical.clone());
    *ctrl.registered_translate.lock().unwrap() = Some(translate_parsed.canonical.clone());

    #[cfg(windows)]
    {
        win_hook::ensure_started(app, Arc::clone(&ctrl.hook_state));
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        if !has_display_server() {
            return Ok(());
        }

        let manager = app.global_shortcut();
        let _ = manager.unregister_all();

        // Non-Windows X11/macOS builds only register standard key+modifier shortcuts via global_shortcut;
        // modifier-only / sided keys like Right Alt use Windows' WH_KEYBOARD_LL hook.
        if !ptt_parsed.requires_native_hook() {
            let ptt_sc: Shortcut = ptt_parsed
                .canonical
                .parse()
                .map_err(|e| format!("Invalid shortcut '{}': {e}", ptt_parsed.canonical))?;
            manager
                .on_shortcut(ptt_sc, |app_handle, _, event| {
                    let ctrl = app_handle.state::<HotkeyController>();
                    let handle = app_handle.clone();
                    match event.state {
                        ShortcutState::Pressed => {
                            if ctrl.active_trigger() == ActiveTrigger::None {
                                ctrl.set_active_trigger(ActiveTrigger::PushToTalk);
                                tauri::async_runtime::spawn(async move {
                                    crate::hotkey_start_dictation(handle, ActiveTrigger::PushToTalk)
                                        .await;
                                });
                            }
                        }
                        ShortcutState::Released => {
                            if ctrl.active_trigger() == ActiveTrigger::PushToTalk {
                                ctrl.clear_if_matches(ActiveTrigger::PushToTalk);
                                tauri::async_runtime::spawn(async move {
                                    crate::hotkey_stop_dictation(handle).await;
                                });
                            }
                        }
                    }
                })
                .map_err(|e| format!("Could not register '{}': {e}", ptt_parsed.canonical))?;
        } else {
            tracing::info!(
                "Push-to-Talk '{}' uses native keyboard hook (active on Windows)",
                ptt_parsed.canonical
            );
        }

        if !toggle_parsed.requires_native_hook() {
            let toggle_sc: Shortcut = toggle_parsed
                .canonical
                .parse()
                .map_err(|e| format!("Invalid shortcut '{}': {e}", toggle_parsed.canonical))?;
            manager
                .on_shortcut(toggle_sc, |app_handle, _, event| {
                    if event.state == ShortcutState::Pressed {
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            crate::hotkey_toggle_dictation(handle).await;
                        });
                    }
                })
                .map_err(|e| format!("Could not register '{}': {e}", toggle_parsed.canonical))?;
        } else {
            tracing::info!(
                "Hands-Free '{}' uses native keyboard hook (active on Windows)",
                toggle_parsed.canonical
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_right_alt_and_right_ctrl_right_alt() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        assert_eq!(ptt.canonical, "Right Alt");
        assert!(ptt.requires_native_hook());

        let toggle = parse_shortcut("AltRight+ControlRight").unwrap();
        assert_eq!(toggle.canonical, "Right Ctrl+Right Alt");
        assert!(toggle.requires_native_hook());

        let standard = parse_shortcut("alt+ctrl+space").unwrap();
        assert_eq!(standard.canonical, "Ctrl+Alt+Space");
        assert!(!standard.requires_native_hook());
    }

    #[test]
    fn ptt_hold_and_release_debounces_repeats_and_suppresses_right_alt() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        let toggle = parse_shortcut("Right Ctrl+Right Alt").unwrap();
        let mut sm = HookStateMachine::new(Some(ptt), Some(toggle));
        let t0 = Instant::now();

        let o1 = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(o1.action, Some(HookAction::StartPtt));
        assert!(o1.suppress_event);

        // Key repeat while held must not re-trigger StartPtt
        let o_rep = sm.on_key_event(PhysicalKey::RightAlt, true, t0 + Duration::from_millis(50));
        assert_eq!(o_rep.action, None);
        assert!(o_rep.suppress_event);

        // Release stops PTT cleanly (and suppresses keyup so Windows menu bar does not steal focus)
        let o2 = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_millis(900));
        assert_eq!(o2.action, Some(HookAction::StopPtt));
        assert!(o2.suppress_event);
        assert_eq!(sm.session_state, HookSessionState::Idle);
    }

    #[test]
    fn staggered_right_alt_then_right_ctrl_promotes_to_hands_free() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        let toggle = parse_shortcut("Right Ctrl+Right Alt").unwrap();
        let mut sm = HookStateMachine::new(Some(ptt), Some(toggle));
        let t0 = Instant::now();

        let o1 = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(o1.action, Some(HookAction::StartPtt));

        // 80ms later, Right Ctrl lands -> promotes PTT into Hands-Free without dropping session
        let o2 = sm.on_key_event(PhysicalKey::RightCtrl, true, t0 + Duration::from_millis(80));
        assert_eq!(o2.action, Some(HookAction::PromotePttToToggle));
        assert_eq!(sm.session_state, HookSessionState::HandsFreeActive);

        // Lifting both hands keeps Hands-Free active
        let u1 = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_millis(140));
        let u2 = sm.on_key_event(PhysicalKey::RightCtrl, false, t0 + Duration::from_millis(160));
        assert_eq!(u1.action, None);
        assert_eq!(u2.action, None);
        assert_eq!(sm.session_state, HookSessionState::HandsFreeActive);

        // Pressing Right Ctrl + Right Alt again toggles stop
        let t_stop = t0 + Duration::from_secs(5);
        assert_eq!(
            sm.on_key_event(PhysicalKey::RightCtrl, true, t_stop).action,
            None
        );
        let stop = sm.on_key_event(PhysicalKey::RightAlt, true, t_stop + Duration::from_millis(20));
        assert_eq!(stop.action, Some(HookAction::ToggleDictation));
        assert_eq!(sm.session_state, HookSessionState::Idle);
    }

    #[test]
    fn unrelated_right_ctrl_combo_passes_through_and_escape_cancels_when_active() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        let toggle = parse_shortcut("Right Ctrl+Right Alt").unwrap();
        let mut sm = HookStateMachine::new(Some(ptt), Some(toggle));
        let t0 = Instant::now();

        // Normal Right Ctrl + C passes through completely
        let c1 = sm.on_key_event(PhysicalKey::RightCtrl, true, t0);
        assert_eq!(c1.action, None);
        assert!(!c1.suppress_event);
        let c2 = sm.on_key_event(PhysicalKey::Letter(b'C'), true, t0 + Duration::from_millis(10));
        assert_eq!(c2.action, None);
        assert!(!c2.suppress_event);
        sm.on_key_event(PhysicalKey::Letter(b'C'), false, t0 + Duration::from_millis(30));
        sm.on_key_event(PhysicalKey::RightCtrl, false, t0 + Duration::from_millis(40));

        // Escape cancels ONLY when escape_enabled is true (i.e. while dictating)
        let esc_idle = sm.on_key_event(PhysicalKey::Escape, true, t0 + Duration::from_millis(100));
        assert_eq!(esc_idle.action, None);
        assert!(!esc_idle.suppress_event);
        sm.on_key_event(PhysicalKey::Escape, false, t0 + Duration::from_millis(120));

        sm.set_escape_enabled(true);
        let esc_active = sm.on_key_event(PhysicalKey::Escape, true, t0 + Duration::from_millis(200));
        assert_eq!(esc_active.action, Some(HookAction::CancelDictation));
        assert!(esc_active.suppress_event);
        // Balanced Escape keyup after reset_active_state still stays suppressed cleanly
        let esc_up = sm.on_key_event(PhysicalKey::Escape, false, t0 + Duration::from_millis(240));
        assert_eq!(esc_up.action, None);
        assert!(esc_up.suppress_event);
    }

    #[test]
    fn suppressed_keys_stay_balanced_and_suspended_passes_through() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        let toggle = parse_shortcut("Right Ctrl+Right Alt").unwrap();
        let mut sm = HookStateMachine::new(Some(ptt), Some(toggle));
        let t0 = Instant::now();

        // While suspended (recording a new hotkey in Settings), no hotkey actions fire & nothing is suppressed
        sm.set_suspended(true);
        let susp_down = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(susp_down.action, None);
        assert!(!susp_down.suppress_event);
        let susp_up = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_millis(50));
        assert_eq!(susp_up.action, None);
        assert!(!susp_up.suppress_event);

        // Resume hooks: suppressing Right Alt down guarantees balanced suppression on Right Alt up even if shortcuts change mid-hold
        sm.set_suspended(false);
        let d = sm.on_key_event(PhysicalKey::RightAlt, true, t0 + Duration::from_millis(100));
        assert_eq!(d.action, Some(HookAction::StartPtt));
        assert!(d.suppress_event);

        sm.update_shortcuts(Some(parse_shortcut("F9").unwrap()), None);
        let u = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_millis(250));
        assert_eq!(u.action, Some(HookAction::StopPtt));
        assert!(u.suppress_event);

        // Subsequent non-suppressed keyup passes through normally
        let rctrl_up = sm.on_key_event(PhysicalKey::RightCtrl, false, t0 + Duration::from_millis(300));
        assert!(!rctrl_up.suppress_event);
    }

    #[test]
    fn left_alt_translate_hold_and_release_coexists_with_ptt() {
        let ptt = parse_shortcut("Right Alt").unwrap();
        let toggle = parse_shortcut("Right Ctrl+Right Alt").unwrap();
        let translate = parse_shortcut("Left Alt").unwrap();
        let mut sm = HookStateMachine::with_translate(Some(ptt), Some(toggle), Some(translate));
        let t0 = Instant::now();

        // Hold Left Alt -> StartTranslate & suppressed so Windows menu bar does not grab focus
        let down = sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        assert_eq!(down.action, Some(HookAction::StartTranslate));
        assert!(down.suppress_event);

        // OS key-repeat while held -> ignored, still suppressed
        let rep = sm.on_key_event(PhysicalKey::LeftAlt, true, t0 + Duration::from_millis(80));
        assert_eq!(rep.action, None);
        assert!(rep.suppress_event);

        // Release Left Alt -> StopTranslate & suppressed
        let up = sm.on_key_event(PhysicalKey::LeftAlt, false, t0 + Duration::from_millis(900));
        assert_eq!(up.action, Some(HookAction::StopTranslate));
        assert!(up.suppress_event);

        // Right Alt PTT still works independently right after
        let ptt_down = sm.on_key_event(PhysicalKey::RightAlt, true, t0 + Duration::from_secs(2));
        assert_eq!(ptt_down.action, Some(HookAction::StartPtt));
        assert!(ptt_down.suppress_event);
        let ptt_up = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_secs(3));
        assert_eq!(ptt_up.action, Some(HookAction::StopPtt));
        assert!(ptt_up.suppress_event);
    }
}
