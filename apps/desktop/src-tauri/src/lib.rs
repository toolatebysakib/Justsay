pub mod app_icons;
pub mod audio_capture;
pub mod backdrop;
pub mod hotkey;
pub mod injector;
pub mod sound_fx;
pub mod window_ctrl;

use audio_capture::{level_dbfs, AudioCapture, AudioDeviceInfo, AudioLevelsPayload, SilenceWatch, SILENT_MICROPHONE_DBFS};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Local, Utc};
use hotkey::{ActiveTrigger, HotkeyCommand, HotkeyController};
use injector::{ActiveAppInfo, InsertionStatus};
use kotha_core::{
    check_for_update, default_data_dir, limit_resets_in, sync_english_vocab_with_hydrogen, test_api_key, transcribe_saved_wav,
    update_vault_entry_transcript, ApiKeyPool, KothaError, FailureReason, ApiKeyPublicInfo, AppConfig, AudioVault,
    HydrogenState, HydrogenStatusSnapshot, HydrogenSyncOutcome, KeyTestResult, LiveSession,
    LiveSessionEvent, LiveSessionOptions, ReplayResult, LiveTypingMode, PortableConfigBundle, RotationStrategy,
    SessionSetupOptions, TranscriptionMode, VadMode, VaultEntry, UpdateInfo, DOWNLOAD_PAGE, FINAL_MODEL, GEMINI_TRANSCRIBE_LIVE_MODEL_ID,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartExt};
use tokio::sync::mpsc;

pub const EVENT_HUD_STATE: &str = "kotha://hud-state";
pub const EVENT_AUDIO_LEVELS: &str = "kotha://audio-levels";
pub const EVENT_VAULT_UPDATED: &str = "kotha://vault-updated";
pub const EVENT_KEYS_UPDATED: &str = "kotha://keys-updated";
pub const EVENT_CONFIG_UPDATED: &str = "kotha://config-updated";
pub const EVENT_HYDROGEN_UPDATED: &str = "kotha://hydrogen-updated";
pub const EVENT_UPDATE_INFO: &str = "kotha://update-info";
pub const EVENT_MIC_TEST: &str = "kotha://mic-test";

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const TRAY_IDLE_PNG: &[u8] = include_bytes!("../icons/tray-idle.png");
const TRAY_LIVE_PNG: &[u8] = include_bytes!("../icons/tray-live.png");

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HudStatus {
    Idle,
    Connecting,
    Listening,
    Recovering,
    Processing,
    Inserted,
    CopiedFallback,
    Error,
}

