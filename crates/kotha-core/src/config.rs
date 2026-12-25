use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::Result;
use crate::protocol::{TranscriptionMode, VadMode, MAX_CUSTOM_VOCABULARY};
use crate::storage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PasteStrategy {
    #[default]
    AutoDetect,
    ClipboardPaste,
    DirectUnicode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PillPosition {
    BottomCenter,
    #[default]
    TopCenter,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HudStyle {
    #[default]
    #[serde(alias = "wispr_minimal")]
    LiquidMinimal,
    #[serde(alias = "aura_wave")]
    AuraRibbon,
    #[serde(alias = "compact_bar")]
    CompactPulse,
    PrismWave,
    OrbitalDots,
    MercuryDrop,
    AuroraVeil,
    PulseRing,
    ZenLine,
    VelvetBars,
    EmberSpark,
    CrystalEq,
}

/// How the pill moves. `Auto` follows the animation setting of the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PillMotion {
    #[default]
    Auto,
    Always,
    Calm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PillSize {
    Micro,
    #[default]
    Compact,
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LiveTypingMode {
    #[default]
    Off,
    LiveSmart,
    LiveDirect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HydrogenVocabConfig {
    /// Optional background learner: extracts English words written in Bengali script using Gemini 4 Hydrogen
    pub enabled: bool,
    /// Minimum minutes between automatic runs while the app is open
    pub interval_minutes: u32,
    /// Maximum Hydrogen requests per API key per day before rotating to next key
    pub max_requests_per_key_per_day: u32,
    /// Upper bound for learned + manual custom vocabulary (max 1000)
    pub max_vocabulary_size: usize,
}

impl Default for HydrogenVocabConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 12,
            max_requests_per_key_per_day: 20,
            max_vocabulary_size: MAX_CUSTOM_VOCABULARY,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteProfile {
    pub id: String,
    pub app_name: String,
    /// Lowercase substrings matched against process name / window title / bundle ID
    pub match_patterns: Vec<String>,
    pub strategy: PasteStrategy,
    /// Milliseconds to wait after copying text to clipboard before sending paste chord
    pub pre_paste_delay_ms: u64,
    /// Milliseconds to keep transcript on clipboard before restoring user's prior clipboard
    pub restore_delay_ms: u64,
    /// Use Ctrl+Shift+V (Linux/Windows terminals) instead of Ctrl+V
    pub use_shift_paste: bool,
    /// Convert '\n' into Shift+Enter when direct typing in chat inputs
    pub shift_enter_newlines: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextSnippet {
    pub trigger: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub push_to_talk_shortcut: String,
    pub toggle_shortcut: String,
    pub microphone_device: Option<String>,
    pub transcription_mode: TranscriptionMode,
    pub vad_mode: VadMode,
    /// Empty list = auto-detect across all 88 supported languages (including Bangla + English)
    pub language_codes: Vec<String>,
    /// Up to 1,000 domain terms, names, or Banglish words
    pub custom_vocabulary: Vec<String>,
    pub snippets: Vec<TextSnippet>,
    pub paste_profiles: Vec<PasteProfile>,
    pub default_paste_strategy: PasteStrategy,
    pub restore_clipboard: bool,
    /// Default true: Kotha runs automatically at OS login in system tray
    pub launch_at_startup: bool,
    pub show_tray_notifications: bool,
    pub pill_position: PillPosition,
    pub hud_style: HudStyle,
    pub pill_size: PillSize,
    pub show_interim_caption: bool,
    pub keep_idle_pill_docked: bool,
    pub sound_effects_enabled: bool,
    pub live_typing_mode: LiveTypingMode,
    pub audio_vault_retention_days: u32,
    pub theme: AppTheme,
    /// Mobile companion preference parity
    pub bangla_phonetic_enabled: bool,
    /// Optional Gemini 4 Hydrogen automatic English vocabulary learner
    pub hydrogen_vocab: HydrogenVocabConfig,
    /// Optional custom directory where Audio Vault WAV files are stored (None = default app data dir)
    pub vault_dir: Option<String>,
    /// Optional global hotkey that translates spoken speech into `translate_target_language`
    pub translate_shortcut: String,
    /// Target language for Translate hotkey (e.g. "English", "Bangla", "Hindi", "Arabic")
    pub translate_target_language: String,
    /// Model for translations. Empty = the recommended order in `translate::TRANSLATE_MODELS`.
    pub translate_model: String,
    /// Transcribe the complete recording again with the more accurate file model before pasting.
    pub final_pass_enabled: bool,
    /// Bend the desktop behind the pill like real glass. Hides the pill from screen recordings.
    pub live_glass: bool,
    pub pill_motion: PillMotion,
    /// Ask GitHub now and then whether a newer version exists. Never installs anything.
    pub check_for_updates: bool,
    /// Whether the user has dismissed the first-time AI Studio API key guide
    pub has_seen_onboarding: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: 7,
            push_to_talk_shortcut: "Right Alt".to_string(),
            toggle_shortcut: "Right Ctrl+Right Alt".to_string(),
            microphone_device: None,
            transcription_mode: TranscriptionMode::Verbatim,
            vad_mode: VadMode::Auto,
            language_codes: vec![],
            custom_vocabulary: vec![
                "Justsay".to_string(),
                "Gemini".to_string(),
                "WhatsApp".to_string(),
                "Instagram".to_string(),
                "Claude".to_string(),
            ],
            snippets: vec![
                TextSnippet {
                    trigger: "my email".to_string(),
                    replacement: "".to_string(),
                },
            ],
            paste_profiles: default_paste_profiles(),
            default_paste_strategy: PasteStrategy::AutoDetect,
            restore_clipboard: true,
            launch_at_startup: true,
            show_tray_notifications: false,
            pill_position: PillPosition::TopCenter,
            hud_style: HudStyle::LiquidMinimal,
            pill_size: PillSize::Compact,
            show_interim_caption: false,
            keep_idle_pill_docked: true,
            sound_effects_enabled: true,
            live_typing_mode: LiveTypingMode::Off,
            audio_vault_retention_days: 30,
            theme: AppTheme::System,
            bangla_phonetic_enabled: true,
            hydrogen_vocab: HydrogenVocabConfig::default(),
            vault_dir: None,
            translate_shortcut: "Left Alt".to_string(),
            translate_target_language: "English".to_string(),
            translate_model: String::new(),
            final_pass_enabled: true,
            live_glass: true,
            pill_motion: PillMotion::Auto,
            check_for_updates: true,
            has_seen_onboarding: false,
        }
    }
}

pub fn default_paste_profiles() -> Vec<PasteProfile> {
    vec![
        PasteProfile {
            id: "whatsapp".into(),
            app_name: "WhatsApp".into(),
            match_patterns: vec!["whatsapp".into()],
            strategy: PasteStrategy::ClipboardPaste,
            pre_paste_delay_ms: 60,
            restore_delay_ms: 580,
            use_shift_paste: false,
            shift_enter_newlines: true,
        },
        PasteProfile {
            id: "instagram".into(),
            app_name: "Instagram".into(),
            match_patterns: vec!["instagram".into()],
            strategy: PasteStrategy::ClipboardPaste,
            pre_paste_delay_ms: 45,
            restore_delay_ms: 460,
            use_shift_paste: false,
            shift_enter_newlines: true,
        },
        PasteProfile {
            id: "claude".into(),
            app_name: "Claude Desktop / Web".into(),
            match_patterns: vec!["claude".into(), "anthropic".into()],
            strategy: PasteStrategy::ClipboardPaste,
            pre_paste_delay_ms: 40,
            restore_delay_ms: 420,
            use_shift_paste: false,
            shift_enter_newlines: true,
        },
        PasteProfile {
            id: "terminals".into(),
            app_name: "Terminals (Windows Terminal / iTerm / GNOME)".into(),
            match_patterns: vec![
                "windowsterminal".into(),
                "wt.exe".into(),
                "cmd.exe".into(),
                "powershell".into(),
                "pwsh".into(),
                "alacritty".into(),
                "kitty".into(),
                "wezterm".into(),
                "gnome-terminal".into(),
                "konsole".into(),
                "iterm".into(),
                "terminal".into(),
            ],
            strategy: PasteStrategy::ClipboardPaste,
            pre_paste_delay_ms: 40,
            restore_delay_ms: 420,
            use_shift_paste: true,
            shift_enter_newlines: false,
        },
        PasteProfile {
            id: "vscode".into(),
            app_name: "VS Code / Editors".into(),
            match_patterns: vec!["code.exe".into(), "code".into(), "cursor".into(), "zed".into()],
            strategy: PasteStrategy::ClipboardPaste,
            pre_paste_delay_ms: 35,
            restore_delay_ms: 380,
            use_shift_paste: false,
            shift_enter_newlines: false,
        },
    ]
}

impl AppConfig {
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = storage::read_text(path)?;
        let mut cfg: Self = match serde_json::from_str(&raw) {
            Ok(cfg) => cfg,
            Err(e) => match Self::from_readable_fields(&raw) {
                Some(cfg) => {
                    tracing::warn!("Some settings are unreadable ({e}); keeping the others");
                    storage::backup_damaged(path);
                    cfg
                }
                None => {
                    tracing::warn!("Settings file is unreadable ({e}); starting with defaults");
                    storage::set_aside_corrupt(path);
                    return Ok(Self::default());
                }
            },
        };
        if cfg.schema_version < 3 {
            cfg.migrate_v2_to_v3();
        }
        if cfg.schema_version < 4 {
            cfg.migrate_v3_to_v4();
        }
        if cfg.schema_version < 5 {
            cfg.migrate_v4_to_v5();
        }
        if cfg.schema_version < 7 {
            // SMART was the default, although it rewrites grammar and takes sentences like "remove
            // that" as commands. Anyone who prefers it can choose it again in Settings.
            cfg.transcription_mode = TranscriptionMode::Verbatim;
            cfg.schema_version = 7;
        }
        cfg.sanitize();
        Ok(cfg)
    }

    /// One value this version does not know must not reset the hotkeys and vocabulary as well.
    fn from_readable_fields(raw: &str) -> Option<Self> {
        let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(raw).ok()?;
        fields.retain(|name, value| {
            let mut single = serde_json::Map::new();
            single.insert(name.clone(), value.clone());
            serde_json::from_value::<Self>(single.into()).is_ok()
        });
        serde_json::from_value(fields.into()).ok()
    }

    fn migrate_v2_to_v3(&mut self) {
        let ptt = self.push_to_talk_shortcut.trim();
        if ptt.is_empty()
            || ptt.eq_ignore_ascii_case("Ctrl+Shift+Space")
            || ptt.eq_ignore_ascii_case("Ctrl+Alt+Space")
            || ptt.eq_ignore_ascii_case("Alt+Space")
            || ptt.eq_ignore_ascii_case("F8")
        {
            self.push_to_talk_shortcut = "Right Alt".into();
        }

        let toggle = self.toggle_shortcut.trim();
        if toggle.is_empty()
            || toggle.eq_ignore_ascii_case("Ctrl+Shift+Space")
            || toggle.eq_ignore_ascii_case("Ctrl+Alt+Space")
            || toggle.eq_ignore_ascii_case("Alt+Shift+Space")
            || toggle.eq_ignore_ascii_case("F9")
        {
            self.toggle_shortcut = "Right Ctrl+Right Alt".into();
        }

        self.show_tray_notifications = false;
        self.show_interim_caption = false;
        self.hud_style = HudStyle::LiquidMinimal;
        self.schema_version = 3;
    }

    fn migrate_v3_to_v4(&mut self) {
        self.pill_position = PillPosition::TopCenter;
        self.keep_idle_pill_docked = true;
        self.schema_version = 4;
    }

    fn migrate_v4_to_v5(&mut self) {
        self.vad_mode = VadMode::Auto;
        self.sound_effects_enabled = true;
        self.schema_version = 5;
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        let mut clone = self.clone();
        clone.sanitize();
        let data = serde_json::to_string_pretty(&clone)?;
        storage::write_atomic(path, data.as_bytes())
    }

    pub fn sanitize(&mut self) {
        self.hydrogen_vocab.interval_minutes =
            self.hydrogen_vocab.interval_minutes.clamp(1, 1440);
        self.hydrogen_vocab.max_requests_per_key_per_day =
            self.hydrogen_vocab.max_requests_per_key_per_day.clamp(1, 25);
        self.hydrogen_vocab.max_vocabulary_size =
            self.hydrogen_vocab.max_vocabulary_size.clamp(10, 1000);

        let vocab_cap = self.hydrogen_vocab.max_vocabulary_size.min(MAX_CUSTOM_VOCABULARY);
        let mut seen = std::collections::HashSet::new();
        self.custom_vocabulary = self
            .custom_vocabulary
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && seen.insert(s.to_ascii_lowercase()))
            .take(vocab_cap)
            .collect();
        if self.paste_profiles.is_empty() {
            self.paste_profiles = default_paste_profiles();
        }
    }

    pub fn match_paste_profile(&self, process_or_title: &str) -> PasteProfile {
        let lower = process_or_title.to_lowercase();
        for profile in &self.paste_profiles {
            if profile
                .match_patterns
                .iter()
                .any(|pat| !pat.is_empty() && lower.contains(&pat.to_lowercase()))
            {
                return profile.clone();
            }
        }
        PasteProfile {
            id: "default".into(),
            app_name: "Default App".into(),
            match_patterns: vec![],
            strategy: self.default_paste_strategy,
            pre_paste_delay_ms: 40,
            restore_delay_ms: 420,
            use_shift_paste: false,
            shift_enter_newlines: false,
        }
    }

    pub fn apply_snippets(&self, input: &str) -> String {
        let mut out = input.to_string();
        for snip in &self.snippets {
            let trig = &one_form(snip.trigger.trim());
            let repl = snip.replacement.trim();
            if trig.is_empty() || repl.is_empty() {
                continue;
            }
            // Only a text that contains such letters at all is rewritten.
            let same_form = one_form(&out);
            if same_form.eq_ignore_ascii_case(trig) {
                return repl.to_string();
            }
            if contains_split_letter(&out) && replace_phrase(&same_form, trig, repl) != same_form {
                out = same_form;
            }
            out = replace_phrase(&out, trig, repl);
        }
        out
    }
}

/// The Bangla letters ড়, ঢ় and য় can be stored as one character or as two, and look the same on
/// screen. The keyboard and Google do not always choose the same form.
const SPLIT_LETTERS: [(&str, &str); 3] = [
    ("\u{09a1}\u{09bc}", "\u{09dc}"),
    ("\u{09a2}\u{09bc}", "\u{09dd}"),
    ("\u{09af}\u{09bc}", "\u{09df}"),
];

fn contains_split_letter(text: &str) -> bool {
    SPLIT_LETTERS.iter().any(|(two, _)| text.contains(two))
}

fn one_form(text: &str) -> String {
    SPLIT_LETTERS.iter().fold(text.to_string(), |t, (two, one)| t.replace(two, one))
}

/// Whether `c` belongs to a word. Rust does not count the Bangla hasanta and nukta as letters, so
/// "বল" would otherwise be found inside "বল্লাম".
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\u{0980}'..='\u{09ff}' | '\u{200c}' | '\u{200d}')
}

