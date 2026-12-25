use kotha_core::AppConfig;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

#[cfg(not(windows))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Wait window during which pressing Right Ctrl after Right Alt promotes a PTT hold
/// into a Hands-Free toggle session cleanly (for staggered two-key chord presses).
const CHORD_PROMOTE_WINDOW: Duration = Duration::from_millis(280);

/// Another key this soon after Left Alt or a Windows key means an ordinary shortcut such as
/// Alt+Tab, not the start of a dictation.
const SYSTEM_CHORD_WINDOW: Duration = Duration::from_millis(1000);

/// What started the current dictation, and therefore what may stop it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTrigger {
    PushToTalk,
    Toggle,
    Translate,
    Command,
}

/// Hotkey requests, handled strictly in the order the keys were pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyCommand {
    /// A hold-to-talk key went down.
    Start(ActiveTrigger),
    /// That key was released. Ignored unless it is what started the current dictation.
    Stop(ActiveTrigger),
    /// A push-to-talk hold became hands-free.
    Promote,
    Toggle,
    Cancel,
    /// The microphone of the dictation with this generation disappeared.
    MicrophoneLost(u64),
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
    /// The hold key turned out to be part of a system shortcut (Alt+Tab): drop the dictation
    /// and hand both keys back to Windows.
    CancelAndReplay {
        modifier: PhysicalKey,
        key: PhysicalKey,
    },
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
    translate_started_at: Option<Instant>,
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
            translate_started_at: None,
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

    /// Pauses all hotkeys, for example while a new one is being recorded in Settings.
    /// Returns the stop action for a key that was being held.
    pub fn set_suspended(&mut self, suspended: bool) -> Option<HookAction> {
        if self.suspended == suspended {
            return None;
        }
        self.suspended = suspended;
        self.release_all()
    }

    /// Forgets every held key. Windows sends no key-up events to the app while the lock screen or
    /// an administrator prompt is showing, so a held key would otherwise look pressed forever.
    pub fn release_all(&mut self) -> Option<HookAction> {
        self.held.clear();
        self.suppressed_keys.clear();
        self.wait_toggle_release = false;
        self.ptt_started_at = None;
        self.translate_started_at = None;
        let action = match self.session_state {
            HookSessionState::PttHeld => Some(HookAction::StopPtt),
            HookSessionState::TranslateHeld => Some(HookAction::StopTranslate),
            HookSessionState::Idle | HookSessionState::HandsFreeActive => None,
        };
        if action.is_some() {
            self.session_state = HookSessionState::Idle;
        }
        action
    }

    /// Drops held keys that `is_down` reports as released. Keys hidden from Windows by this hook
    /// are skipped, because Windows does not know their real state.
    pub fn forget_released_keys(&mut self, is_down: impl Fn(PhysicalKey) -> bool) {
        let suppressed = &self.suppressed_keys;
        self.held.retain(|&k| suppressed.contains(&k) || is_down(k));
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
        self.translate_started_at = None;
        self.escape_enabled = false;
        // While the chord is still down, the next key press must not count as a new toggle.
        self.wait_toggle_release = self.wait_toggle_release && self.matches_toggle();
    }

    /// The Alt or Windows key that is held on its own as the hold-to-talk key and was pressed only
    /// a moment ago. Right Alt is left out: it types characters on many layouts, not shortcuts.
    fn recent_system_modifier(&self, now: Instant) -> Option<PhysicalKey> {
        let (shortcut, started) = match self.session_state {
            HookSessionState::PttHeld => (&self.ptt, self.ptt_started_at),
            HookSessionState::TranslateHeld => (&self.translate, self.translate_started_at),
            _ => return None,
        };
        if now.saturating_duration_since(started?) > SYSTEM_CHORD_WINDOW
            || !shortcut.as_ref()?.is_single_standalone_key()
        {
            return None;
        }
        [PhysicalKey::LeftAlt, PhysicalKey::LeftWin, PhysicalKey::RightWin]
            .into_iter()
            .find(|k| self.held.contains(k) && self.suppressed_keys.contains(k))
    }

    /// Whether every held key belongs to one shortcut of several keys that is still incomplete.
    fn may_become_shortcut(&self) -> bool {
        [&self.ptt, &self.toggle, &self.translate]
            .into_iter()
            .flatten()
            .any(|s| {
                s.matchers.len() > 1
                    && self.held.iter().all(|&k| s.matchers.iter().any(|m| m.matches_key(k)))
            })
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

            // Includes Alt+Shift, which switches the keyboard language.
            if !self.matches_toggle() && !self.may_become_shortcut() {
                if let Some(modifier) = self.recent_system_modifier(now) {
                    self.reset_active_state();
                    // Windows sees the replayed key-down, so it must also see the real key-up.
                    self.suppressed_keys.remove(&modifier);
                    return HookOutcome {
                        action: Some(HookAction::CancelAndReplay { modifier, key }),
                        suppress_event: true,
                    };
                }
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

            // Only a key of the shortcut itself may start it, not any key typed while it is held.
            let part_of = |shortcut: &Option<ParsedShortcut>| {
                shortcut
                    .as_ref()
                    .is_some_and(|s| s.matchers.iter().any(|m| m.matches_key(key)))
            };
            let idle = self.session_state == HookSessionState::Idle;
            if idle && part_of(&self.translate) && self.matches_translate() {
                self.session_state = HookSessionState::TranslateHeld;
                self.translate_started_at = Some(now);
                let suppress = self.should_suppress_single_translate_key(key)
                    || self
                        .translate
                        .as_ref()
                        .is_some_and(|p| p.canonical_contains_non_modifier());
                return self.record_down_outcome(key, Some(HookAction::StartTranslate), suppress);
            }

            if idle && part_of(&self.ptt) && self.matches_ptt() {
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
            self.translate_started_at = None;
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
    hook_state: Arc<Mutex<HookStateMachine>>,
    commands: mpsc::UnboundedSender<HotkeyCommand>,
    #[cfg(windows)]
    hook_started: Mutex<bool>,
}

impl HotkeyController {
    /// The receiver must be drained by one task, which keeps start and stop in order.
    pub fn new() -> (Self, mpsc::UnboundedReceiver<HotkeyCommand>) {
        let (commands, receiver) = mpsc::unbounded_channel();
        let controller = Self {
            hook_state: Arc::new(Mutex::new(HookStateMachine::with_translate(None, None, None))),
            commands,
            #[cfg(windows)]
            hook_started: Mutex::new(false),
        };
        (controller, receiver)
    }

    pub fn send(&self, command: HotkeyCommand) {
        let _ = self.commands.send(command);
    }

    /// Back to idle, for example when a dictation could not start.
    pub fn reset(&self) {
        if let Ok(mut hs) = self.hook_state.lock() {
            hs.reset_active_state();
        }
    }

    pub fn set_suspended(&self, suspended: bool) {
        let action = self
            .hook_state
            .lock()
            .ok()
            .and_then(|mut hs| hs.set_suspended(suspended));
        self.send_action(action);
    }

    /// Ends a held dictation whose key-up event can no longer arrive.
    pub fn release_all(&self) {
        let action = self
            .hook_state
            .lock()
            .ok()
            .and_then(|mut hs| hs.release_all());
        self.send_action(action);
    }

    fn send_action(&self, action: Option<HookAction>) {
        if let Some(action) = action {
            self.send(command_for(action));
        }
    }
}

fn command_for(action: HookAction) -> HotkeyCommand {
    match action {
        HookAction::StartPtt => HotkeyCommand::Start(ActiveTrigger::PushToTalk),
        HookAction::StopPtt => HotkeyCommand::Stop(ActiveTrigger::PushToTalk),
        HookAction::StartTranslate => HotkeyCommand::Start(ActiveTrigger::Translate),
        HookAction::StopTranslate => HotkeyCommand::Stop(ActiveTrigger::Translate),
        HookAction::PromotePttToToggle => HotkeyCommand::Promote,
        HookAction::ToggleDictation => HotkeyCommand::Toggle,
        HookAction::CancelDictation | HookAction::CancelAndReplay { .. } => HotkeyCommand::Cancel,
    }
}

/// False while Windows shows the lock screen or an administrator prompt, when this app receives
/// no keyboard events.
pub fn input_desktop_available() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::StationsAndDesktops::{
            CloseDesktop, OpenInputDesktop, DESKTOP_READOBJECTS,
        };
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return false;
        }
        CloseDesktop(desktop);
    }
    true
}