impl HudStatus {
    fn from_input(raw: &str) -> Result<Self, String> {
        let key = raw.trim().to_ascii_lowercase().replace('-', "_");
        match key.as_str() {
            "idle" => Ok(Self::Idle),
            "connecting" => Ok(Self::Connecting),
            "listening" => Ok(Self::Listening),
            "recovering" => Ok(Self::Recovering),
            "processing" => Ok(Self::Processing),
            "inserted" => Ok(Self::Inserted),
            "copied_fallback" | "copiedfallback" => Ok(Self::CopiedFallback),
            "error" => Ok(Self::Error),
            _ => Err(format!("Unknown HUD status '{raw}'")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudStatePayload {
    pub status: HudStatus,
    pub mode: TranscriptionMode,
    pub vad_mode: VadMode,
    pub interim_text: String,
    pub final_text: String,
    pub detected_language: Option<String>,
    pub target_app: Option<String>,
    pub api_key_slot: Option<usize>,
    pub active_slot: Option<usize>,
    pub from_slot: Option<usize>,
    pub to_slot: Option<usize>,
    pub message: Option<String>,
    pub started_at_ms: Option<u64>,
    pub elapsed_ms: u64,
    pub is_test_pad: bool,
    pub is_voice_edit: bool,
    pub session_recovered: bool,
    /// The microphone has not delivered any sound since the recording started.
    #[serde(default)]
    pub mic_silent: bool,
}

impl HudStatePayload {
    fn idle(cfg: &AppConfig) -> Self {
        Self {
            status: HudStatus::Idle,
            mode: cfg.transcription_mode,
            vad_mode: cfg.vad_mode,
            interim_text: String::new(),
            final_text: String::new(),
            detected_language: None,
            target_app: None,
            api_key_slot: None,
            active_slot: None,
            from_slot: None,
            to_slot: None,
            message: None,
            started_at_ms: None,
            elapsed_ms: 0,
            is_test_pad: false,
            is_voice_edit: false,
            session_recovered: false,
            mic_silent: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysUpdatedPayload {
    pub strategy: RotationStrategy,
    pub slots: Vec<ApiKeyPublicInfo>,
    pub keys: Vec<ApiKeyPublicInfo>,
    pub configured_count: usize,
    pub healthy_count: usize,
    /// When the careful second pass works again, if every key has used up its limit for it.
    pub final_pass_resets_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationStopResult {
    pub recording_id: String,
    pub transcript: String,
    pub detected_language: Option<String>,
    pub duration_ms: u64,
    pub insertion_status: String,
    pub target_app: Option<String>,
    pub api_key_slot: usize,
    pub session_recovered: bool,
    pub used_replay_fallback: bool,
    /// Some speech could not be transcribed; the recording is in the Audio Vault.
    pub incomplete: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub config: AppConfig,
    pub key_pool: KeysUpdatedPayload,
    pub keys: Vec<ApiKeyPublicInfo>,
    pub rotation_strategy: RotationStrategy,
    pub vault: Vec<VaultEntry>,
    pub microphones: Vec<AudioDeviceInfo>,
    pub hud: HudStatePayload,
    pub hud_state: HudStatePayload,
    pub hydrogen_status: HydrogenStatusSnapshot,
    pub tray_active: bool,
    pub autostart_enabled: bool,
    pub data_dir: String,
    pub model_id: String,
    pub avg_rtt_ms: Option<u64>,
    pub app_version: &'static str,
    pub update: Option<UpdateInfo>,
}

struct ActiveDictation {
    live_session: Arc<Mutex<Option<LiveSession>>>,
    audio_capture: Option<AudioCapture>,
    started_at: Instant,
    target_app: Option<ActiveAppInfo>,
    test_pad_mode: bool,
    mode: TranscriptionMode,
    vad_mode: VadMode,
    live_typing_mode: LiveTypingMode,
    live_typed_text: Arc<Mutex<String>>,
    /// What started this dictation, so that releasing another key cannot stop it.
    trigger: ActiveTrigger,
    generation: u64,
    event_task: tauri::async_runtime::JoinHandle<()>,
}

struct TrayHandles {
    tray: TrayIcon<Wry>,
    dictate_item: MenuItem<Wry>,
    mode_smart_item: CheckMenuItem<Wry>,
    mode_verbatim_item: CheckMenuItem<Wry>,
    autostart_item: CheckMenuItem<Wry>,
    update_item: MenuItem<Wry>,
}

pub struct AppState {
    data_dir: PathBuf,
    last_backdrop: backdrop::LastCopy,
    config_path: PathBuf,
    keys_path: PathBuf,
    hydrogen_path: PathBuf,
    is_first_run: bool,
    config: Mutex<AppConfig>,
    key_pool: Arc<Mutex<ApiKeyPool>>,
    hydrogen_state: Arc<Mutex<HydrogenState>>,
    hydrogen_sync_lock: tokio::sync::Mutex<()>,
    vault: Arc<AudioVault>,
    hud_state: Mutex<HudStatePayload>,
    hud_generation: AtomicU64,
    active_dictation: Mutex<Option<ActiveDictation>>,
    session_op_lock: tokio::sync::Mutex<()>,
    tray_handles: Mutex<Option<TrayHandles>>,
    update: Mutex<Option<UpdateInfo>>,
    /// The microphone check in Settings. Nothing it hears is kept.
    mic_test: Mutex<Option<AudioCapture>>,
    mic_test_id: AtomicU64,
}

impl AppState {
    fn initialize() -> Result<Self, String> {
        let data_dir = default_data_dir();
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| format!("Failed to create data directory {}: {e}", data_dir.display()))?;

        let config_path = data_dir.join("config.json");
        let keys_path = data_dir.join("keys.json");
        let hydrogen_path = data_dir.join("hydrogen_vocab.json");
        let vault_dir = data_dir.join("vault");

        let is_first_run = !config_path.exists();
        let disk_schema = if config_path.exists() {
            std::fs::read_to_string(&config_path)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v.get("schemaVersion").and_then(|n| n.as_u64()))
                .unwrap_or(0)
        } else {
            5
        };
        let was_pre_v3 = config_path.exists() && disk_schema < 3;
        let was_pre_v5 = config_path.exists() && disk_schema < 5;

        let config = AppConfig::load_or_default(&config_path)
            .map_err(|e| format!("Failed to load config: {e}"))?;
        if is_first_run || was_pre_v5 {
            let _ = config.save_to_file(&config_path);
        }

        let mut key_pool = ApiKeyPool::load_or_default(&keys_path)
            .map_err(|e| format!("Failed to load API key pool: {e}"))?;
        if key_pool.needs_sealing() {
            // Version 2.4.0 and earlier stored keys as plain text.
            if let Err(e) = key_pool.save_to_file(&keys_path) {
                tracing::warn!("Could not encrypt the stored API keys: {e}");
            }
        }
        if was_pre_v3 && key_pool.strategy != RotationStrategy::Priority {
            key_pool.strategy = RotationStrategy::Priority;
            let _ = key_pool.save_to_file(&keys_path);
        }

        let hydrogen_state = HydrogenState::load_or_default(&hydrogen_path).unwrap_or_default();
        let vault =
            AudioVault::new(vault_dir).map_err(|e| format!("Failed to initialize Audio Vault: {e}"))?;

        if let Err(e) = vault.set_custom_dir(custom_vault_dir(&config).as_deref()) {
            tracing::warn!("Chosen recordings folder is unavailable, using the default: {e}");
        }

        let initial_hud = HudStatePayload::idle(&config);

        Ok(Self {
            last_backdrop: Default::default(),
            data_dir,
            config_path,
            keys_path,
            hydrogen_path,
            is_first_run,
            config: Mutex::new(config),
            key_pool: Arc::new(Mutex::new(key_pool)),
            hydrogen_state: Arc::new(Mutex::new(hydrogen_state)),
            hydrogen_sync_lock: tokio::sync::Mutex::new(()),
            vault: Arc::new(vault),
            hud_state: Mutex::new(initial_hud),
            hud_generation: AtomicU64::new(0),
            active_dictation: Mutex::new(None),
            session_op_lock: tokio::sync::Mutex::new(()),
            tray_handles: Mutex::new(None),
            update: Mutex::new(None),
            mic_test: Mutex::new(None),
            mic_test_id: AtomicU64::new(0),
        })
    }

    fn current_config(&self) -> AppConfig {
        self.config
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn is_dictating(&self) -> bool {
        self.active_session().is_some()
    }

    /// Trigger and generation of the dictation that is recording right now.
    fn active_session(&self) -> Option<(ActiveTrigger, u64)> {
        self.active_dictation
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|a| (a.trigger, a.generation)))
    }
}

fn custom_vault_dir(cfg: &AppConfig) -> Option<PathBuf> {
    cfg.vault_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

fn build_hydrogen_snapshot(state: &AppState) -> HydrogenStatusSnapshot {
    let cfg = state.current_config();
    let pool = state.key_pool.lock().unwrap().clone();
    let mut h_state = state.hydrogen_state.lock().unwrap();
    h_state.build_snapshot(
        &pool,
        cfg.hydrogen_vocab.enabled,
        cfg.hydrogen_vocab.interval_minutes,
        cfg.hydrogen_vocab.max_requests_per_key_per_day,
        cfg.custom_vocabulary.len(),
        cfg.hydrogen_vocab.max_vocabulary_size,
        Utc::now(),
    )
}

async fn run_hydrogen_sync_cycle(
    app: &AppHandle,
    state: &AppState,
    force: bool,
) -> Result<HydrogenSyncOutcome, String> {
    let _sync_guard = state.hydrogen_sync_lock.lock().await;
    let cfg = state.current_config();
    let now = Utc::now();

    if !force && !cfg.hydrogen_vocab.enabled {
        return Ok(HydrogenSyncOutcome {
            added_terms: Vec::new(),
            used_slot: None,
            skipped_reason: Some("Hydrogen auto-learn is turned off".into()),
            vocab_total: cfg.custom_vocabulary.len(),
        });
    }

    let (last_run_at, last_synced_at) = {
        let hs = state.hydrogen_state.lock().unwrap();
        (hs.last_run_at, hs.last_synced_at)
    };

    let interval_secs = (cfg.hydrogen_vocab.interval_minutes.max(1) as i64) * 60;
    if !force {
        if let Some(prev) = last_run_at {
            if (now - prev).num_seconds() < interval_secs {
                return Ok(HydrogenSyncOutcome {
                    added_terms: Vec::new(),
                    used_slot: None,
                    skipped_reason: Some("Waiting for next 12-minute window".into()),
                    vocab_total: cfg.custom_vocabulary.len(),
                });
            }
        }
    }

    let entries = state
        .vault
        .list_entries()
        .map_err(|e| format!("Failed to read Audio Vault: {e}"))?;

    let window_cutoff = last_synced_at
        .or(last_run_at)
        .unwrap_or_else(|| now - chrono::Duration::minutes(cfg.hydrogen_vocab.interval_minutes as i64));

    let mut fresh_entries: Vec<&VaultEntry> = entries
        .iter()
        .filter(|e| !e.transcript.trim().is_empty() && e.created_at > window_cutoff)
        .collect();

    // If manually triggered ("Sync Now") with nothing newer than window_cutoff, inspect latest entries
    if force && fresh_entries.is_empty() {
        fresh_entries = entries
            .iter()
            .filter(|e| !e.transcript.trim().is_empty())
            .take(25)
            .collect();
    }

    if fresh_entries.is_empty() {
        {
            let mut hs = state.hydrogen_state.lock().unwrap();
            hs.last_run_at = Some(now);
            let _ = hs.save_to_file(&state.hydrogen_path);
        }
        let snap = build_hydrogen_snapshot(state);
        let _ = app.emit(EVENT_HYDROGEN_UPDATED, &snap);
        return Ok(HydrogenSyncOutcome {
            added_terms: Vec::new(),
            used_slot: None,
            skipped_reason: Some("No new speech transcripts to analyze".into()),
            vocab_total: cfg.custom_vocabulary.len(),
        });
    }

    let newest_at = fresh_entries.iter().map(|e| e.created_at).max();
    let transcripts: Vec<String> = fresh_entries
        .iter()
        .map(|e| e.transcript.clone())
        .collect();

    let pool = state.key_pool.lock().unwrap().clone();
    let mut hs_clone = state.hydrogen_state.lock().unwrap().clone();
    let mut vocab_clone = cfg.custom_vocabulary.clone();

    let sync_res = sync_english_vocab_with_hydrogen(
        &pool,
        &mut hs_clone,
        &mut vocab_clone,
        &transcripts,
        cfg.hydrogen_vocab.max_requests_per_key_per_day,
        cfg.hydrogen_vocab.max_vocabulary_size,
        newest_at,
    )
    .await;

    {
        let mut hs = state.hydrogen_state.lock().unwrap();
        *hs = hs_clone;
        let _ = hs.save_to_file(&state.hydrogen_path);
    }

    let outcome = match sync_res {
        Ok(o) => o,
        Err(e) => {
            let snap = build_hydrogen_snapshot(state);
            let _ = app.emit(EVENT_HYDROGEN_UPDATED, &snap);
            return Err(e.to_string());
        }
    };

    if !outcome.added_terms.is_empty() {
        // The request took seconds. Add the words to the settings as they are now, instead of
        // writing back the old copy and undoing whatever the user changed meanwhile.
        let updated = state.config.lock().ok().map(|mut current| {
            current.custom_vocabulary.extend(outcome.added_terms.iter().cloned());
            current.sanitize();
            if let Err(e) = current.save_to_file(&state.config_path) {
                tracing::warn!("Failed saving Hydrogen-learned vocabulary: {e}");
            }
            current.clone()
        });
        if let Some(updated) = updated {
            let _ = app.emit(EVENT_CONFIG_UPDATED, &updated);
        }
    }

    let snap = build_hydrogen_snapshot(state);
    let _ = app.emit(EVENT_HYDROGEN_UPDATED, &snap);
    Ok(outcome)
}

fn emit_hud_state(app: &AppHandle, state: &AppState, payload: HudStatePayload) {
    if let Ok(mut guard) = state.hud_state.lock() {
        *guard = payload.clone();
    }
    let _ = app.emit(EVENT_HUD_STATE, payload);
}

fn build_keys_payload(pool: &mut ApiKeyPool) -> KeysUpdatedPayload {
    let now = Utc::now();
    pool.refresh_cooldowns(now);
    let slots = pool.public_summaries(now);
    let configured_count = slots.iter().filter(|s| s.has_key && s.enabled).count();
    let healthy_count = slots
        .iter()
        .filter(|s| s.has_key && s.enabled && s.health == kotha_core::KeyHealth::Healthy)
        .count();
    KeysUpdatedPayload {
        strategy: pool.strategy,
        keys: slots.clone(),
        slots,
        configured_count,
        healthy_count,
        final_pass_resets_at: final_pass_limit(pool)
            .map(|left| (now + left).timestamp_millis()),
    }
}

/// How long the final model stays out of reach, if every key has used up its limit for it.
fn final_pass_limit(pool: &ApiKeyPool) -> Option<Duration> {
    let keys: Vec<String> = pool
        .slots
        .iter()
        .filter(|s| s.enabled && !s.key.trim().is_empty())
        .map(|s| s.key.clone())
        .collect();
    limit_resets_in(FINAL_MODEL, &keys)
}

fn emit_keys_updated(app: &AppHandle, state: &AppState) -> KeysUpdatedPayload {
    let payload = {
        let mut pool = state.key_pool.lock().unwrap();
        build_keys_payload(&mut pool)
    };
    let _ = app.emit(EVENT_KEYS_UPDATED, &payload);
    payload
}

fn emit_vault_updated(app: &AppHandle, state: &AppState) {
    if let Ok(entries) = state.vault.list_entries() {
        let _ = app.emit(EVENT_VAULT_UPDATED, entries);
    }
}

fn sync_tray_visuals(app: &AppHandle, is_live: bool, config: &AppConfig) {
    let state = app.state::<AppState>();
    let Ok(guard) = state.tray_handles.lock() else {
        return;
    };
    let Some(handles) = guard.as_ref() else {
        return;
    };

    let icon_bytes = if is_live { TRAY_LIVE_PNG } else { TRAY_IDLE_PNG };
    if let Ok(img) = Image::from_bytes(icon_bytes) {
        let _ = handles.tray.set_icon(Some(img));
    }
    let _ = handles.dictate_item.set_text(if is_live {
        "Stop Dictation"
    } else {
        "Start Dictation"
    });
    let _ = handles
        .mode_smart_item
        .set_checked(config.transcription_mode == TranscriptionMode::Smart);
    let _ = handles
        .mode_verbatim_item
        .set_checked(config.transcription_mode == TranscriptionMode::Verbatim);
    let _ = handles
        .autostart_item
        .set_checked(config.launch_at_startup);
}

fn schedule_hud_idle_or_hide(app: &AppHandle, state: &AppState, delay_ms: u64) {
    let gen = state.hud_generation.load(Ordering::SeqCst);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        let st = handle.state::<AppState>();
        if st.hud_generation.load(Ordering::SeqCst) != gen || st.is_dictating() {
            return;
        }
        let cfg = st.current_config();
        emit_hud_state(&handle, &st, HudStatePayload::idle(&cfg));
        if cfg.keep_idle_pill_docked {
            window_ctrl::show_overlay_without_focus(&handle, cfg.pill_position);
        } else {
            window_ctrl::hide_overlay_window_now(&handle);
        }
    });
}

/// Shows why a dictation could not start and frees the hotkeys for the next attempt.
fn show_start_error(app: &AppHandle, state: &AppState, cfg: &AppConfig, hud: HudStatePayload) {
    window_ctrl::show_overlay_without_focus(app, cfg.pill_position);
    emit_hud_state(app, state, hud);
    schedule_hud_idle_or_hide(app, state, 2800);
    app.state::<HotkeyController>().reset();
}

async fn start_dictation_internal(
    app: &AppHandle,
    state: &AppState,
    source_text: Option<String>,
    test_pad_mode: Option<bool>,
    trigger: ActiveTrigger,
) -> Result<(), String> {
    let translate_mode = trigger == ActiveTrigger::Translate;
    let _op_guard = state.session_op_lock.lock().await;

    if state.is_dictating() {
        return Err("A dictation session is already active.".to_string());
    }

    let cfg = state.current_config();
    let is_voice_edit = source_text
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    // Only SMART follows spoken instructions about an existing text.
    let transcription_mode = if is_voice_edit {
        TranscriptionMode::Smart
    } else {
        cfg.transcription_mode
    };
    let generation = state.hud_generation.fetch_add(1, Ordering::SeqCst) + 1;

    // Detect foreground target app BEFORE showing HUD overlay
    let detected_app = if test_pad_mode == Some(true) {
        None
    } else {
        injector::detect_foreground_app()
    };
    let is_studio_foreground = detected_app
        .as_ref()
        .map(|a| {
            a.window_title.eq_ignore_ascii_case("Justsay")
                || a.window_title.eq_ignore_ascii_case("Kotha Studio")
        })
        .unwrap_or(false);
    let is_test_pad = match test_pad_mode {
        Some(explicit) => explicit,
        None => is_voice_edit || is_studio_foreground,
    };
    let target_app = if is_test_pad { None } else { detected_app };
    let target_name = target_app.as_ref().map(|a| a.display_name.clone());
    let target_hwnd = target_app.as_ref().and_then(|a| a.hwnd);
    let target_shift_enter = target_app
        .as_ref()
        .map(|a| {
            injector::select_paste_profile(&cfg, &a.process_name, &a.window_title)
                .shift_enter_newlines
        })
        .unwrap_or(false);

    if let Some(app_clone) = target_app.clone() {
        let data_dir = state.data_dir.clone();
        std::thread::spawn(move || {
            let _ = app_icons::cache_icon_for_app(&data_dir, &app_clone);
        });
    }

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<LiveSessionEvent>();
    let live_opts = LiveSessionOptions {
        setup: SessionSetupOptions {
            mode: transcription_mode,
            vad_mode: cfg.vad_mode,
            custom_vocabulary: cfg.custom_vocabulary.clone(),
            language_codes: cfg.language_codes.clone(),
            source_text,
            resumption_handle: None,
        },
        debug_drop_after_bytes: None,
        // With live typing the words are already in the window: rewriting them would be worse.
        final_pass: cfg.final_pass_enabled
            && (translate_mode || is_test_pad || cfg.live_typing_mode == LiveTypingMode::Off),
    };

    let live_session = match LiveSession::start(
        state.key_pool.clone(),
        Some(state.keys_path.clone()),
        state.vault.clone(),
        live_opts,
        Some(ev_tx),
    ) {
        Ok(s) => s,
        Err(e) => {
            // The pill has room for a few words; the click on it opens the app.
            let msg = match e {
                KothaError::NoApiKeys => "Add an API key".to_string(),
                KothaError::Io(_) => "Cannot save recordings".to_string(),
                e => e.to_string(),
            };
            let mut err_hud = HudStatePayload::idle(&cfg);
            err_hud.status = HudStatus::Error;
            err_hud.target_app = target_name;
            err_hud.is_test_pad = is_test_pad;
            err_hud.is_voice_edit = is_voice_edit;
            err_hud.message = Some(msg.clone());
            show_start_error(app, state, &cfg, err_hud);
            return Err(msg);
        }
    };

    stop_mic_test_now(state).await;

    let live_slot = Arc::new(Mutex::new(Some(live_session)));
    let live_for_mic = live_slot.clone();
    let app_for_levels = app.clone();
    let app_for_mic_loss = app.clone();
    let app_for_silence = app.clone();
    let mut silence = SilenceWatch::default();

    let audio_capture = match AudioCapture::start(
        cfg.microphone_device.clone(),
        move |pcm_bytes| {
            if let Ok(guard) = live_for_mic.lock() {
                if let Some(session) = guard.as_ref() {
                    session.push_pcm16le(pcm_bytes);
                }
            }
            if let Some(silent) = silence.feed(pcm_bytes) {
                show_mic_silence(&app_for_silence, generation, silent);
            }
        },
        move |levels| {
            let _ = app_for_levels.emit(EVENT_AUDIO_LEVELS, levels);
        },
        move || {
            app_for_mic_loss
                .state::<HotkeyController>()
                .send(HotkeyCommand::MicrophoneLost(generation));
        },
    ) {
        Ok(cap) => cap,
        Err(mic_err) => {
            if let Some(session) = live_slot.lock().ok().and_then(|mut g| g.take()) {
                session.cancel().await;
            }
            let mut err_hud = HudStatePayload::idle(&cfg);
            err_hud.status = HudStatus::Error;
            err_hud.target_app = target_name;
            err_hud.is_test_pad = is_test_pad;
            err_hud.is_voice_edit = is_voice_edit;
            err_hud.message = Some(mic_err.clone());
            show_start_error(app, state, &cfg, err_hud);
            return Err(mic_err);
        }
    };

    // Speaking into another microphone than the chosen one should not come as a surprise.
    let mic_notice = audio_capture.used().replaced.then(|| {
        tracing::warn!("Chosen microphone unavailable, using '{}'", audio_capture.used().name);
        MIC_REPLACED.to_string()
    });

    sound_fx::play(sound_fx::SoundCue::Start, cfg.sound_effects_enabled);

    // Typing the original words live, only to delete them again for the translation, is pointless.
    let live_typing_mode = if translate_mode {
        LiveTypingMode::Off
    } else {
        cfg.live_typing_mode
    };
    let live_typed_text = Arc::new(Mutex::new(String::new()));
    let live_typed_for_events = live_typed_text.clone();
    let live_typing_active = !is_test_pad && live_typing_mode != LiveTypingMode::Off;

    let started_at = Instant::now();
    let started_at_ms = Utc::now().timestamp_millis().max(0) as u64;
    let initial_hud = HudStatePayload {
        status: HudStatus::Connecting,
        mode: cfg.transcription_mode,
        vad_mode: cfg.vad_mode,
        interim_text: String::new(),
        final_text: String::new(),
        detected_language: None,
        target_app: target_name.clone(),
        api_key_slot: None,
        active_slot: None,
        from_slot: None,
        to_slot: None,
        message: if translate_mode {
            Some("TRANSLATE".to_string())
        } else {
            mic_notice.clone()
        },
        started_at_ms: Some(started_at_ms),
        elapsed_ms: 0,
        is_test_pad,
        is_voice_edit,
        session_recovered: false,
        mic_silent: false,
    };

    window_ctrl::show_overlay_without_focus(app, cfg.pill_position);
    emit_hud_state(app, state, initial_hud);
    sync_tray_visuals(app, true, &cfg);
    hotkey::register_escape_cancel(app);

    let app_events = app.clone();
    let event_task = tauri::async_runtime::spawn(async move {
        let mut prev_interim = String::new();
        let mut committed_final = String::new();

        while let Some(ev) = ev_rx.recv().await {
            let st = app_events.state::<AppState>();
            if st.hud_generation.load(Ordering::SeqCst) != generation {
                break;
            }
            let mut hud = st
                .hud_state
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| HudStatePayload::idle(&st.current_config()));
            hud.elapsed_ms = started_at.elapsed().as_millis() as u64;

            match ev {
                LiveSessionEvent::Connecting {
                    slot,
                    reconnecting,
                    ..
                } => {
                    hud.api_key_slot = Some(slot);
                    hud.active_slot = Some(slot);
                    if reconnecting {
                        hud.status = HudStatus::Recovering;
                    } else if hud.status == HudStatus::Idle {
                        hud.status = HudStatus::Connecting;
                    }
                }
                LiveSessionEvent::Connected { slot, reconnected } => {
                    hud.status = HudStatus::Listening;
                    hud.api_key_slot = Some(slot);
                    hud.active_slot = Some(slot);
                    if reconnected {
                        hud.session_recovered = true;
                    }
                    // Also replaces an earlier "no connection" warning.
                    hud.message = if translate_mode {
                        Some("TRANSLATE".to_string())
                    } else {
                        reconnected.then(|| "Recovered".to_string()).or_else(|| mic_notice.clone())
                    };
                }
                LiveSessionEvent::InterimTranscript {
                    text,
                    detected_language,
                } => {
                    hud.status = HudStatus::Listening;
                    hud.interim_text = text.clone();
                    hud.mic_silent = false;
                    if detected_language.is_some() {
                        hud.detected_language = detected_language;
                    }
                    if live_typing_active {
                        let stable_word_prefix = {
                            let mut end_byte = 0usize;
                            for (a, (b_idx, b)) in
                                prev_interim.chars().zip(text.char_indices())
                            {
                                if a != b {
                                    break;
                                }
                                end_byte = b_idx + b.len_utf8();
                            }
                            let common = &text[..end_byte];
                            if let Some(ws_idx) = common.rfind(char::is_whitespace) {
                                common[..ws_idx].trim_end().to_string()
                            } else {
                                String::new()
                            }
                        };
                        prev_interim = text;
                        if !stable_word_prefix.is_empty() {
                            let desired = if committed_final.is_empty() {
                                stable_word_prefix
                            } else {
                                format!("{committed_final} {stable_word_prefix}")
                            };
                            let already = live_typed_for_events
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            if desired.len() > already.len() && desired.starts_with(&already) {
                                let already_c = already.clone();
                                let desired_c = desired.clone();
                                let applied = tokio::task::spawn_blocking(move || {
                                    injector::apply_live_text_delta(
                                        &already_c,
                                        &desired_c,
                                        target_hwnd,
                                        target_shift_enter,
                                        0,
                                    )
                                })
                                .await
                                .ok()
                                .and_then(|r| r.ok())
                                .unwrap_or(false);
                                if applied {
                                    if let Ok(mut g) = live_typed_for_events.lock() {
                                        *g = desired;
                                    }
                                }
                            }
                        }
                    }
                }
                LiveSessionEvent::FinalTranscript {
                    text,
                    detected_language,
                } => {
                    hud.final_text = text.clone();
                    hud.interim_text.clear();
                    if detected_language.is_some() {
                        hud.detected_language = detected_language;
                    }
                    if live_typing_active {
                        prev_interim.clear();
                        committed_final = text.trim().to_string();
                        if !committed_final.is_empty() {
                            let already = live_typed_for_events
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            let desired = committed_final.clone();
                            let applied = tokio::task::spawn_blocking(move || {
                                injector::apply_live_text_delta(
                                    &already,
                                    &desired,
                                    target_hwnd,
                                    target_shift_enter,
                                    120,
                                )
                            })
                            .await
                            .ok()
                            .and_then(|r| r.ok())
                            .unwrap_or(false);
                            if applied {
                                if let Ok(mut g) = live_typed_for_events.lock() {
                                    *g = committed_final.clone();
                                }
                            }
                        }
                    }
                }
                LiveSessionEvent::Recovering {
                    reason,
                    from_slot,
                    to_slot,
                } => {
                    hud.status = HudStatus::Recovering;
                    hud.session_recovered = true;
                    hud.api_key_slot = Some(to_slot);
                    hud.active_slot = Some(to_slot);
                    hud.from_slot = Some(from_slot);
                    hud.to_slot = Some(to_slot);
                    hud.message = Some(reason);
                }
                LiveSessionEvent::Warning { message } => {
                    hud.message = Some(message);
                }
            }

            emit_hud_state(&app_events, &st, hud);
        }
    });

    if let Ok(mut guard) = state.active_dictation.lock() {
        *guard = Some(ActiveDictation {
            live_session: live_slot,
            audio_capture: Some(audio_capture),
            started_at,
            target_app,
            test_pad_mode: is_test_pad,
            mode: transcription_mode,
            vad_mode: cfg.vad_mode,
            live_typing_mode,
            live_typed_text,
            trigger,
            generation,
            event_task,
        });
    }
    if matches!(trigger, ActiveTrigger::PushToTalk | ActiveTrigger::Translate) {
        watch_for_lost_key_release(app.clone(), generation);
    }

    Ok(())
}

/// Shown in the pill while the default microphone stands in for the chosen one.
const MIC_REPLACED: &str = "MIC_REPLACED";

fn show_mic_silence(app: &AppHandle, generation: u64, silent: bool) {
    let state = app.state::<AppState>();
    if state.hud_generation.load(Ordering::SeqCst) != generation {
        return;
    }
    let Some(mut hud) = state.hud_state.lock().ok().map(|g| g.clone()) else { return };
    hud.mic_silent = silent;
    emit_hud_state(app, &state, hud);
}

/// The release of a held key never arrives when the lock screen or an administrator prompt opens
/// in between. Without this the microphone would keep recording until the app is restarted.
fn watch_for_lost_key_release(app: AppHandle, generation: u64) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            match app.state::<AppState>().active_session() {
                Some((ActiveTrigger::PushToTalk | ActiveTrigger::Translate, current))
                    if current == generation => {}
                _ => return,
            }
            if !hotkey::input_desktop_available() {
                app.state::<HotkeyController>().release_all();
                return;
            }
        }
    });
}