/// Replaces every whole-phrase, case-insensitive occurrence of `phrase` in `text`.
///
/// Compares character by character instead of searching a lowercased copy: lowercasing
/// can change the byte length ("İ" grows), which made the old offsets point at the
/// wrong place or panic in the middle of a character.
fn replace_phrase(text: &str, phrase: &str, replacement: &str) -> String {
    let match_len = |rest: &str| -> Option<usize> {
        let mut rest_chars = rest.char_indices();
        for want in phrase.chars() {
            let (_, got) = rest_chars.next()?;
            if got != want && !got.to_lowercase().eq(want.to_lowercase()) {
                return None;
            }
        }
        Some(rest_chars.next().map_or(rest.len(), |(idx, _)| idx))
    };

    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    let mut pos = 0;
    while let Some(current) = text[pos..].chars().next() {
        let starts_word = !prev.is_some_and(is_word_char);
        if let Some(len) = starts_word.then(|| match_len(&text[pos..])).flatten() {
            let end = pos + len;
            let ends_word = !text[end..].chars().next().is_some_and(is_word_char);
            if ends_word {
                out.push_str(replacement);
                prev = text[pos..end].chars().next_back();
                pos = end;
                continue;
            }
        }
        out.push(current);
        prev = Some(current);
        pos += current.len_utf8();
    }
    out
}