#[cfg(not(windows))]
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
                        app_handle
                            .state::<HotkeyController>()
                            .send(HotkeyCommand::Cancel);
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

    fn modifier_vk(key: PhysicalKey) -> Option<VIRTUAL_KEY> {
        Some(match key {
            PhysicalKey::LeftCtrl => VK_LCONTROL,
            PhysicalKey::RightCtrl => VK_RCONTROL,
            PhysicalKey::LeftAlt => VK_LMENU,
            PhysicalKey::RightAlt => VK_RMENU,
            PhysicalKey::LeftShift => VK_LSHIFT,
            PhysicalKey::RightShift => VK_RSHIFT,
            PhysicalKey::LeftWin => VK_LWIN,
            PhysicalKey::RightWin => VK_RWIN,
            _ => return None,
        })
    }

    /// Windows takes a simulated right-hand Ctrl or Alt without the extended flag for the left-hand
    /// one, which the real key-up would then never release.
    pub(super) fn is_extended_modifier(key: PhysicalKey) -> bool {
        matches!(
            key,
            PhysicalKey::RightCtrl
                | PhysicalKey::RightAlt
                | PhysicalKey::LeftWin
                | PhysicalKey::RightWin
        )
    }

    /// Presses `modifier` and then the key of `event` for Windows. The physical key-up events
    /// follow later and pass through the hook normally.
    unsafe fn replay_chord(modifier: PhysicalKey, event: &KBDLLHOOKSTRUCT) {
        let Some(modifier_vk) = modifier_vk(modifier) else {
            return;
        };
        let key_down = |vk: VIRTUAL_KEY, scan: u16, extended: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: if extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let modifier_scan = MapVirtualKeyW(modifier_vk as u32, MAPVK_VK_TO_VSC) as u16;
        let inputs = [
            key_down(modifier_vk, modifier_scan, is_extended_modifier(modifier)),
            key_down(
                event.vkCode as VIRTUAL_KEY,
                event.scanCode as u16,
                (event.flags & LLKHF_EXTENDED) != 0,
            ),
        ];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }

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
                                    if down {
                                        // Win+L, Ctrl+Alt+Del and admin prompts swallow key-ups.
                                        // Without this the hotkeys stay dead afterwards.
                                        guard.forget_released_keys(|k| {
                                            modifier_vk(k).is_none_or(|vk| {
                                                (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0
                                            })
                                        });
                                    }
                                    guard.on_key_event(phys_key, down, Instant::now())
                                } else {
                                    HookOutcome {
                                        action: None,
                                        suppress_event: false,
                                    }
                                }
                            };
                            if let Some(action) = outcome.action {
                                rt.app_handle
                                    .state::<HotkeyController>()
                                    .send(command_for(action));
                                if let HookAction::CancelAndReplay { modifier, .. } = action {
                                    replay_chord(modifier, kb);
                                }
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
                // Windows drops a hook that answers too slowly. During a video render every core
                // is busy, and a normal thread may have to wait too long for its turn.
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
                };
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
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