/// How long to keep recording after the key was released.
const LAST_SYLLABLE: Duration = Duration::from_millis(220);

fn not_transcribed_message(failure: Option<FailureReason>, limit: Option<Duration>) -> String {
    match (failure, limit) {
        (Some(FailureReason::KeyRejected), _) => "API key rejected, audio saved".into(),
        (Some(FailureReason::LimitReached), Some(left)) => {
            format!("Key limit until {}, audio saved", clock_time(left))
        }
        (Some(FailureReason::LimitReached), None) => "Key limit reached, audio saved".into(),
        (Some(FailureReason::NoConnection) | None, _) => "No connection, audio saved".into(),
    }
}

/// The local time `left` from now, rounded up to the next minute.
fn clock_time(left: Duration) -> String {
    (Local::now() + left + Duration::from_secs(59)).format("%H:%M").to_string()
}

/// A dictation whose microphone is off and whose transcript is still on its way.
struct StoppedDictation {
    active: ActiveDictation,
    /// The window in front when the user stopped speaking.
    window_at_stop: Option<isize>,
    cfg: AppConfig,
    generation: u64,
    hud: HudStatePayload,
}

async fn stop_dictation_internal(
    app: &AppHandle,
    state: &AppState,
) -> Result<DictationStopResult, String> {
    let stopped = stop_recording(app, state).await?;
    finish_dictation(app, state, stopped).await
}