/// Where settings, keys and recordings are kept. `JUSTSAY_DATA_DIR` chooses another folder, for
/// trying a build without touching the real data.
pub fn default_data_dir() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("JUSTSAY_DATA_DIR").filter(|dir| !dir.is_empty()) {
        return dir.into();
    }
    if let Some(dirs) = directories::ProjectDirs::from("com", "kotha", "Kotha") {
        dirs.data_local_dir().to_path_buf()
    } else {
        std::env::temp_dir().join("kotha-data")
    }
}

/// Portable configuration bundle shared between Kotha Desktop & Kotha Android (excludes raw API keys by default).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableConfigBundle {
    pub exported_at: String,
    pub config: AppConfig,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatsapp_profile_matches_and_uses_safe_paste_timing() {
        let cfg = AppConfig::default();
        let prof = cfg.match_paste_profile("WhatsApp.exe");
        assert_eq!(prof.id, "whatsapp");
        assert_eq!(prof.strategy, PasteStrategy::ClipboardPaste);
        assert!(prof.restore_delay_ms >= 550);
    }

    #[test]
    fn snippet_replacement_works() {
        let mut cfg = AppConfig::default();
        cfg.snippets = vec![TextSnippet {
            trigger: "my email".into(),
            replacement: "hello@kotha.app".into(),
        }];
        assert_eq!(cfg.apply_snippets("Send to my email please"), "Send to hello@kotha.app please");
    }

    #[test]
    fn snippets_replace_every_occurrence_and_only_whole_phrases() {
        let mut cfg = AppConfig::default();
        cfg.snippets = vec![TextSnippet {
            trigger: "my email".into(),
            replacement: "a@b.co".into(),
        }];
        assert_eq!(cfg.apply_snippets("my emails, My Email. my email"), "my emails, a@b.co. a@b.co");
        assert_eq!(cfg.apply_snippets("MY EMAIL"), "a@b.co");
    }

    #[test]
    fn bangla_snippets_match_whole_words_in_either_spelling() {
        let mut cfg = AppConfig::default();
        cfg.snippets = vec![
            TextSnippet { trigger: "বল".into(), replacement: "ball".into() },
            TextSnippet { trigger: "আমার বাড়ি".into(), replacement: "House 7".into() },
        ];
        // Hasanta joins two letters of one word.
        assert_eq!(cfg.apply_snippets("আমি বল্লাম"), "আমি বল্লাম");
        assert_eq!(cfg.apply_snippets("একটা বল।"), "একটা ball।");
        let one = "ঠিকানা আমার বা\u{09dc}ি।";
        let two = "ঠিকানা আমার বা\u{09a1}\u{09bc}ি।";
        assert_eq!(cfg.apply_snippets(one), "ঠিকানা House 7।");
        assert_eq!(cfg.apply_snippets(two), "ঠিকানা House 7।");
        let untouched = "হ\u{09af}\u{09bc}তো";
        assert_eq!(cfg.apply_snippets(untouched), untouched);
    }

    #[test]
    fn snippets_survive_characters_whose_lowercase_is_longer() {
        let mut cfg = AppConfig::default();
        cfg.snippets = vec![TextSnippet {
            trigger: "my email".into(),
            replacement: "a@b.co".into(),
        }];
        assert_eq!(cfg.apply_snippets("İİ my email বাংলা"), "İİ a@b.co বাংলা");
        assert_eq!(cfg.apply_snippets("আমার İ my emailক"), "আমার İ my emailক");
    }

    #[test]
    fn corrupt_config_is_set_aside_and_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{ not json").unwrap();
        let cfg = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(cfg.push_to_talk_shortcut, "Right Alt");
        assert!(!path.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn one_unknown_value_does_not_reset_every_setting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            "\u{feff}{\"schemaVersion\":6,\"hudStyle\":\"from_the_future\",\"pushToTalkShortcut\":\"F8\"}",
        )
        .unwrap();
        let cfg = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(cfg.push_to_talk_shortcut, "F8");
        assert_eq!(cfg.hud_style, HudStyle::LiquidMinimal);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "the original is kept");

        std::fs::write(&path, [0xff, 0xfe, 0x00, 0x9f]).unwrap();
        assert!(AppConfig::load_or_default(&path).is_ok(), "bad bytes must not stop the app");
    }

    #[test]
    fn v2_config_migrates_to_v4_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let legacy_json = r#"{
            "schemaVersion": 2,
            "pushToTalkShortcut": "Ctrl+Shift+Space",
            "toggleShortcut": "Ctrl+Alt+Space",
            "showTrayNotifications": true,
            "showInterimCaption": true,
            "hudStyle": "aura_wave",
            "customVocabulary": ["Wispr", "wispr", "  Docker  "]
        }"#;
        std::fs::write(&path, legacy_json).unwrap();

        let cfg = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(cfg.schema_version, 7);
        assert_eq!(cfg.vad_mode, VadMode::Auto);
        assert!(cfg.sound_effects_enabled);
        assert_eq!(cfg.live_typing_mode, LiveTypingMode::Off);
        assert_eq!(cfg.push_to_talk_shortcut, "Right Alt");
        assert_eq!(cfg.toggle_shortcut, "Right Ctrl+Right Alt");
        assert!(!cfg.show_tray_notifications);
        assert!(!cfg.show_interim_caption);
        assert_eq!(cfg.pill_position, PillPosition::TopCenter);
        assert!(cfg.keep_idle_pill_docked);
        assert_eq!(cfg.hud_style, HudStyle::LiquidMinimal);
        assert_eq!(cfg.pill_size, PillSize::Compact);
        assert_eq!(cfg.custom_vocabulary, vec!["Wispr", "Docker"]);
        assert!(!cfg.hydrogen_vocab.enabled);
        assert_eq!(cfg.hydrogen_vocab.interval_minutes, 12);
        assert_eq!(cfg.hydrogen_vocab.max_requests_per_key_per_day, 20);
        assert_eq!(cfg.hydrogen_vocab.max_vocabulary_size, 1000);
    }

    #[test]
    fn legacy_hud_style_aliases_deserialize_cleanly() {
        let cfg: AppConfig = serde_json::from_str(r#"{"hudStyle":"aura_wave","pillSize":"micro"}"#).unwrap();
        assert_eq!(cfg.hud_style, HudStyle::AuraRibbon);
        assert_eq!(cfg.pill_size, PillSize::Micro);

        let cfg2: AppConfig = serde_json::from_str(r#"{"hudStyle":"compact_bar"}"#).unwrap();
        assert_eq!(cfg2.hud_style, HudStyle::CompactPulse);

        let cfg3: AppConfig = serde_json::from_str(r#"{"hudStyle":"prism_wave"}"#).unwrap();
        assert_eq!(cfg3.hud_style, HudStyle::PrismWave);
    }

    #[test]
    fn hydrogen_vocab_sanitize_clamps_bounds() {
        let mut cfg = AppConfig::default();
        cfg.hydrogen_vocab.interval_minutes = 0;
        cfg.hydrogen_vocab.max_requests_per_key_per_day = 99;
        cfg.hydrogen_vocab.max_vocabulary_size = 5000;
        cfg.sanitize();
        assert_eq!(cfg.hydrogen_vocab.interval_minutes, 1);
        assert_eq!(cfg.hydrogen_vocab.max_requests_per_key_per_day, 25);
        assert_eq!(cfg.hydrogen_vocab.max_vocabulary_size, 1000);
    }
}