/// Push-to-talk, hands-free and, unless it is turned off, translate.
pub type Shortcuts = (ParsedShortcut, ParsedShortcut, Option<ParsedShortcut>);

/// Checks all shortcuts together, so that settings are only saved when they can be used.
/// An empty translate shortcut means the feature is off.
pub fn validate_shortcuts(config: &AppConfig) -> Result<Shortcuts, String> {
    let ptt = parse_shortcut(&config.push_to_talk_shortcut)?;
    let toggle = parse_shortcut(&config.toggle_shortcut)?;
    let translate = match config.translate_shortcut.trim() {
        "" => None,
        keys => Some(parse_shortcut(keys)?),
    };
    let same = |a: &ParsedShortcut, b: &ParsedShortcut| a.canonical.eq_ignore_ascii_case(&b.canonical);
    let clashes = |t: &ParsedShortcut| same(&ptt, t) || same(&toggle, t);
    if same(&ptt, &toggle) || translate.as_ref().is_some_and(clashes) {
        return Err("Push-to-Talk, Hands-Free, and Translate hotkeys must be different".into());
    }
    Ok((ptt, toggle, translate))
}

pub fn sync_shortcuts(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let (ptt, toggle, translate) = validate_shortcuts(config)?;
    let ctrl = app.state::<HotkeyController>();
    ctrl.hook_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update_all_shortcuts(Some(ptt.clone()), Some(toggle.clone()), translate.clone());

    #[cfg(windows)]
    {
        win_hook::ensure_started(app, Arc::clone(&ctrl.hook_state));
        Ok(())
    }

    #[cfg(not(windows))]
    {
        if !has_display_server() {
            return Ok(());
        }
        let _ = app.global_shortcut().unregister_all();
        register_global(
            app,
            &ptt,
            HotkeyCommand::Start(ActiveTrigger::PushToTalk),
            Some(HotkeyCommand::Stop(ActiveTrigger::PushToTalk)),
        )?;
        register_global(app, &toggle, HotkeyCommand::Toggle, None)?;
        let Some(translate) = translate else {
            return Ok(());
        };
        register_global(
            app,
            &translate,
            HotkeyCommand::Start(ActiveTrigger::Translate),
            Some(HotkeyCommand::Stop(ActiveTrigger::Translate)),
        )
    }
}