/// Ends the recording. Afterwards the next dictation may start, even though the transcript of
/// this one is not ready yet.
async fn stop_recording(app: &AppHandle, state: &AppState) -> Result<StoppedDictation, String> {
    let _op_guard = state.session_op_lock.lock().await;
    hotkey::unregister_escape_cancel(app);
    let mut active = state
        .active_dictation
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .ok_or_else(|| "No active dictation session.".to_string())?;
    let window_at_stop = injector::detect_foreground_app().and_then(|a| a.hwnd);

    let cfg = state.current_config();
    let generation = state.hud_generation.fetch_add(1, Ordering::SeqCst) + 1;

    // Emit minimal Processing state while finalizing audio & transcript
    let mut hud = state
        .hud_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| HudStatePayload::idle(&cfg));
    hud.status = HudStatus::Processing;
    hud.elapsed_ms = active.started_at.elapsed().as_millis() as u64;
    hud.message = (active.trigger == ActiveTrigger::Translate).then(|| "TRANSLATE".to_string());
    emit_hud_state(app, state, hud.clone());
    sync_tray_visuals(app, false, &cfg);

    // Stop mic capture synchronously on blocking pool (flushes trailing partial PCM < 100ms)
    if let Some(mut cap) = active.audio_capture.take() {
        let _ = tokio::task::spawn_blocking(move || {
            cap.stop_after(LAST_SYLLABLE);
        })
        .await;
    }
    // Only now, or the sound would be in the recording.
    sound_fx::play(sound_fx::SoundCue::End, cfg.sound_effects_enabled);

    Ok(StoppedDictation {
        active,
        window_at_stop,
        cfg,
        generation,
        hud,
    })
}

async fn finish_dictation(
    app: &AppHandle,
    state: &AppState,
    stopped: StoppedDictation,
) -> Result<DictationStopResult, String> {
    let StoppedDictation {
        mut active,
        window_at_stop,
        cfg,
        generation: gen,
        hud: previous_hud,
    } = stopped;

    let live_session = active
        .live_session
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .ok_or_else(|| "Live session already consumed.".to_string())?;

    let outcome_res = if active.live_typing_mode == LiveTypingMode::LiveDirect && !active.test_pad_mode {
        live_session.finish_instant().await
    } else {
        live_session.finish().await
    };
    // Live typing may be in the middle of a word. Cutting it off here would leave typed text that
    // nothing knows about, and the same words would then be typed a second time.
    if tokio::time::timeout(Duration::from_secs(3), &mut active.event_task)
        .await
        .is_err()
    {
        active.event_task.abort();
    }

    let outcome = match outcome_res {
        Ok(o) => o,
        Err(e) => {
            let msg = e.to_string();
            let mut err_hud = HudStatePayload::idle(&cfg);
            err_hud.status = HudStatus::Error;
            err_hud.message = Some(msg.clone());
            if state.hud_generation.load(Ordering::SeqCst) == gen {
                emit_hud_state(app, state, err_hud);
                schedule_hud_idle_or_hide(app, state, 2800);
            }
            emit_keys_updated(app, state);
            return Err(msg);
        }
    };

    let raw_transcript = outcome.transcript.trim().to_string();
    let mut translation_failed = false;
    let final_transcript = if active.trigger == ActiveTrigger::Translate && !raw_transcript.is_empty()
    {
        match kotha_core::translate_text(
            &state.key_pool,
            Some(state.keys_path.as_path()),
            &raw_transcript,
            &cfg.translate_target_language,
            &cfg.translate_model,
        )
        .await
        {
            Ok(translated) => translated.text,
            Err(e) => {
                tracing::warn!("Translation failed, using the transcript: {e}");
                translation_failed = true;
                raw_transcript.clone()
            }
        }
    } else {
        raw_transcript.clone()
    };
    let processed_text = if final_transcript.is_empty() {
        String::new()
    } else {
        cfg.apply_snippets(&final_transcript)
    };

    let mut insertion_status = "Empty".to_string();
    let mut final_target_app = active.target_app.as_ref().map(|a| a.display_name.clone());
    let mut hud_status;
    let mut hud_msg: Option<String> = None;
    let mut hide_delay_ms = 650u64;

    if processed_text.trim().is_empty() {
        hud_status = HudStatus::Error;
        if outcome.incomplete {
            insertion_status = "NotTranscribed".to_string();
            let limit = state.key_pool.lock().ok().and_then(|pool| final_pass_limit(&pool));
            hud_msg = Some(not_transcribed_message(outcome.failure, limit));
            hide_delay_ms = 3200;
        } else {
            hud_msg = Some(if outcome.duration_ms < 250 {
                "Too short".to_string()
            } else if outcome.duration_ms >= 1000 && outcome.rms_dbfs < SILENT_MICROPHONE_DBFS {
                "Microphone is silent".to_string()
            } else {
                "No speech".to_string()
            });
            hide_delay_ms = 1600;
        }
    } else if active.test_pad_mode {
        insertion_status = "TestPad".to_string();
        hud_status = HudStatus::Inserted;
        hud_msg = None;
        hide_delay_ms = 650;
    } else {
        let already_typed = active
            .live_typed_text
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        let partly_typed =
            active.live_typing_mode != LiveTypingMode::Off && !already_typed.is_empty();
        let applied_via_delta = if partly_typed {
            let target_hwnd = active.target_app.as_ref().and_then(|a| a.hwnd);
            let shift_enter = active
                .target_app
                .as_ref()
                .map(|a| {
                    injector::select_paste_profile(&cfg, &a.process_name, &a.window_title)
                        .shift_enter_newlines
                })
                .unwrap_or(false);
            let desired_text = processed_text.clone();
            tokio::task::spawn_blocking(move || {
                injector::apply_live_text_delta(
                    &already_typed,
                    &desired_text,
                    target_hwnd,
                    shift_enter,
                    240,
                )
            })
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(false)
        } else {
            false
        };

        if applied_via_delta {
            insertion_status = InsertionStatus::Inserted.as_str().to_string();
            hud_status = HudStatus::Inserted;
            hud_msg = None;
            hide_delay_ms = 650;
        } else {
            let text_for_inject = processed_text.clone();
            let cfg_for_inject = cfg.clone();
            let fallback_app = active.target_app.clone();
            let expected_windows: Vec<isize> = fallback_app
                .as_ref()
                .and_then(|a| a.hwnd)
                .into_iter()
                .chain(window_at_stop)
                .collect();
            let inj = tokio::task::spawn_blocking(move || {
                if partly_typed {
                    // Part of the text is already in the window. Pasting all of it would repeat it.
                    return injector::copy_instead_of_pasting(
                        &text_for_inject,
                        fallback_app.map(|a| a.display_name),
                        "The typed draft could not be corrected",
                    );
                }
                injector::inject_text(
                    &text_for_inject,
                    &cfg_for_inject,
                    fallback_app.as_ref(),
                    &expected_windows,
                )
            })
            .await;
            // A crash while pasting must not lose the transcript: it still goes to the Vault.
            let (status, target) = match inj {
                Ok(inj) => {
                    if let Some(message) = &inj.message {
                        tracing::warn!("Paste: {message}");
                    }
                    (inj.status, inj.target_app)
                }
                Err(e) => {
                    tracing::error!("Paste task failed: {e}");
                    (InsertionStatus::Failed, None)
                }
            };

            insertion_status = status.as_str().to_string();
            if target.is_some() {
                final_target_app = target;
            }
            match status {
                InsertionStatus::Inserted => {
                    hud_status = HudStatus::Inserted;
                    hud_msg = None;
                    hide_delay_ms = 650;
                }
                InsertionStatus::CopiedFallback => {
                    hud_status = HudStatus::CopiedFallback;
                    hud_msg = Some("Copied, press Ctrl+V".to_string());
                    hide_delay_ms = 3200;
                }
                InsertionStatus::Failed => {
                    hud_status = HudStatus::Error;
                    hud_msg = Some("Not pasted, saved to Vault".to_string());
                    hide_delay_ms = 3200;
                }
                InsertionStatus::Empty => {
                    hud_status = HudStatus::Idle;
                }
            }
        }
    }
    if hud_status == HudStatus::CopiedFallback && outcome.incomplete {
        hud_msg = Some("Copied, but part is missing".to_string());
    }
    if hud_status == HudStatus::Inserted && (outcome.incomplete || translation_failed) {
        hud_status = HudStatus::Error;
        hud_msg = Some(if outcome.incomplete {
            "Part missing, see Vault".to_string()
        } else {
            "Not translated".to_string()
        });
        hide_delay_ms = 3200;
    }

    let target_app_icon = active
        .target_app
        .as_ref()
        .and_then(|app_info| app_icons::cache_icon_for_app(&state.data_dir, app_info));

    // Persist Audio Vault entry whenever audible/non-trivial audio was recorded
    if outcome.duration_ms >= 200 || !processed_text.is_empty() {
        let entry = VaultEntry {
            id: outcome.recording_id.clone(),
            created_at: Utc::now(),
            wav_filename: outcome.wav_filename.clone(),
            duration_ms: outcome.duration_ms,
            rms_dbfs: outcome.rms_dbfs,
            transcript: processed_text.clone(),
            detected_language: outcome.detected_language.clone(),
            mode: active.mode,
            target_app: final_target_app.clone(),
            target_app_icon,
            insertion_status: insertion_status.clone(),
            api_key_slot: Some(outcome.api_key_slot),
            session_recovered: outcome.session_recovered,
            word_count: processed_text.split_whitespace().count(),
            translate_to: (active.trigger == ActiveTrigger::Translate)
                .then(|| cfg.translate_target_language.clone()),
        };
        if let Err(e) = state.vault.upsert_entry(entry) {
            tracing::warn!("Failed to persist Audio Vault entry: {e}");
        }
    } else if outcome.wav_path.exists() {
        let _ = std::fs::remove_file(&outcome.wav_path);
    }

    emit_vault_updated(app, state);
    emit_keys_updated(app, state);

    if state.hud_generation.load(Ordering::SeqCst) == gen {
        emit_hud_state(
            app,
            state,
            HudStatePayload {
                status: hud_status,
                mode: active.mode,
                vad_mode: active.vad_mode,
                interim_text: String::new(),
                final_text: processed_text.clone(),
                detected_language: outcome.detected_language.clone(),
                target_app: final_target_app.clone(),
                api_key_slot: Some(outcome.api_key_slot),
                active_slot: Some(outcome.api_key_slot),
                from_slot: previous_hud.from_slot,
                to_slot: previous_hud.to_slot,
                message: hud_msg,
                started_at_ms: None,
                elapsed_ms: outcome.duration_ms,
                is_test_pad: active.test_pad_mode,
                is_voice_edit: previous_hud.is_voice_edit,
                session_recovered: outcome.session_recovered,
                mic_silent: false,
            },
        );
        schedule_hud_idle_or_hide(app, state, hide_delay_ms);
    }

    Ok(DictationStopResult {
        recording_id: outcome.recording_id,
        transcript: processed_text,
        detected_language: outcome.detected_language,
        duration_ms: outcome.duration_ms,
        insertion_status,
        target_app: final_target_app,
        api_key_slot: outcome.api_key_slot,
        session_recovered: outcome.session_recovered,
        used_replay_fallback: outcome.used_replay_fallback,
        incomplete: outcome.incomplete,
        latency_ms: outcome.latency_ms,
    })
}

async fn cancel_dictation_internal(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let mut active = {
        let _op_guard = state.session_op_lock.lock().await;
        hotkey::unregister_escape_cancel(app);
        state
            .active_dictation
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    };

    let cfg = state.current_config();
    if active.is_some() {
        sound_fx::play(sound_fx::SoundCue::Cancel, cfg.sound_effects_enabled);
    }
    sync_tray_visuals(app, false, &cfg);
    state.hud_generation.fetch_add(1, Ordering::SeqCst);

    if let Some(ref mut session_act) = active {
        if let Some(mut cap) = session_act.audio_capture.take() {
            let _ = tokio::task::spawn_blocking(move || {
                cap.stop();
            })
            .await;
        }
        if let Some(live) = session_act
            .live_session
            .lock()
            .ok()
            .and_then(|mut g| g.take())
        {
            live.cancel().await;
        }
        session_act.event_task.abort();
    }

    emit_hud_state(app, state, HudStatePayload::idle(&cfg));
    if cfg.keep_idle_pill_docked {
        window_ctrl::show_overlay_without_focus(app, cfg.pill_position);
    } else {
        window_ctrl::hide_overlay_window_now(app);
    }
    Ok(())
}

/// Runs hotkey requests one after another. Handling each in its own task let a quick release
/// overtake its own press, which left the microphone on, or let it stop the next dictation.
fn spawn_hotkey_worker(app: AppHandle, mut commands: mpsc::UnboundedReceiver<HotkeyCommand>) {
    tauri::async_runtime::spawn(async move {
        while let Some(command) = commands.recv().await {
            handle_hotkey_command(&app, command).await;
        }
    });
}

async fn handle_hotkey_command(app: &AppHandle, command: HotkeyCommand) {
    let state = app.state::<AppState>();
    let active = state.active_session();
    match command {
        HotkeyCommand::Start(trigger) if active.is_none() => {
            start_from_hotkey(app, &state, trigger).await;
        }
        HotkeyCommand::Stop(trigger) if active.is_some_and(|(t, _)| t == trigger) => {
            stop_in_background(app, &state).await;
        }
        HotkeyCommand::Toggle => match active {
            Some(_) => stop_in_background(app, &state).await,
            None => start_from_hotkey(app, &state, ActiveTrigger::Toggle).await,
        },
        HotkeyCommand::Promote => {
            if let Ok(mut guard) = state.active_dictation.lock() {
                if let Some(a) = guard.as_mut() {
                    if a.trigger == ActiveTrigger::PushToTalk {
                        a.trigger = ActiveTrigger::Toggle;
                    }
                }
            }
        }
        HotkeyCommand::Cancel if active.is_some() => {
            let _ = cancel_dictation_internal(app, &state).await;
        }
        HotkeyCommand::MicrophoneLost(generation)
            if active.is_some_and(|(_, g)| g == generation) =>
        {
            tracing::warn!("Microphone disconnected; finishing with the audio recorded so far");
            stop_in_background(app, &state).await;
        }
        // The request no longer applies, for example the release of a key that started nothing.
        _ => {}
    }
}

async fn start_from_hotkey(app: &AppHandle, state: &AppState, trigger: ActiveTrigger) {
    if let Err(err) = start_dictation_internal(app, state, None, Some(false), trigger).await {
        tracing::warn!("Hotkey start dictation failed ({trigger:?}): {err}");
    }
}

/// Stops recording now and transcribes in its own task, so the next key press is not kept waiting.
async fn stop_in_background(app: &AppHandle, state: &AppState) {
    match stop_recording(app, state).await {
        Ok(stopped) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                if let Err(err) = finish_dictation(&app, &state, stopped).await {
                    tracing::warn!("Dictation could not be finished: {err}");
                }
            });
        }
        Err(err) => tracing::debug!("Stop skipped: {err}"),
    }
}

fn apply_config_update(
    app: &AppHandle,
    state: &AppState,
    mut next: AppConfig,
) -> Result<AppConfig, String> {
    next.sanitize();
    hotkey::validate_shortcuts(&next)?;
    let previous = state.current_config();
    let vault_dir = custom_vault_dir(&next);
    if vault_dir != custom_vault_dir(&previous) {
        state
            .vault
            .set_custom_dir(vault_dir.as_deref())
            .map_err(|e| format!("Cannot use this recordings folder: {e}"))?;
    }

    next.save_to_file(&state.config_path)
        .map_err(|e| format!("Failed to save config: {e}"))?;

    // Only when this setting was changed: it may have been switched off in the Task Manager, and
    // saving another setting must not switch it on again.
    if next.launch_at_startup != previous.launch_at_startup {
        let startup = app.autolaunch();
        let changed = if next.launch_at_startup { startup.enable() } else { startup.disable() };
        if let Err(e) = changed {
            tracing::warn!("Could not change the startup entry: {e}");
        }
    }

    if let Ok(mut guard) = state.config.lock() {
        *guard = next.clone();
    }

    hotkey::sync_shortcuts(app, &next)?;
    sync_tray_visuals(app, state.is_dictating(), &next);

    if !state.is_dictating() {
        if next.keep_idle_pill_docked {
            emit_hud_state(app, state, HudStatePayload::idle(&next));
            window_ctrl::show_overlay_without_focus(app, next.pill_position);
        } else {
            window_ctrl::position_overlay_window(app, next.pill_position);
            window_ctrl::hide_overlay_window_now(app);
        }
    } else {
        window_ctrl::position_overlay_window(app, next.pill_position);
    }

    let _ = app.emit(EVENT_CONFIG_UPDATED, &next);
    Ok(next)
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands
// ---------------------------------------------------------------------------

#[tauri::command]
fn get_app_snapshot(app: AppHandle, state: State<'_, AppState>) -> Result<AppSnapshot, String> {
    let config = state.current_config();
    let key_pool = {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        build_keys_payload(&mut pool)
    };
    let rtt_values: Vec<u64> = key_pool
        .slots
        .iter()
        .filter(|s| s.has_key && s.enabled && s.health == kotha_core::KeyHealth::Healthy)
        .filter_map(|s| s.latency_ema_ms)
        .collect();
    let avg_rtt_ms = if rtt_values.is_empty() {
        None
    } else {
        Some(rtt_values.iter().sum::<u64>() / rtt_values.len() as u64)
    };

    let vault = state
        .vault
        .list_entries()
        .map_err(|e| format!("Failed to read Audio Vault: {e}"))?;
    let microphones = audio_capture::list_input_devices();
    let hud_state = state
        .hud_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| HudStatePayload::idle(&config));
    let autostart_enabled = app
        .autolaunch()
        .is_enabled()
        .unwrap_or(config.launch_at_startup);
    let tray_active = state
        .tray_handles
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);

    let hydrogen_status = build_hydrogen_snapshot(&state);

    Ok(AppSnapshot {
        config,
        keys: key_pool.keys.clone(),
        rotation_strategy: key_pool.strategy,
        key_pool,
        vault,
        microphones,
        hud: hud_state.clone(),
        hud_state,
        hydrogen_status,
        tray_active,
        autostart_enabled,
        data_dir: state.data_dir.display().to_string(),
        model_id: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
        avg_rtt_ms,
        app_version: APP_VERSION,
        update: state.update.lock().ok().and_then(|g| g.clone()),
    })
}

#[tauri::command]
async fn start_dictation(
    app: AppHandle,
    state: State<'_, AppState>,
    source_text: Option<String>,
    test_pad_mode: Option<bool>,
) -> Result<(), String> {
    start_dictation_internal(&app, &state, source_text, test_pad_mode, ActiveTrigger::Command).await
}

#[tauri::command]
async fn stop_dictation(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictationStopResult, String> {
    stop_dictation_internal(&app, &state).await
}

#[tauri::command]
async fn cancel_dictation(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    cancel_dictation_internal(&app, &state).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn simulate_hud_state(
    app: AppHandle,
    state: State<'_, AppState>,
    status: String,
    message: Option<String>,
    target_app: Option<String>,
    active_slot: Option<usize>,
    from_slot: Option<usize>,
    to_slot: Option<usize>,
    interim_text: Option<String>,
    final_text: Option<String>,
    detected_language: Option<String>,
    mode: Option<TranscriptionMode>,
) -> Result<HudStatePayload, String> {
    let parsed = HudStatus::from_input(&status)?;
    let cfg = state.current_config();
    state.hud_generation.fetch_add(1, Ordering::SeqCst);

    let (default_interim, default_final, default_msg) = match parsed {
        HudStatus::Idle => (String::new(), String::new(), None),
        HudStatus::Connecting => (String::new(), String::new(), None),
        HudStatus::Listening => (
            "আমি এখন WhatsApp-এ বাংলা এবং English মিশিয়ে কথা বলছি…".to_string(),
            String::new(),
            None,
        ),
        HudStatus::Recovering => (
            "Replaying buffered speech cleanly…".to_string(),
            String::new(),
            Some("Reconnecting".to_string()),
        ),
        HudStatus::Processing => (
            String::new(),
            "Sending message to team on WhatsApp".to_string(),
            None,
        ),
        HudStatus::Inserted => (
            String::new(),
            "Hey team, joining the call in five minutes — সব রেডি!".to_string(),
            None,
        ),
        HudStatus::CopiedFallback => (
            String::new(),
            "Hey team, joining the call in five minutes!".to_string(),
            Some("Copied".to_string()),
        ),
        HudStatus::Error => (
            String::new(),
            String::new(),
            Some("Simulated error state".to_string()),
        ),
    };

    let resolved_slot = active_slot.or(Some(if parsed == HudStatus::Recovering { 2 } else { 1 }));
    let payload = HudStatePayload {
        status: parsed,
        mode: mode.unwrap_or(cfg.transcription_mode),
        vad_mode: cfg.vad_mode,
        interim_text: interim_text.unwrap_or(default_interim),
        final_text: final_text.unwrap_or(default_final),
        detected_language: detected_language.or_else(|| Some("bn".to_string())),
        target_app: target_app.or_else(|| Some("WhatsApp".to_string())),
        api_key_slot: resolved_slot,
        active_slot: resolved_slot,
        from_slot: from_slot.or(if parsed == HudStatus::Recovering {
            Some(1)
        } else {
            None
        }),
        to_slot: to_slot.or(if parsed == HudStatus::Recovering {
            Some(2)
        } else {
            None
        }),
        message: message.or(default_msg),
        started_at_ms: if parsed == HudStatus::Listening {
            Some(Utc::now().timestamp_millis().max(0) as u64)
        } else {
            None
        },
        elapsed_ms: if parsed == HudStatus::Idle { 0 } else { 2450 },
        is_test_pad: false,
        is_voice_edit: false,
        session_recovered: parsed == HudStatus::Recovering,
        mic_silent: false,
    };

    emit_hud_state(&app, &state, payload.clone());

    if parsed == HudStatus::Listening {
        let bands: Vec<f32> = (0..audio_capture::LEVEL_BANDS)
            .map(|i| {
                let x = (i as f32 - 11.5).abs() / 11.5;
                (0.82 * (1.0 - x * 0.65)).clamp(0.12, 0.95)
            })
            .collect();
        let bars = bands.clone();
        let _ = app.emit(
            EVENT_AUDIO_LEVELS,
            AudioLevelsPayload {
                rms: 0.42,
                bands,
                bars,
            },
        );
    }

    if parsed == HudStatus::Idle && !cfg.keep_idle_pill_docked {
        window_ctrl::hide_overlay_window_now(&app);
    } else {
        window_ctrl::show_overlay_without_focus(&app, cfg.pill_position);
    }

    Ok(payload)
}

#[tauri::command]
fn show_studio_window(app: AppHandle) -> Result<(), String> {
    window_ctrl::show_and_focus_studio(&app);
    Ok(())
}

#[tauri::command]
fn hide_overlay_window(app: AppHandle) -> Result<(), String> {
    window_ctrl::hide_overlay_window_now(&app);
    Ok(())
}

#[tauri::command]
fn set_overlay_visible(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: bool,
) -> Result<(), String> {
    if visible {
        let cfg = state.current_config();
        window_ctrl::show_overlay_without_focus(&app, cfg.pill_position);
    } else {
        window_ctrl::hide_overlay_window_now(&app);
    }
    Ok(())
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    apply_config_update(&app, &state, config)
}

#[tauri::command]
fn set_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: usize,
    key: Option<String>,
    label: Option<String>,
    enabled: Option<bool>,
) -> Result<KeysUpdatedPayload, String> {
    {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;

        let trimmed_key = key.as_deref().map(str::trim).unwrap_or("");
        if trimmed_key.is_empty() {
            // Preserve existing stored API key when updating label or enabled toggle alone
            let existing = pool
                .slots
                .iter()
                .find(|s| s.slot == slot)
                .map(|s| s.key.clone())
                .ok_or_else(|| format!("Slot must be 1..={}", kotha_core::MAX_API_KEYS))?;
            pool.set_slot_key(slot, existing, label, enabled)
                .map_err(|e| e.to_string())?;
        } else {
            pool.set_slot_key(slot, trimmed_key.to_string(), label, enabled)
                .map_err(|e| e.to_string())?;
        }

        pool.save_to_file(&state.keys_path)
            .map_err(|e| format!("Failed to persist keys: {e}"))?;
    }
    Ok(emit_keys_updated(&app, &state))
}

#[tauri::command]
fn clear_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: usize,
) -> Result<KeysUpdatedPayload, String> {
    {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        pool.clear_slot(slot).map_err(|e| e.to_string())?;
        pool.save_to_file(&state.keys_path)
            .map_err(|e| format!("Failed to persist keys: {e}"))?;
    }
    Ok(emit_keys_updated(&app, &state))
}