/// macOS and Linux can only register ordinary key combinations. Modifier-only and left/right
/// specific shortcuts need the Windows keyboard hook and are skipped here.
#[cfg(not(windows))]
fn register_global(
    app: &AppHandle,
    parsed: &ParsedShortcut,
    pressed: HotkeyCommand,
    released: Option<HotkeyCommand>,
) -> Result<(), String> {
    let name = &parsed.canonical;
    if parsed.requires_native_hook() {
        tracing::info!("Shortcut '{name}' only works on Windows");
        return Ok(());
    }
    let shortcut: Shortcut = name
        .parse()
        .map_err(|e| format!("Invalid shortcut '{name}': {e}"))?;
    app.global_shortcut()
        .on_shortcut(shortcut, move |app_handle, _, event| {
            let command = match event.state {
                ShortcutState::Pressed => Some(pressed),
                ShortcutState::Released => released,
            };
            if let Some(command) = command {
                app_handle.state::<HotkeyController>().send(command);
            }
        })
        .map_err(|e| format!("Could not register '{name}': {e}"))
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

    fn default_machine() -> HookStateMachine {
        HookStateMachine::with_translate(
            Some(parse_shortcut("Right Alt").unwrap()),
            Some(parse_shortcut("Right Ctrl+Right Alt").unwrap()),
            Some(parse_shortcut("Left Alt").unwrap()),
        )
    }

    #[test]
    fn alt_tab_is_handed_back_to_windows() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        let tab = sm.on_key_event(PhysicalKey::Tab, true, t0 + Duration::from_millis(120));
        assert_eq!(
            tab.action,
            Some(HookAction::CancelAndReplay {
                modifier: PhysicalKey::LeftAlt,
                key: PhysicalKey::Tab
            })
        );
        assert!(tab.suppress_event, "the replayed key-down takes its place");

        // Real key-ups and a second Tab while Alt is held reach Windows untouched.
        let later = t0 + Duration::from_millis(300);
        let events = [
            (PhysicalKey::Tab, false),
            (PhysicalKey::Tab, true),
            (PhysicalKey::Tab, false),
            (PhysicalKey::LeftAlt, false),
        ];
        for (key, down) in events {
            let o = sm.on_key_event(key, down, later);
            assert_eq!(o.action, None, "{key:?} {down}");
            assert!(!o.suppress_event, "{key:?} {down}");
        }
        assert_eq!(sm.session_state, HookSessionState::Idle);
    }

    #[cfg(windows)]
    #[test]
    fn a_replayed_right_alt_is_not_turned_into_left_alt() {
        assert!(win_hook::is_extended_modifier(PhysicalKey::RightAlt));
        assert!(win_hook::is_extended_modifier(PhysicalKey::RightCtrl));
        assert!(!win_hook::is_extended_modifier(PhysicalKey::LeftAlt));
        assert!(!win_hook::is_extended_modifier(PhysicalKey::RightShift));
    }

    #[test]
    fn alt_shift_still_switches_the_keyboard_language() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        let shift = sm.on_key_event(PhysicalKey::LeftShift, true, t0 + Duration::from_millis(60));
        assert_eq!(
            shift.action,
            Some(HookAction::CancelAndReplay {
                modifier: PhysicalKey::LeftAlt,
                key: PhysicalKey::LeftShift
            })
        );
        for key in [PhysicalKey::LeftShift, PhysicalKey::LeftAlt] {
            let up = sm.on_key_event(key, false, t0 + Duration::from_millis(120));
            assert!(!up.suppress_event && up.action.is_none(), "{key:?}");
        }
    }

    #[test]
    fn a_longer_shortcut_that_starts_with_the_hold_key_can_still_be_completed() {
        let mut sm = HookStateMachine::with_translate(
            Some(parse_shortcut("Right Alt").unwrap()),
            Some(parse_shortcut("Left Alt+Left Ctrl+Space").unwrap()),
            Some(parse_shortcut("Left Alt").unwrap()),
        );
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        assert_eq!(sm.on_key_event(PhysicalKey::LeftCtrl, true, t0).action, None);
        let space = sm.on_key_event(PhysicalKey::Space, true, t0);
        assert_eq!(space.action, Some(HookAction::ToggleDictation));
    }

    #[test]
    fn a_key_pressed_during_a_long_translate_hold_does_not_cancel_it() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        let o = sm.on_key_event(PhysicalKey::Tab, true, t0 + Duration::from_secs(3));
        assert_eq!(o.action, None);
        assert_eq!(sm.session_state, HookSessionState::TranslateHeld);
    }

    #[test]
    fn hotkeys_work_again_after_the_lock_screen_swallowed_key_ups() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        // Win+L locks the PC; neither release is ever seen.
        sm.on_key_event(PhysicalKey::LeftWin, true, t0);
        sm.on_key_event(PhysicalKey::Letter(b'L'), true, t0);

        sm.forget_released_keys(|k| !KeyMatcher::Exact(k).is_modifier());
        let o = sm.on_key_event(PhysicalKey::RightAlt, true, t0 + Duration::from_secs(60));
        assert_eq!(o.action, Some(HookAction::StartPtt));
    }

    #[test]
    fn a_hidden_hold_key_is_not_mistaken_for_a_released_one() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        // Windows never saw Right Alt go down, so it reports the key as up.
        sm.forget_released_keys(|_| false);
        let o = sm.on_key_event(PhysicalKey::RightAlt, false, t0 + Duration::from_secs(1));
        assert_eq!(o.action, Some(HookAction::StopPtt));
    }

    #[test]
    fn losing_the_keyboard_or_suspending_stops_a_held_dictation() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(sm.release_all(), Some(HookAction::StopPtt));
        assert_eq!(sm.release_all(), None);

        sm.on_key_event(PhysicalKey::LeftAlt, true, t0);
        assert_eq!(sm.set_suspended(true), Some(HookAction::StopTranslate));
        assert_eq!(sm.set_suspended(false), None);
        let o = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(o.action, Some(HookAction::StartPtt));
    }

    #[test]
    fn failed_start_frees_the_keys_without_toggling_again() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        sm.on_key_event(PhysicalKey::RightCtrl, true, t0);
        let o = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(o.action, Some(HookAction::ToggleDictation));

        // No microphone: the app resets while the chord is still down.
        sm.reset_active_state();
        let c = sm.on_key_event(PhysicalKey::Letter(b'C'), true, t0);
        assert_eq!(c.action, None);
        for key in [PhysicalKey::Letter(b'C'), PhysicalKey::RightAlt, PhysicalKey::RightCtrl] {
            sm.on_key_event(key, false, t0);
        }
        let esc = sm.on_key_event(PhysicalKey::Escape, true, t0);
        assert!(!esc.suppress_event, "Esc belongs to the app in front again");
        sm.on_key_event(PhysicalKey::Escape, false, t0);
        let ptt = sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        assert_eq!(ptt.action, Some(HookAction::StartPtt));
    }

    #[test]
    fn clashing_shortcuts_are_rejected_before_saving() {
        let mut cfg = AppConfig::default();
        assert!(validate_shortcuts(&cfg).is_ok());
        cfg.translate_shortcut = "alt right".into();
        assert!(validate_shortcuts(&cfg).is_err());
        cfg.translate_shortcut = " ".into();
        assert!(validate_shortcuts(&cfg).unwrap().2.is_none(), "empty turns Translate off");
    }

    #[test]
    fn typing_while_a_hold_key_is_still_down_does_not_start_a_dictation() {
        let mut sm = default_machine();
        let t0 = Instant::now();
        // Hands-free on, off, and Right Alt is released last.
        sm.on_key_event(PhysicalKey::RightCtrl, true, t0);
        sm.on_key_event(PhysicalKey::RightAlt, true, t0);
        sm.reset_active_state();
        sm.on_key_event(PhysicalKey::RightCtrl, false, t0);
        let o = sm.on_key_event(PhysicalKey::Letter(b'A'), true, t0);
        assert_eq!(o.action, None);
        assert_eq!(sm.session_state, HookSessionState::Idle);
    }
}