#[tauri::command]
fn set_rotation_strategy(
    app: AppHandle,
    state: State<'_, AppState>,
    strategy: RotationStrategy,
) -> Result<KeysUpdatedPayload, String> {
    {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        pool.strategy = strategy;
        pool.save_to_file(&state.keys_path)
            .map_err(|e| format!("Failed to persist keys: {e}"))?;
    }
    Ok(emit_keys_updated(&app, &state))
}

#[tauri::command]
async fn test_api_key_slot(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: usize,
) -> Result<KeyTestResult, String> {
    let raw_key = {
        let pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        let found = pool
            .slots
            .iter()
            .find(|s| s.slot == slot)
            .ok_or_else(|| format!("Invalid slot {slot}; expected 1..=5"))?;
        found.key.clone()
    };

    let result = test_api_key(&raw_key, Some(slot)).await;

    if !raw_key.trim().is_empty() {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        pool.record_test_result(
            slot,
            result.ok,
            result.latency_ms,
            result.failure_kind,
            if result.ok {
                None
            } else {
                Some(result.message.clone())
            },
            Utc::now(),
        );
        let _ = pool.save_to_file(&state.keys_path);
    }

    emit_keys_updated(&app, &state);
    Ok(result)
}

#[tauri::command]
async fn test_all_api_keys(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<KeyTestResult>, String> {
    let targets: Vec<(usize, String)> = {
        let pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        pool.slots
            .iter()
            .filter(|s| !s.key.trim().is_empty())
            .map(|s| (s.slot, s.key.clone()))
            .collect()
    };

    if targets.is_empty() {
        return Ok(Vec::new());
    }

    let mut set = tokio::task::JoinSet::new();
    for (slot, raw_key) in targets {
        set.spawn(async move { test_api_key(&raw_key, Some(slot)).await });
    }

    let mut results = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(r) = res {
            results.push(r);
        }
    }
    results.sort_by_key(|r| r.slot.unwrap_or(usize::MAX));

    {
        let mut pool = state
            .key_pool
            .lock()
            .map_err(|_| "Key pool lock poisoned".to_string())?;
        let now = Utc::now();
        for r in &results {
            if let Some(slot) = r.slot {
                pool.record_test_result(
                    slot,
                    r.ok,
                    r.latency_ms,
                    r.failure_kind,
                    if r.ok { None } else { Some(r.message.clone()) },
                    now,
                );
            }
        }
        let _ = pool.save_to_file(&state.keys_path);
    }

    emit_keys_updated(&app, &state);
    Ok(results)
}

#[tauri::command]
fn list_vault_entries(state: State<'_, AppState>) -> Result<Vec<VaultEntry>, String> {
    state
        .vault
        .list_entries()
        .map_err(|e| format!("Failed to read Audio Vault: {e}"))
}

#[tauri::command]
fn get_vault_audio_base64(state: State<'_, AppState>, id: String) -> Result<String, String> {
    let entry = state
        .vault
        .get_entry(&id)
        .map_err(|e| format!("Failed to query Audio Vault: {e}"))?
        .ok_or_else(|| format!("Audio Vault entry '{id}' not found"))?;
    let wav_path = state.vault.wav_path(&entry.wav_filename);
    let bytes = std::fs::read(&wav_path)
        .map_err(|e| format!("Failed to read WAV file {}: {e}", wav_path.display()))?;
    Ok(BASE64.encode(&bytes))
}

#[tauri::command]
fn get_app_icons_map(state: State<'_, AppState>) -> std::collections::HashMap<String, String> {
    app_icons::load_cached_icons_map(&state.data_dir)
}

#[tauri::command]
async fn retranscribe_vault_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<VaultEntry, String> {
    retranscribe(&app, &state, id).await
}

async fn retranscribe(app: &AppHandle, state: &AppState, id: String) -> Result<VaultEntry, String> {
    let mut entry = state
        .vault
        .get_entry(&id)
        .map_err(|e| format!("Failed to query Audio Vault: {e}"))?
        .ok_or_else(|| format!("Audio Vault entry '{id}' not found"))?;
    let wav_path = state.vault.wav_path(&entry.wav_filename);
    if !wav_path.exists() {
        return Err(format!("WAV recording missing at {}", wav_path.display()));
    }

    let cfg = state.current_config();
    let setup = SessionSetupOptions {
        mode: cfg.transcription_mode,
        vad_mode: cfg.vad_mode,
        custom_vocabulary: cfg.custom_vocabulary.clone(),
        language_codes: cfg.language_codes.clone(),
        source_text: None,
        resumption_handle: None,
    };

    let accurate = if cfg.final_pass_enabled {
        transcribe_wav_accurately(state, &wav_path, &setup).await.ok()
    } else {
        None
    };
    let replay = match accurate.filter(|t| !t.text.is_empty()) {
        Some(t) => ReplayResult {
            transcript: t.text,
            detected_language: t.detected_language,
            api_key_slot: t.slot,
            complete: true,
            latency_ms: 0,
        },
        None => transcribe_saved_wav(
            state.key_pool.clone(),
            Some(state.keys_path.clone()),
            &wav_path,
            &setup,
            None,
        )
        .await
        .map_err(|e| {
            emit_keys_updated(app, state);
            e.to_string()
        })?,
    };

    let mut spoken = replay.transcript.trim().to_string();
    if let Some(language) = entry.translate_to.as_deref().filter(|_| !spoken.is_empty()) {
        let keys = Some(state.keys_path.as_path());
        match kotha_core::translate_text(&state.key_pool, keys, &spoken, language, &cfg.translate_model).await {
            Ok(translated) => spoken = translated.text,
            Err(e) if !entry.transcript.trim().is_empty() => {
                tracing::warn!("Translation failed again: {e}");
                return Err("It could not be translated this time. The old text is kept.".to_string());
            }
            Err(e) => tracing::warn!("Translation failed, using the transcript: {e}"),
        }
    }
    let final_text = if spoken.is_empty() { String::new() } else { cfg.apply_snippets(&spoken) };
    // A failed retry must not replace a transcript that is already there.
    if !entry.transcript.trim().is_empty() {
        if final_text.is_empty() {
            return Err("No speech was found this time. The old transcript is kept.".to_string());
        }
        if !replay.complete {
            return Err("Only part could be transcribed. The old transcript is kept.".to_string());
        }
    }
    // This took a while: the user may have deleted the recording meanwhile.
    if !matches!(state.vault.get_entry(&id), Ok(Some(_))) {
        return Err("This recording was deleted.".to_string());
    }
    entry.mode = cfg.transcription_mode;
    update_vault_entry_transcript(
        &state.vault,
        &mut entry,
        final_text,
        replay.detected_language,
        replay.api_key_slot,
    )
    .map_err(|e| format!("Failed to update Audio Vault entry: {e}"))?;

    emit_vault_updated(app, state);
    emit_keys_updated(app, state);
    Ok(entry)
}

/// Transcribes the newest recording again and leaves the text on the clipboard. Used from the tray,
/// where the user cannot see which window would receive it.
async fn retry_last_recording(app: &AppHandle, state: &AppState) {
    if state.is_dictating() {
        return;
    }
    let cfg = state.current_config();
    let generation = state.hud_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let show = |status: HudStatus, message: Option<String>| {
        if state.hud_generation.load(Ordering::SeqCst) != generation {
            return;
        }
        let mut hud = HudStatePayload::idle(&cfg);
        hud.status = status;
        hud.message = message;
        window_ctrl::show_overlay_without_focus(app, cfg.pill_position);
        emit_hud_state(app, state, hud);
        if status != HudStatus::Processing {
            schedule_hud_idle_or_hide(app, state, 3200);
        }
    };
    let Some(last) = newest_entry(state, |_| true) else {
        return show(HudStatus::Error, Some("No recording yet".into()));
    };
    show(HudStatus::Processing, None);
    match retranscribe(app, state, last.id).await {
        Ok(entry) if entry.transcript.trim().is_empty() => {
            show(HudStatus::Error, Some("No speech".into()));
        }
        Ok(entry) => match injector::copy_text_to_clipboard(&entry.transcript) {
            Ok(()) => show(HudStatus::CopiedFallback, Some("Copied, press Ctrl+V".into())),
            Err(_) => show(HudStatus::Error, Some("See Audio Vault".into())),
        },
        Err(e) => {
            tracing::warn!("Retry failed: {e}");
            show(HudStatus::Error, Some("Retry failed, audio saved".into()));
        }
    }
}

fn newest_entry(state: &AppState, wanted: impl Fn(&VaultEntry) -> bool) -> Option<VaultEntry> {
    let entries = state.vault.list_entries().ok()?;
    entries.into_iter().filter(|e| wanted(e)).max_by_key(|e| e.created_at)
}

async fn transcribe_wav_accurately(
    state: &AppState,
    wav_path: &std::path::Path,
    setup: &SessionSetupOptions,
) -> Result<kotha_core::FinalTranscript, String> {
    let (_rate, pcm) = kotha_core::read_wav_pcm16(wav_path).map_err(|e| e.to_string())?;
    kotha_core::transcribe_recording(&state.key_pool, Some(state.keys_path.as_path()), &pcm, setup)
        .await
        .map_err(|e| e.to_string())
}

/// One way of transcribing or translating, for the comparison in the Vault.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ComparedText {
    name: String,
    text: Option<String>,
    error: Option<String>,
    elapsed_ms: u64,
}

impl ComparedText {
    fn new(name: impl Into<String>, started: Instant, result: Result<String, String>) -> Self {
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (text, error) = match result {
            Ok(text) => (Some(text), None),
            Err(error) => (None, Some(error)),
        };
        Self { name: name.into(), text, error, elapsed_ms }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultComparison {
    transcripts: Vec<ComparedText>,
    translations: Vec<ComparedText>,
}

/// Runs a saved recording through the method of version 2.4.0 and through the current one, so the
/// user can judge on their own voice. Changes nothing in the Vault.
#[tauri::command]
async fn compare_vault_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    translate: bool,
) -> Result<VaultComparison, String> {
    let entry = state
        .vault
        .get_entry(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "This recording no longer exists.".to_string())?;
    let wav_path = state.vault.wav_path(&entry.wav_filename);
    if !wav_path.exists() {
        return Err("The audio file is missing.".to_string());
    }
    let cfg = state.current_config();
    let setup = |mode, language_codes| SessionSetupOptions {
        mode,
        vad_mode: cfg.vad_mode,
        custom_vocabulary: cfg.custom_vocabulary.clone(),
        language_codes,
        source_text: None,
        resumption_handle: None,
    };

    let started = Instant::now();
    let before = transcribe_saved_wav(
        state.key_pool.clone(),
        Some(state.keys_path.clone()),
        &wav_path,
        &setup(TranscriptionMode::Smart, Vec::new()),
        None,
    )
    .await
    .map(|r| r.transcript)
    .map_err(|e| e.to_string());
    let mut transcripts = vec![ComparedText::new("Version 2.4.0 (live, Smart)", started, before.clone())];

    let started = Instant::now();
    let after = transcribe_wav_accurately(
        &state,
        &wav_path,
        &setup(cfg.transcription_mode, cfg.language_codes.clone()),
    )
    .await
    .map(|t| t.text);
    transcripts.push(ComparedText::new("Now (final pass)", started, after.clone()));

    let mut translations = Vec::new();
    if translate {
        // Version 2.4.0 asked for gemini-2.5-flash. Google now answers those requests with
        // gemini-3.5-flash-lite.
        for (name, source, model) in [
            ("Translation of the old text", &before, "gemini-3.5-flash-lite"),
            ("Translation of the new text", &after, cfg.translate_model.as_str()),
        ] {
            let Ok(source) = source else { continue };
            let started = Instant::now();
            let result = kotha_core::translate_text(
                &state.key_pool,
                Some(state.keys_path.as_path()),
                source,
                &cfg.translate_target_language,
                model,
            )
            .await;
            let used = result.as_ref().map(|t| t.model.clone()).unwrap_or_default();
            let label = if used.is_empty() { name.to_string() } else { format!("{name} ({used})") };
            translations.push(ComparedText::new(
                label,
                started,
                result.map(|t| t.text).map_err(|e| e.to_string()),
            ));
        }
    }
    emit_keys_updated(&app, &state);
    Ok(VaultComparison { transcripts, translations })
}

/// The pixels behind the pill for the glass effect. See `backdrop`.
#[tauri::command(async)]
fn grab_backdrop(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    force: bool,
) -> tauri::ipc::Response {
    tauri::ipc::Response::new(copy_backdrop(&window, &state, (x, y, width, height), force))
}

#[cfg(windows)]
fn copy_backdrop(
    window: &tauri::WebviewWindow,
    state: &AppState,
    rect: (f64, f64, f64, f64),
    force: bool,
) -> Vec<u8> {
    use backdrop::{answer, answer_pixels, platform, Answer};
    if window.label() != "overlay" {
        return answer(Answer::Unavailable);
    }
    let (Ok(hwnd), Ok(scale)) = (window.hwnd(), window.scale_factor()) else {
        return answer(Answer::Unavailable);
    };
    let hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    let enabled = state.current_config().live_glass;
    if !platform::exclude_from_capture(hwnd, enabled) || !enabled {
        return answer(Answer::Unavailable);
    }
    let Some(bounds) = platform::window_rect(hwnd) else {
        return answer(Answer::Hidden);
    };
    if platform::full_screen_program_is_running() {
        return answer(Answer::Unavailable);
    }
    let Some(area) = backdrop::area_in_window(bounds, scale, rect) else {
        return answer(Answer::Unavailable);
    };
    match platform::copy_screen(area) {
        Some(pixels) if state.last_backdrop.is_new(area, &pixels, force) => answer_pixels(area, &pixels),
        Some(_) => answer(Answer::Unchanged),
        None => answer(Answer::Unavailable),
    }
}

#[cfg(not(windows))]
fn copy_backdrop(
    _window: &tauri::WebviewWindow,
    _state: &AppState,
    _rect: (f64, f64, f64, f64),
    _force: bool,
) -> Vec<u8> {
    backdrop::answer(backdrop::Answer::Unavailable)
}

#[tauri::command]
fn delete_vault_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    let removed = state
        .vault
        .delete_entry(&id)
        .map_err(|e| format!("Failed to delete Audio Vault entry: {e}"))?;
    if removed {
        emit_vault_updated(&app, &state);
    }
    Ok(removed)
}

#[tauri::command]
fn list_microphones() -> Vec<AudioDeviceInfo> {
    audio_capture::list_input_devices()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MicTestPayload {
    /// Loudness of the last tenth of a second, 0 at most.
    dbfs: f32,
    running: bool,
}

const MIC_TEST_LENGTH: Duration = Duration::from_secs(12);

/// Listens for a few seconds and reports only how loud it is. The sound itself is thrown away.
#[tauri::command]
async fn start_mic_test(
    app: AppHandle,
    state: State<'_, AppState>,
    device: Option<String>,
) -> Result<String, String> {
    let _op_guard = state.session_op_lock.lock().await;
    if state.is_dictating() {
        return Err("Finish the dictation first.".to_string());
    }
    stop_mic_test_now(&state).await;
    let id = state.mic_test_id.fetch_add(1, Ordering::SeqCst) + 1;
    let app_for_levels = app.clone();
    let capture = tokio::task::spawn_blocking(move || {
        AudioCapture::start(
            device,
            move |pcm| {
                let _ = app_for_levels.emit(
                    EVENT_MIC_TEST,
                    MicTestPayload { dbfs: level_dbfs(pcm), running: true },
                );
            },
            |_| {},
            || {},
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    let name = capture.used().name.clone();
    if let Ok(mut guard) = state.mic_test.lock() {
        *guard = Some(capture);
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(MIC_TEST_LENGTH).await;
        let state = app.state::<AppState>();
        if state.mic_test_id.load(Ordering::SeqCst) == id {
            stop_mic_test_now(&state).await;
            let _ = app.emit(EVENT_MIC_TEST, MicTestPayload { dbfs: -120.0, running: false });
        }
    });
    Ok(name)
}

#[tauri::command]
async fn stop_mic_test(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    stop_mic_test_now(&state).await;
    let _ = app.emit(EVENT_MIC_TEST, MicTestPayload { dbfs: -120.0, running: false });
    Ok(())
}

async fn stop_mic_test_now(state: &AppState) {
    let running = state.mic_test.lock().ok().and_then(|mut g| g.take());
    if let Some(capture) = running {
        state.mic_test_id.fetch_add(1, Ordering::SeqCst);
        // Closing the device can take a moment.
        let _ = tokio::task::spawn_blocking(move || drop(capture)).await;
    }
}

#[tauri::command]
async fn check_for_updates_now(app: AppHandle) -> Result<UpdateInfo, String> {
    look_for_update(&app).await
}

async fn look_for_update(app: &AppHandle) -> Result<UpdateInfo, String> {
    let info = check_for_update(APP_VERSION).await.map_err(|e| {
        tracing::info!("Update check failed: {e}");
        "Could not ask GitHub for the newest version. Try again later.".to_string()
    })?;
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.update.lock() {
        *guard = Some(info.clone());
    }
    if let Some(version) = info.latest.as_ref().filter(|_| info.newer) {
        let guard = state.tray_handles.lock();
        if let Ok(Some(handles)) = guard.as_deref() {
            let _ = handles.update_item.set_text(format!("Get Version {version}"));
        }
        drop(guard);
    }
    let _ = app.emit(EVENT_UPDATE_INFO, &info);
    Ok(info)
}

/// Only tells the user about a new version. Installing it stays their decision.
fn spawn_update_checks(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            if app.state::<AppState>().current_config().check_for_updates {
                let _ = look_for_update(&app).await;
            }
            tokio::time::sleep(Duration::from_secs(12 * 60 * 60)).await;
        }
    });
}

#[tauri::command]
fn export_portable_config(state: State<'_, AppState>) -> Result<String, String> {
    let bundle = PortableConfigBundle {
        exported_at: Utc::now().to_rfc3339(),
        config: state.current_config(),
    };
    serde_json::to_string_pretty(&bundle)
        .map_err(|e| format!("Failed to serialize portable config: {e}"))
}

#[tauri::command]
fn import_portable_config(
    app: AppHandle,
    state: State<'_, AppState>,
    json: String,
) -> Result<AppConfig, String> {
    let mut parsed_cfg = if let Ok(bundle) = serde_json::from_str::<PortableConfigBundle>(&json) {
        bundle.config
    } else {
        serde_json::from_str::<AppConfig>(&json)
            .map_err(|e| format!("Invalid portable configuration JSON: {e}"))?
    };
    // A folder path from another PC rarely exists here.
    parsed_cfg.vault_dir = state.current_config().vault_dir;
    apply_config_update(&app, &state, parsed_cfg)
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    injector::copy_text_to_clipboard(&text)
}

#[tauri::command]
fn set_hotkeys_suspended(app: AppHandle, suspended: bool) -> Result<(), String> {
    app.state::<HotkeyController>().set_suspended(suspended);
    Ok(())
}

#[tauri::command]
fn toggle_dictation(app: AppHandle) {
    app.state::<HotkeyController>().send(HotkeyCommand::Toggle);
}

#[tauri::command]
fn set_overlay_hit_rect(x: f64, y: f64, width: f64, height: f64) -> Result<(), String> {
    window_ctrl::update_overlay_hit_rect(window_ctrl::LogicalHitRect {
        x,
        y,
        width,
        height,
    });
    Ok(())
}

#[tauri::command]
fn get_hydrogen_status(state: State<'_, AppState>) -> Result<HydrogenStatusSnapshot, String> {
    Ok(build_hydrogen_snapshot(&state))
}

#[tauri::command]
async fn run_hydrogen_vocab_sync_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HydrogenSyncOutcome, String> {
    run_hydrogen_sync_cycle(&app, &state, true).await
}

fn spawn_hydrogen_vocab_scheduler(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            let state = app.state::<AppState>();
            if let Err(err) = run_hydrogen_sync_cycle(&app, &state, false).await {
                tracing::debug!("Hydrogen auto-vocab check: {err}");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

/// Applies the retention setting. The app often runs for weeks, so doing this only at startup
/// would keep recordings much longer than Settings promises.
fn spawn_vault_cleanup(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let handle = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let state = handle.state::<AppState>();
                let days = state.current_config().audio_vault_retention_days;
                match state.vault.prune_older_than_days(days) {
                    Ok(0) => {}
                    Ok(_) => emit_vault_updated(&handle, &state),
                    Err(e) => tracing::warn!("Audio Vault cleanup failed: {e}"),
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
        }
    });
}

fn setup_tray(app: &AppHandle, cfg: &AppConfig) -> Result<(), String> {
    let dictate_item = MenuItem::with_id(
        app,
        "dictate_toggle",
        "Start Dictation",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let open_studio_item = MenuItem::with_id(
        app,
        "open_studio",
        "Open Justsay",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;

    let mode_smart_item = CheckMenuItem::with_id(
        app,
        "mode_smart",
        "Tidy up my words",
        true,
        cfg.transcription_mode == TranscriptionMode::Smart,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let mode_verbatim_item = CheckMenuItem::with_id(
        app,
        "mode_verbatim",
        "Write as spoken",
        true,
        cfg.transcription_mode == TranscriptionMode::Verbatim,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let mode_submenu = Submenu::with_items(
        app,
        "Mode",
        true,
        &[&mode_smart_item, &mode_verbatim_item],
    )
    .map_err(|e| e.to_string())?;

    let autostart_item = CheckMenuItem::with_id(
        app,
        "autostart_toggle",
        "Launch at Startup",
        true,
        cfg.launch_at_startup,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let retry_item =
        MenuItem::with_id(app, "retry_last", "Retry Last Recording", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let copy_item = MenuItem::with_id(app, "copy_last", "Copy Last Text", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let update_item =
        MenuItem::with_id(app, "update", "Check for Updates", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let quit_item =
        MenuItem::with_id(app, "quit", "Quit Justsay", true, None::<&str>).map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        app,
        &[
            &dictate_item,
            &retry_item,
            &copy_item,
            &open_studio_item,
            &mode_submenu,
            &autostart_item,
            &update_item,
            &sep,
            &quit_item,
        ],
    )
    .map_err(|e| e.to_string())?;

    let idle_icon = Image::from_bytes(TRAY_IDLE_PNG).map_err(|e| e.to_string())?;

    let tray = TrayIconBuilder::with_id("kotha-tray")
        .icon(idle_icon)
        .tooltip("Justsay by Sakib — Voice Dictation")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window_ctrl::show_and_focus_studio(tray.app_handle());
            }
        })
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "dictate_toggle" => {
                app_handle
                    .state::<HotkeyController>()
                    .send(HotkeyCommand::Toggle);
            }
            "retry_last" => {
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    retry_last_recording(&handle, &handle.state::<AppState>()).await;
                });
            }
            "copy_last" => {
                let st = app_handle.state::<AppState>();
                if let Some(entry) = newest_entry(&st, |e| !e.transcript.trim().is_empty()) {
                    if let Err(e) = injector::copy_text_to_clipboard(&entry.transcript) {
                        tracing::warn!("Could not copy the last text: {e}");
                    }
                }
            }
            "update" => {
                let st = app_handle.state::<AppState>();
                let newer = st.update.lock().is_ok_and(|g| g.as_ref().is_some_and(|u| u.newer));
                if newer {
                    let _ = open_external_url(DOWNLOAD_PAGE.to_string());
                    return;
                }
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let text = match look_for_update(&handle).await {
                        Ok(info) if info.newer => {
                            window_ctrl::show_and_focus_studio(&handle);
                            return;
                        }
                        Ok(_) => format!("Up to Date ({APP_VERSION})"),
                        Err(_) => "Check for Updates (Failed)".to_string(),
                    };
                    let st = handle.state::<AppState>();
                    let guard = st.tray_handles.lock();
                    if let Ok(Some(handles)) = guard.as_deref() {
                        let _ = handles.update_item.set_text(text);
                    }
                    drop(guard);
                });
            }
            "open_studio" => {
                window_ctrl::show_and_focus_studio(app_handle);
            }
            "mode_smart" => {
                let st = app_handle.state::<AppState>();
                let mut cfg = st.current_config();
                cfg.transcription_mode = TranscriptionMode::Smart;
                let _ = apply_config_update(app_handle, &st, cfg);
            }
            "mode_verbatim" => {
                let st = app_handle.state::<AppState>();
                let mut cfg = st.current_config();
                cfg.transcription_mode = TranscriptionMode::Verbatim;
                let _ = apply_config_update(app_handle, &st, cfg);
            }
            "autostart_toggle" => {
                let st = app_handle.state::<AppState>();
                let mut cfg = st.current_config();
                cfg.launch_at_startup = !cfg.launch_at_startup;
                let _ = apply_config_update(app_handle, &st, cfg);
            }
            "quit" => {
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let st = handle.state::<AppState>();
                    let _ = cancel_dictation_internal(&handle, &st).await;
                    handle.exit(0);
                });
            }
            _ => {}
        })
        .build(app)
        .map_err(|e| e.to_string())?;

    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.tray_handles.lock() {
        *guard = Some(TrayHandles {
            tray,
            dictate_item,
            mode_smart_item,
            mode_verbatim_item,
            autostart_item,
            update_item,
        });
    }
    Ok(())
}

fn is_trial() -> bool {
    std::env::var_os("JUSTSAY_DATA_DIR").is_some_and(|dir| !dir.is_empty())
}

/// The installer and the portable file have different names.
fn is_installed_copy() -> bool {
    !cfg!(debug_assertions)
        && std::env::current_exe()
            .ok()
            .and_then(|exe| exe.file_stem().map(|name| name == "kotha-desktop"))
            .unwrap_or(false)
}

/// Whether to write the startup entry when the app opens. After the first start it is only
/// refreshed, because it may still point to a portable copy that was deleted since.
fn should_register_startup(
    is_trial: bool,
    is_first_run: bool,
    wanted: bool,
    enabled: Option<bool>,
    is_installed: bool,
) -> bool {
    !is_trial
        && wanted
        && match enabled {
            Some(true) => is_installed,
            Some(false) => is_first_run,
            None => false,
        }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::initialize().expect("Failed to initialize Justsay state");
    let autostart_arg = std::env::args().any(|a| a == "--autostart");
    let (hotkeys, hotkey_commands) = HotkeyController::new();

    let mut builder = tauri::Builder::default();
    // A trial with its own data folder may run beside the installed copy.
    if !is_trial() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window_ctrl::show_and_focus_studio(app);
        }));
    }
    builder
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(app_state)
        .manage(hotkeys)
        .on_window_event(|window, event| {
            if window.label() == "studio" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    // Closing the window while a new shortcut is being recorded must not leave
                    // every hotkey switched off.
                    window.state::<HotkeyController>().set_suspended(false);
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle();
            let state = handle.state::<AppState>();
            let cfg = state.current_config();

            // Enable OS autostart on first run when config.launch_at_startup == true
            let enabled = handle.autolaunch().is_enabled().ok();
            if should_register_startup(
                is_trial(),
                state.is_first_run,
                cfg.launch_at_startup,
                enabled,
                is_installed_copy(),
            ) {
                let _ = handle.autolaunch().enable();
            }

            window_ctrl::configure_overlay_window(handle);

            if let Err(e) = setup_tray(handle, &cfg) {
                tracing::warn!("System tray unavailable in current session: {e}");
            }

            // Runs only in the first instance, and before any hotkey can start a recording.
            match state.vault.recover_orphans() {
                Ok(0) => {}
                Ok(n) => tracing::info!("Recovered {n} recordings from an interrupted session"),
                Err(e) => tracing::warn!("Could not check for interrupted recordings: {e}"),
            }
            spawn_vault_cleanup(handle.clone());

            spawn_hotkey_worker(handle.clone(), hotkey_commands);
            if let Err(e) = hotkey::sync_shortcuts(handle, &cfg) {
                tracing::warn!("Global shortcut setup warning: {e}");
            }

            spawn_hydrogen_vocab_scheduler(handle.clone());
            spawn_update_checks(handle.clone());

            if cfg.keep_idle_pill_docked {
                window_ctrl::show_overlay_without_focus(handle, cfg.pill_position);
            }

            if autostart_arg {
                if let Some(studio) = handle.get_webview_window("studio") {
                    let _ = studio.hide();
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_snapshot,
            start_dictation,
            stop_dictation,
            cancel_dictation,
            simulate_hud_state,
            show_studio_window,
            hide_overlay_window,
            set_overlay_visible,
            save_config,
            set_api_key,
            clear_api_key,
            set_rotation_strategy,
            test_api_key_slot,
            test_all_api_keys,
            list_vault_entries,
            get_vault_audio_base64,
            get_app_icons_map,
            retranscribe_vault_entry,
            compare_vault_entry,
            grab_backdrop,
            delete_vault_entry,
            list_microphones,
            start_mic_test,
            stop_mic_test,
            check_for_updates_now,
            export_portable_config,
            import_portable_config,
            copy_to_clipboard,
            set_hotkeys_suspended,
            toggle_dictation,
            set_overlay_hit_rect,
            get_hydrogen_status,
            run_hydrogen_vocab_sync_now,
            reveal_vault_entry_in_explorer,
            open_vault_folder,
            get_vault_folder_path,
            open_external_url,
            translate_text,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Justsay desktop application");
}

#[tauri::command]
fn get_vault_folder_path(state: State<'_, AppState>) -> String {
    state.vault.recordings_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn open_vault_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.vault.recordings_dir();
    let _ = std::fs::create_dir_all(&dir);
    open_path_in_os(&dir, false)
}

#[tauri::command]
fn reveal_vault_entry_in_explorer(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let entry = state
        .vault
        .get_entry(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Recording not found".to_string())?;
    let path = state.vault.wav_path(&entry.wav_filename);
    if path.exists() {
        open_path_in_os(&path, true)
    } else {
        open_path_in_os(&state.vault.recordings_dir(), false)
    }
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("mailto:"))
    {
        return Err("Only http/https/mailto links are allowed.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"') {
        return Err("This link contains characters that are not allowed.".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        // Not `cmd /C start`: the command shell would run anything after a `&` in the link.
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(trimmed));
        let code = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if code <= 32 {
            return Err(format!("Windows could not open the link (code {code})"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn translate_text(
    state: State<'_, AppState>,
    text: String,
    target_language: Option<String>,
) -> Result<String, String> {
    let cfg = state.current_config();
    let target = target_language.unwrap_or(cfg.translate_target_language);
    kotha_core::translate_text(
        &state.key_pool,
        Some(state.keys_path.as_path()),
        &text,
        &target,
        &cfg.translate_model,
    )
    .await
    .map(|t| t.text)
    .map_err(|e| e.to_string())
}

fn open_path_in_os(path: &std::path::Path, select_file: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer.exe");
        if select_file {
            cmd.arg(format!("/select,{}", path.to_string_lossy()));
        } else {
            cmd.arg(path.to_string_lossy().to_string());
        }
        cmd.spawn().map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if select_file {
            cmd.arg("-R");
        }
        cmd.arg(path);
        cmd.spawn().map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if select_file {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_is_not_switched_on_behind_the_users_back() {
        assert!(should_register_startup(false, true, true, Some(false), false), "first start");
        assert!(!should_register_startup(false, false, true, Some(false), true), "off in Task Manager");
        assert!(should_register_startup(false, false, true, Some(true), true), "refresh the path");
        assert!(!should_register_startup(false, false, true, Some(true), false), "portable copy");
        assert!(!should_register_startup(false, true, false, Some(false), true));
        assert!(!should_register_startup(true, true, true, Some(false), true), "a trial");
    }

    #[test]
    fn a_used_up_limit_names_the_time_it_ends() {
        let limit = Some(FailureReason::LimitReached);
        let text = not_transcribed_message(limit, Some(Duration::from_secs(600)));
        assert!(text.starts_with("Key limit until ") && text.ends_with(", audio saved"), "{text}");
        assert_eq!(not_transcribed_message(limit, None), "Key limit reached, audio saved");
        assert_eq!(not_transcribed_message(None, None), "No connection, audio saved");
    }

    #[test]
    fn every_file_has_the_same_version() {
        for file in [include_str!("../tauri.conf.json"), include_str!("../../package.json")] {
            let json: serde_json::Value = serde_json::from_str(file).unwrap();
            assert_eq!(json["version"], APP_VERSION);
        }
    }

    #[test]
    fn hud_status_parses_all_variants_case_insensitively() {
        assert_eq!(HudStatus::from_input("idle").unwrap(), HudStatus::Idle);
        assert_eq!(
            HudStatus::from_input("connecting").unwrap(),
            HudStatus::Connecting
        );
        assert_eq!(
            HudStatus::from_input("Listening").unwrap(),
            HudStatus::Listening
        );
        assert_eq!(
            HudStatus::from_input("recovering").unwrap(),
            HudStatus::Recovering
        );
        assert_eq!(
            HudStatus::from_input("processing").unwrap(),
            HudStatus::Processing
        );
        assert_eq!(
            HudStatus::from_input("inserted").unwrap(),
            HudStatus::Inserted
        );
        assert_eq!(
            HudStatus::from_input("copied_fallback").unwrap(),
            HudStatus::CopiedFallback
        );
        assert_eq!(
            HudStatus::from_input("copiedFallback").unwrap(),
            HudStatus::CopiedFallback
        );
        assert_eq!(HudStatus::from_input("error").unwrap(), HudStatus::Error);
        assert!(HudStatus::from_input("bogus").is_err());
    }
}
