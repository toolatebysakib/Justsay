use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use uuid::Uuid;

use crate::audio_vault::{compute_pcm16_rms_dbfs, read_wav_pcm16, AudioVault, VaultEntry, WavStreamWriter};
use crate::error::{KothaError, Result};
use crate::key_pool::{ApiKeyPool, KeyFailureKind};
use crate::protocol::{
    build_activity_end_message, build_activity_start_message, build_audio_chunk_message,
    build_audio_stream_end_message, build_live_ws_url, build_model_info_url, build_setup_message,
    ServerMessage, SessionSetupOptions, TranscriptAssembler, VadMode,
    GEMINI_TRANSCRIBE_LIVE_MODEL_ID, TARGET_CHUNK_BYTES, TARGET_SAMPLE_RATE_HZ,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyTestResult {
    pub slot: Option<usize>,
    pub ok: bool,
    pub model: String,
    pub latency_ms: Option<u64>,
    pub http_ok: bool,
    pub ws_setup_ok: bool,
    pub failure_kind: Option<KeyFailureKind>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LiveSessionEvent {
    Connecting {
        slot: usize,
        attempt: u32,
        reconnecting: bool,
    },
    Connected {
        slot: usize,
        reconnected: bool,
    },
    InterimTranscript {
        text: String,
        detected_language: Option<String>,
    },
    FinalTranscript {
        text: String,
        detected_language: Option<String>,
    },
    Recovering {
        reason: String,
        from_slot: usize,
        to_slot: usize,
    },
    Warning {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSessionOutcome {
    pub recording_id: String,
    pub wav_path: PathBuf,
    pub wav_filename: String,
    pub transcript: String,
    pub detected_language: Option<String>,
    pub duration_ms: u64,
    pub rms_dbfs: f32,
    pub api_key_slot: usize,
    pub session_recovered: bool,
    pub used_replay_fallback: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone)]
pub struct LiveSessionOptions {
    pub setup: SessionSetupOptions,
    /// Optional debug injection: simulate an unexpected socket drop after sending N audio bytes once.
    pub debug_drop_after_bytes: Option<usize>,
}

impl Default for LiveSessionOptions {
    fn default() -> Self {
        Self {
            setup: SessionSetupOptions::default(),
            debug_drop_after_bytes: None,
        }
    }
}

/// Verify an API key against BOTH the HTTP model metadata endpoint and a real
/// `gemini-transcribe-live-1` BidiGenerateContent WebSocket `setupComplete` handshake.
/// Supports both `AQ.*` and `AIza*` Google AI Studio keys identically.
pub async fn test_api_key(api_key: &str, slot: Option<usize>) -> KeyTestResult {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return KeyTestResult {
            slot,
            ok: false,
            model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
            latency_ms: None,
            http_ok: false,
            ws_setup_ok: false,
            failure_kind: Some(KeyFailureKind::InvalidAuth),
            message: "API key is empty.".to_string(),
        };
    }

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return KeyTestResult {
                slot,
                ok: false,
                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                latency_ms: None,
                http_ok: false,
                ws_setup_ok: false,
                failure_kind: Some(KeyFailureKind::Transient),
                message: format!("HTTP client error: {e}"),
            }
        }
    };

    let t0 = Instant::now();
    let model_url = build_model_info_url(trimmed);
    let resp = match client.get(&model_url).send().await {
        Ok(r) => r,
        Err(e) => {
            return KeyTestResult {
                slot,
                ok: false,
                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                latency_ms: None,
                http_ok: false,
                ws_setup_ok: false,
                failure_kind: Some(KeyFailureKind::Transient),
                message: format!("Network error reaching Gemini API: {e}"),
            };
        }
    };

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let kind = classify_http_status(status.as_u16(), &body_text);
        return KeyTestResult {
            slot,
            ok: false,
            model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
            latency_ms: None,
            http_ok: false,
            ws_setup_ok: false,
            failure_kind: Some(kind),
            message: format!("HTTP {}: {}", status.as_u16(), summarize_api_error(&body_text)),
        };
    }

    // Now verify real WebSocket setupComplete handshake with gemini-transcribe-live-1
    let ws_url = build_live_ws_url(trimmed);
    let ws_res = tokio::time::timeout(Duration::from_secs(10), connect_async(&ws_url)).await;
    let (mut ws, _) = match ws_res {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => {
            let msg = e.to_string();
            let kind = classify_error_text(&msg);
            return KeyTestResult {
                slot,
                ok: false,
                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                latency_ms: None,
                http_ok: true,
                ws_setup_ok: false,
                failure_kind: Some(kind),
                message: format!("WebSocket connect failed: {msg}"),
            };
        }
        Err(_) => {
            return KeyTestResult {
                slot,
                ok: false,
                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                latency_ms: None,
                http_ok: true,
                ws_setup_ok: false,
                failure_kind: Some(KeyFailureKind::Transient),
                message: "WebSocket connect timed out".to_string(),
            };
        }
    };

    let setup = build_setup_message(&SessionSetupOptions::default());
    let setup_json = serde_json::to_string(&setup).unwrap_or_default();
    if let Err(e) = ws.send(Message::Text(setup_json.into())).await {
        return KeyTestResult {
            slot,
            ok: false,
            model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
            latency_ms: None,
            http_ok: true,
            ws_setup_ok: false,
            failure_kind: Some(KeyFailureKind::Transient),
            message: format!("Failed to send setup message: {e}"),
        };
    }

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            let _ = ws.close(None).await;
            return KeyTestResult {
                slot,
                ok: false,
                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                latency_ms: None,
                http_ok: true,
                ws_setup_ok: false,
                failure_kind: Some(KeyFailureKind::Transient),
                message: "Timed out waiting for setupComplete".to_string(),
            };
        }
        match tokio::time::timeout(rem, ws.next()).await {
            Ok(Some(Ok(msg))) => {
                if let Some(txt) = ws_message_as_text(msg) {
                    if let Ok(parsed) = serde_json::from_str::<ServerMessage>(&txt) {
                        if let Some(err) = parsed.error {
                            let err_txt = err.message.unwrap_or_else(|| "API error".into());
                            let kind = classify_error_text(&err_txt);
                            let _ = ws.close(None).await;
                            return KeyTestResult {
                                slot,
                                ok: false,
                                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                                latency_ms: None,
                                http_ok: true,
                                ws_setup_ok: false,
                                failure_kind: Some(kind),
                                message: err_txt,
                            };
                        }
                        if parsed.setup_complete.is_some() {
                            let rtt = t0.elapsed().as_millis() as u64;
                            let _ = ws.close(None).await;
                            return KeyTestResult {
                                slot,
                                ok: true,
                                model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                                latency_ms: Some(rtt),
                                http_ok: true,
                                ws_setup_ok: true,
                                failure_kind: None,
                                message: format!("Verified ({rtt} ms RTT)"),
                            };
                        }
                    }
                }
            }
            Ok(Some(Err(e))) => {
                let msg = e.to_string();
                let kind = classify_error_text(&msg);
                return KeyTestResult {
                    slot,
                    ok: false,
                    model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                    latency_ms: None,
                    http_ok: true,
                    ws_setup_ok: false,
                    failure_kind: Some(kind),
                    message: format!("WebSocket error during setup: {msg}"),
                };
            }
            Ok(None) => {
                return KeyTestResult {
                    slot,
                    ok: false,
                    model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                    latency_ms: None,
                    http_ok: true,
                    ws_setup_ok: false,
                    failure_kind: Some(KeyFailureKind::Transient),
                    message: "WebSocket closed before setupComplete".to_string(),
                };
            }
            Err(_) => {
                let _ = ws.close(None).await;
                return KeyTestResult {
                    slot,
                    ok: false,
                    model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                    latency_ms: None,
                    http_ok: true,
                    ws_setup_ok: false,
                    failure_kind: Some(KeyFailureKind::Transient),
                    message: "Timed out waiting for setupComplete".to_string(),
                };
            }
        }
    }
}

enum SessionCmd {
    AudioPcm16(Vec<u8>),
    Finish {
        reply: oneshot::Sender<Result<LiveSessionOutcome>>,
        instant_direct: bool,
    },
    Cancel(oneshot::Sender<()>),
}

/// Handle to an active real-time streaming dictation session.
/// Immediately pre-buffers mic chunks prior to `setupComplete`, saves 16kHz PCM to the local Audio Vault,
/// transparently recovers from mid-session drops / key errors, and guarantees WAV fallback on silence/drop.
pub struct LiveSession {
    cmd_tx: mpsc::UnboundedSender<SessionCmd>,
}

impl LiveSession {
    pub fn start(
        key_pool: Arc<Mutex<ApiKeyPool>>,
        key_pool_path: Option<PathBuf>,
        vault: Arc<AudioVault>,
        options: LiveSessionOptions,
        event_tx: Option<mpsc::UnboundedSender<LiveSessionEvent>>,
    ) -> Result<Self> {
        // Quick sanity check that at least one key exists before spawning
        {
            let pool = key_pool.lock().map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
            if pool.configured_count() == 0 {
                return Err(KothaError::NoApiKeys);
            }
        }

        let recording_id = Uuid::new_v4().to_string();
        let (wav_filename, wav_path) = vault.allocate_recording_path(&recording_id);
        let wav_writer = WavStreamWriter::create(&wav_path)?;

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        tokio::spawn(async move {
            run_live_session_actor(
                recording_id,
                wav_filename,
                wav_path,
                wav_writer,
                key_pool,
                key_pool_path,
                options,
                cmd_rx,
                event_tx,
            )
            .await;
        });

        Ok(Self { cmd_tx })
    }

    pub fn push_pcm16le(&self, pcm16le: &[u8]) {
        if !pcm16le.is_empty() {
            let _ = self.cmd_tx.send(SessionCmd::AudioPcm16(pcm16le.to_vec()));
        }
    }

    pub fn push_samples_i16(&self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let _ = self.cmd_tx.send(SessionCmd::AudioPcm16(bytes));
    }

    pub async fn finish(self) -> Result<LiveSessionOutcome> {
        self.finish_with_mode(false).await
    }

    pub async fn finish_instant(self) -> Result<LiveSessionOutcome> {
        self.finish_with_mode(true).await
    }

    async fn finish_with_mode(self, instant_direct: bool) -> Result<LiveSessionOutcome> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::Finish {
                reply: tx,
                instant_direct,
            })
            .map_err(|_| KothaError::Protocol("Live session task stopped unexpectedly".into()))?;
        rx.await
            .map_err(|_| KothaError::Protocol("Live session finish channel closed".into()))?
    }

    pub async fn cancel(self) {
        let (tx, rx) = oneshot::channel();
        if self.cmd_tx.send(SessionCmd::Cancel(tx)).is_ok() {
            let _ = rx.await;
        }
    }
}

type WsStream = tokio_tungstenite::WebSocketStream<
    tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
>;

struct ActiveConn {
    ws: WsStream,
    slot: usize,
    setup_complete: bool,
    activity_started: bool,
    sent_cursor: usize,
    opened_at: Instant,
    resumption_handle: Option<String>,
    go_away_received: bool,
}

#[allow(clippy::too_many_arguments)]
async fn run_live_session_actor(
    recording_id: String,
    wav_filename: String,
    wav_path: PathBuf,
    mut wav_writer: WavStreamWriter,
    key_pool: Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<PathBuf>,
    mut options: LiveSessionOptions,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCmd>,
    event_tx: Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) {
    let session_start = Instant::now();
    let mut assembler = TranscriptAssembler::new(options.setup.mode);
    let mut pcm_buffer: Vec<u8> = Vec::with_capacity(TARGET_CHUNK_BYTES * 40);
    let mut finalized_pcm_cursor: usize = 0;
    let mut session_recovered = false;
    let mut used_replay_fallback = false;
    let mut tried_slots: HashSet<usize> = HashSet::new();
    let mut last_good_slot: usize = 1;
    let mut attempt: u32 = 0;
    let mut active_conn: Option<ActiveConn> = None;
    let mut last_resumption_handle: Option<String> = None;
    let mut finishing_reply: Option<oneshot::Sender<Result<LiveSessionOutcome>>> = None;
    let mut finish_instant_direct = false;
    let mut finalize_sent = false;
    let mut finalize_sent_at: Option<Instant> = None;
    let mut activity_end_seen_at: Option<Instant> = None;
    let mut last_final_after_end_at: Option<Instant> = None;
    let mut last_header_flush = Instant::now();
    let mut debug_drop_armed = options.debug_drop_after_bytes;

    // Initial connection attempt
    match open_connection_with_failover(
        &key_pool,
        key_pool_path.as_deref(),
        &options.setup,
        None,
        &mut tried_slots,
        &mut attempt,
        false,
        &event_tx,
    )
    .await
    {
        Ok(conn) => {
            last_good_slot = conn.slot;
            active_conn = Some(conn);
        }
        Err(e) => {
            emit_event(
                &event_tx,
                LiveSessionEvent::Warning {
                    message: format!("Initial WebSocket connection failed ({e}); recording locally for retry."),
                },
            );
        }
    }

    let mut tick = tokio::time::interval(Duration::from_millis(50));

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(SessionCmd::AudioPcm16(chunk)) => {
                        let _ = wav_writer.write_pcm16le(&chunk);
                        pcm_buffer.extend_from_slice(&chunk);
                        if last_header_flush.elapsed() >= Duration::from_secs(2) {
                            let _ = wav_writer.flush_header();
                            last_header_flush = Instant::now();
                        }
                    }
                    Some(SessionCmd::Finish { reply, instant_direct }) => {
                        finishing_reply = Some(reply);
                        finish_instant_direct = instant_direct;
                        if pcm_buffer.is_empty() {
                            break;
                        }
                        if let Some(conn) = active_conn.as_mut() {
                            if conn.setup_complete && !finalize_sent {
                                if options.setup.vad_mode == VadMode::Manual && !conn.activity_started {
                                    let start_msg = serde_json::to_string(&build_activity_start_message()).unwrap_or_default();
                                    if conn.ws.send(Message::Text(start_msg.into())).await.is_ok() {
                                        conn.activity_started = true;
                                    }
                                }
                                let mut flush_failed = false;
                                while conn.sent_cursor < pcm_buffer.len() {
                                    let end = (conn.sent_cursor + TARGET_CHUNK_BYTES).min(pcm_buffer.len());
                                    let slice = &pcm_buffer[conn.sent_cursor..end];
                                    let msg = serde_json::to_string(&build_audio_chunk_message(slice, TARGET_SAMPLE_RATE_HZ)).unwrap_or_default();
                                    if let Err(e) = conn.ws.send(Message::Text(msg.into())).await {
                                        let err_str = e.to_string();
                                        record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, classify_error_text(&err_str), err_str);
                                        flush_failed = true;
                                        break;
                                    }
                                    conn.sent_cursor = end;
                                }
                                if flush_failed {
                                    active_conn = None;
                                    break;
                                }
                                if options.setup.vad_mode == VadMode::Auto {
                                    let tail_silence = vec![0u8; TARGET_CHUNK_BYTES * 2];
                                    let tail_msg = serde_json::to_string(&build_audio_chunk_message(
                                        &tail_silence,
                                        TARGET_SAMPLE_RATE_HZ,
                                    ))
                                    .unwrap_or_default();
                                    let _ = conn.ws.send(Message::Text(tail_msg.into())).await;
                                }
                                let end_payload = match options.setup.vad_mode {
                                    VadMode::Manual => serde_json::to_string(&build_activity_end_message()),
                                    VadMode::Auto => serde_json::to_string(&build_audio_stream_end_message()),
                                }
                                .unwrap_or_default();
                                let _ = conn.ws.send(Message::Text(end_payload.into())).await;
                                finalize_sent = true;
                                finalize_sent_at = Some(Instant::now());
                            }
                        }
                    }
                    Some(SessionCmd::Cancel(reply)) => {
                        if let Some(mut c) = active_conn.take() {
                            let _ = c.ws.close(None).await;
                        }
                        let _ = wav_writer.finalize();
                        let _ = std::fs::remove_file(&wav_path);
                        let _ = reply.send(());
                        return;
                    }
                    None => {
                        // Sender dropped unexpectedly
                        break;
                    }
                }
            }

            ws_item = async {
                if let Some(conn) = active_conn.as_mut() {
                    conn.ws.next().await
                } else {
                    std::future::pending().await
                }
            } => {
                let mut need_reconnect: Option<(String, bool)> = None;
                match ws_item {
                    Some(Ok(msg)) => {
                        if let Some(txt) = ws_message_as_text(msg) {
                            if let Ok(parsed) = serde_json::from_str::<ServerMessage>(&txt) {
                                if let Some(err) = &parsed.error {
                                    let err_msg = err.message.clone().unwrap_or_else(|| "Server error".into());
                                    let kind = classify_error_text(&err_msg);
                                    if let Some(conn) = &active_conn {
                                        record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, kind, err_msg.clone());
                                    }
                                    need_reconnect = Some((err_msg, false));
                                } else {
                                    if parsed.setup_complete.is_some() {
                                        if let Some(conn) = active_conn.as_mut() {
                                            conn.setup_complete = true;
                                            let rtt = conn.opened_at.elapsed().as_millis() as u64;
                                            record_pool_success(&key_pool, key_pool_path.as_deref(), conn.slot, rtt);
                                            last_good_slot = conn.slot;
                                            emit_event(&event_tx, LiveSessionEvent::Connected {
                                                slot: conn.slot,
                                                reconnected: session_recovered,
                                            });
                                        }
                                    }

                                    if let Some(resump) = &parsed.session_resumption_update {
                                        if resump.resumable != Some(false) {
                                            if let Some(h) = &resump.new_handle {
                                                last_resumption_handle = Some(h.clone());
                                                if let Some(conn) = active_conn.as_mut() {
                                                    conn.resumption_handle = Some(h.clone());
                                                }
                                            }
                                        }
                                    }

                                    if parsed.go_away.is_some() {
                                        if let Some(conn) = active_conn.as_mut() {
                                            conn.go_away_received = true;
                                        }
                                        need_reconnect = Some(("Server requested graceful handoff (goAway)".into(), true));
                                    }

                                    let update = assembler.apply_server_message(&parsed);
                                    if !update.interim_text.is_empty() {
                                        emit_event(&event_tx, LiveSessionEvent::InterimTranscript {
                                            text: update.interim_text.clone(),
                                            detected_language: update.detected_language.clone(),
                                        });
                                    }
                                    if update.finalized_this_event {
                                        // Advance cursor safely up to what we've sent so far
                                        if let Some(conn) = &active_conn {
                                            finalized_pcm_cursor = conn.sent_cursor;
                                        }
                                        emit_event(&event_tx, LiveSessionEvent::FinalTranscript {
                                            text: update.full_final_text.clone(),
                                            detected_language: update.detected_language.clone(),
                                        });
                                    }
                                    if update.activity_end && activity_end_seen_at.is_none() {
                                        activity_end_seen_at = Some(Instant::now());
                                    }
                                    if finalize_sent && update.finalized_this_event {
                                        last_final_after_end_at = Some(Instant::now());
                                        if update.turn_complete || finish_instant_direct {
                                            break;
                                        }
                                    }
                                    if finalize_sent && update.turn_complete {
                                        if options.setup.vad_mode == VadMode::Manual
                                            || !assembler.full_final_text().trim().is_empty()
                                            || finish_instant_direct
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some(Err(e)) => {
                        let msg = e.to_string();
                        let kind = classify_error_text(&msg);
                        if let Some(conn) = &active_conn {
                            record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, kind, msg.clone());
                        }
                        need_reconnect = Some((format!("WebSocket error: {msg}"), false));
                    }
                    None => {
                        need_reconnect = Some(("WebSocket closed unexpectedly".into(), false));
                    }
                }

                if let Some((reason, allow_same_key_resume)) = need_reconnect {
                    if let Some(mut c) = active_conn.take() {
                        let _ = c.ws.close(None).await;
                    }
                    let from_slot = last_good_slot;
                    session_recovered = true;
                    finalize_sent = false;
                    finalize_sent_at = None;
                    activity_end_seen_at = None;
                    last_final_after_end_at = None;

                    let resume_handle = if allow_same_key_resume {
                        last_resumption_handle.clone()
                    } else {
                        // Failing over to a fresh session (possibly another key): preserve already-finalized prefix
                        assembler.snapshot_prefix_for_fresh_connection();
                        None
                    };

                    if allow_same_key_resume {
                        tried_slots.remove(&from_slot);
                    } else {
                        tried_slots.insert(from_slot);
                    }

                    match open_connection_with_failover(
                        &key_pool,
                        key_pool_path.as_deref(),
                        &options.setup,
                        resume_handle,
                        &mut tried_slots,
                        &mut attempt,
                        true,
                        &event_tx,
                    ).await {
                        Ok(mut new_conn) => {
                            // If resuming on the same key with a handle, resume from last sent cursor;
                            // if fresh connection, replay all unfinalized audio from `finalized_pcm_cursor`.
                            new_conn.sent_cursor = if allow_same_key_resume && last_resumption_handle.is_some() {
                                pcm_buffer.len()
                            } else {
                                finalized_pcm_cursor
                            };
                            last_good_slot = new_conn.slot;
                            emit_event(&event_tx, LiveSessionEvent::Recovering {
                                reason,
                                from_slot,
                                to_slot: new_conn.slot,
                            });
                            active_conn = Some(new_conn);
                        }
                        Err(err) => {
                            emit_event(&event_tx, LiveSessionEvent::Warning {
                                message: format!("Reconnect failed ({err}); continuing local WAV capture for final retry."),
                            });
                        }
                    }
                }
            }

            _ = tick.tick() => {
                // Flush pending audio chunks once setupComplete has arrived!
                if let Some(conn) = active_conn.as_mut() {
                    if conn.setup_complete {
                        if options.setup.vad_mode == VadMode::Manual && !conn.activity_started {
                            let start_msg = serde_json::to_string(&build_activity_start_message()).unwrap_or_default();
                            if conn.ws.send(Message::Text(start_msg.into())).await.is_ok() {
                                conn.activity_started = true;
                            }
                        }

                        // Drain pending PCM chunks (up to 6 chunks per 50ms tick for fast smooth replay without flooding)
                        let mut chunks_sent = 0;
                        let mut trigger_debug_drop_slot: Option<usize> = None;
                        while conn.sent_cursor < pcm_buffer.len() && chunks_sent < 6 {
                            let remaining = pcm_buffer.len() - conn.sent_cursor;
                            // Wait until a full 100ms chunk is ready unless finishing
                            if remaining < TARGET_CHUNK_BYTES && finishing_reply.is_none() {
                                break;
                            }
                            let end = (conn.sent_cursor + TARGET_CHUNK_BYTES).min(pcm_buffer.len());
                            let slice = &pcm_buffer[conn.sent_cursor..end];
                            let msg = serde_json::to_string(&build_audio_chunk_message(slice, TARGET_SAMPLE_RATE_HZ)).unwrap_or_default();
                            if let Err(e) = conn.ws.send(Message::Text(msg.into())).await {
                                let err_str = e.to_string();
                                record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, classify_error_text(&err_str), err_str);
                                active_conn = None;
                                break;
                            }
                            conn.sent_cursor = end;
                            chunks_sent += 1;

                            if let Some(drop_at) = debug_drop_armed {
                                if conn.sent_cursor >= drop_at {
                                    debug_drop_armed = None;
                                    options.debug_drop_after_bytes = None;
                                    trigger_debug_drop_slot = Some(conn.slot);
                                    break;
                                }
                            }
                        }

                        if let Some(dropped_slot) = trigger_debug_drop_slot {
                            if let Some(mut old_conn) = active_conn.take() {
                                let _ = old_conn.ws.close(None).await;
                            }
                            session_recovered = true;
                            assembler.snapshot_prefix_for_fresh_connection();
                            tried_slots.insert(dropped_slot);
                            if let Ok(mut new_conn) = open_connection_with_failover(
                                &key_pool,
                                key_pool_path.as_deref(),
                                &options.setup,
                                None,
                                &mut tried_slots,
                                &mut attempt,
                                true,
                                &event_tx,
                            ).await {
                                new_conn.sent_cursor = finalized_pcm_cursor;
                                last_good_slot = new_conn.slot;
                                emit_event(&event_tx, LiveSessionEvent::Recovering {
                                    reason: "Simulated mid-session connection drop".into(),
                                    from_slot: dropped_slot,
                                    to_slot: new_conn.slot,
                                });
                                active_conn = Some(new_conn);
                            }
                        }

                        // If Finish was requested and all buffered PCM has been sent, emit activityEnd / audioStreamEnd once
                        if finishing_reply.is_some() && !finalize_sent {
                            if let Some(conn_after) = active_conn.as_mut() {
                                if conn_after.setup_complete && conn_after.sent_cursor >= pcm_buffer.len() {
                                    if options.setup.vad_mode == VadMode::Auto {
                                        // Give Auto VAD ~200ms of quiet tail before audioStreamEnd so final words commit cleanly
                                        let tail_silence = vec![0u8; TARGET_CHUNK_BYTES * 2];
                                        let tail_msg = serde_json::to_string(&build_audio_chunk_message(
                                            &tail_silence,
                                            TARGET_SAMPLE_RATE_HZ,
                                        ))
                                        .unwrap_or_default();
                                        let _ = conn_after.ws.send(Message::Text(tail_msg.into())).await;
                                    }
                                    let end_payload = match options.setup.vad_mode {
                                        VadMode::Manual => serde_json::to_string(&build_activity_end_message()),
                                        VadMode::Auto => serde_json::to_string(&build_audio_stream_end_message()),
                                    }
                                    .unwrap_or_default();
                                    let _ = conn_after.ws.send(Message::Text(end_payload.into())).await;
                                    finalize_sent = true;
                                    finalize_sent_at = Some(Instant::now());
                                }
                            }
                        }
                    }
                } else if finishing_reply.is_some() {
                    // Connection died before finishing; exit loop to trigger full WAV replay fallback
                    break;
                }

                // Finalize timeout guards (fast drain + instant_direct + adaptive safety cap)
                if let Some(sent_at) = finalize_sent_at {
                    if finish_instant_direct
                        && !assembler.display_text().trim().is_empty()
                        && sent_at.elapsed() >= Duration::from_millis(120)
                    {
                        break;
                    }
                    if let Some(final_at) = last_final_after_end_at {
                        let drain_ms = match options.setup.vad_mode {
                            VadMode::Manual => 100,
                            VadMode::Auto => 180,
                        };
                        if final_at.elapsed() >= Duration::from_millis(drain_ms) {
                            break;
                        }
                    }
                    if sent_at.elapsed() >= Duration::from_millis(1200)
                        && !assembler.full_final_text().trim().is_empty()
                        && assembler.interim_text().trim().is_empty()
                        && activity_end_seen_at.is_some()
                    {
                        break;
                    }
                    let rms_so_far = compute_pcm16_rms_dbfs(&pcm_buffer);
                    if let Some(end_seen) = activity_end_seen_at {
                        if end_seen.elapsed() >= Duration::from_millis(1800) && rms_so_far < -46.0 {
                            break;
                        }
                    }
                    let has_any_text = !assembler.full_final_text().trim().is_empty()
                        || !assembler.interim_text().trim().is_empty();
                    let cap_ms = if has_any_text { 4500 } else { 8000 };
                    if sent_at.elapsed() >= Duration::from_millis(cap_ms) {
                        break;
                    }
                }
            }
        }
    }

    if let Some(mut c) = active_conn.take() {
        let _ = c.ws.close(None).await;
    }

    let (duration_ms, rms_dbfs) = wav_writer.finalize().unwrap_or_else(|_| {
        let dur = (pcm_buffer.len() as u64 * 1000) / (TARGET_SAMPLE_RATE_HZ as u64 * 2);
        (dur, compute_pcm16_rms_dbfs(&pcm_buffer))
    });

    let mut final_text = if finish_instant_direct && !assembler.interim_text().trim().is_empty() {
        assembler.display_text()
    } else {
        assembler.full_final_text()
    };
    let mut detected_language = assembler.detected_language().map(|s| s.to_string());

    // Final Safety Net (Fixes 10% dropout on long 2-3 minute speech!):
    // If audible speech was recorded (RMS > -46 dBFS, >= 350ms) and streaming returned empty
    // (or active_conn dropped mid-session without recovering), automatically replay the saved
    // local PCM through the next healthy key in the 5-key pool!
    if final_text.trim().is_empty() && duration_ms >= 350 && rms_dbfs > -46.0 {
        emit_event(
            &event_tx,
            LiveSessionEvent::Recovering {
                reason: "Replaying locally stored audio through healthy Gemini key".into(),
                from_slot: last_good_slot,
                to_slot: last_good_slot,
            },
        );
        let mut fallback_tried = tried_slots.clone();
        // Allow retrying even earlier keys if all 5 were touched over a long session
        if fallback_tried.len() >= 5 {
            fallback_tried.clear();
        }
        if let Ok(replay) = transcribe_pcm16_with_failover(
            &key_pool,
            key_pool_path.as_deref(),
            &pcm_buffer,
            &options.setup,
            &fallback_tried,
            &event_tx,
        )
        .await
        {
            if !replay.transcript.trim().is_empty() {
                final_text = replay.transcript;
                if replay.detected_language.is_some() {
                    detected_language = replay.detected_language;
                }
                last_good_slot = replay.api_key_slot;
                session_recovered = true;
                used_replay_fallback = true;
            }
        }
    } else if final_text.trim().is_empty() && !assembler.interim_text().trim().is_empty() {
        // Fallback to last non-empty interim only if final failed and replay wasn't triggered
        final_text = assembler.interim_text().trim().to_string();
    }

    let outcome = LiveSessionOutcome {
        recording_id,
        wav_path,
        wav_filename,
        transcript: final_text,
        detected_language,
        duration_ms,
        rms_dbfs,
        api_key_slot: last_good_slot,
        session_recovered,
        used_replay_fallback,
        latency_ms: session_start.elapsed().as_millis() as u64,
    };

    if let Some(reply) = finishing_reply {
        let _ = reply.send(Ok(outcome));
    }
}

#[derive(Debug, Clone)]
pub struct ReplayResult {
    pub transcript: String,
    pub detected_language: Option<String>,
    pub api_key_slot: usize,
    pub latency_ms: u64,
}

/// Re-transcribe a locally saved WAV file in the Audio Vault via `gemini-transcribe-live-1`
/// with automatic 5-key failover.
pub async fn transcribe_saved_wav(
    key_pool: Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<PathBuf>,
    wav_path: &Path,
    setup: &SessionSetupOptions,
    event_tx: Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> Result<ReplayResult> {
    let (_rate, pcm) = read_wav_pcm16(wav_path)?;
    transcribe_pcm16_with_failover(
        &key_pool,
        key_pool_path.as_deref(),
        &pcm,
        setup,
        &HashSet::new(),
        &event_tx,
    )
    .await
}

/// Maximum audio duration streamed over a single replay WebSocket connection (45 seconds).
/// Splitting longer recordings (e.g. 6-minute WhatsApp voice notes) guarantees Gemini Live
/// never hits mid-stream close / "Sending after closing is not allowed" errors.
const MAX_REPLAY_SEGMENT_BYTES: usize = 45 * (TARGET_SAMPLE_RATE_HZ as usize) * 2; // 1,440,000 bytes
const MIN_REPLAY_SEGMENT_BYTES: usize = 30 * (TARGET_SAMPLE_RATE_HZ as usize) * 2; // 960,000 bytes

/// Splits a 16kHz mono PCM16LE buffer into <=45s segments snapped to the quietest 100ms window
/// in the tail of each segment so words are never clipped mid-syllable.
pub fn split_pcm16_into_segments(pcm16le: &[u8]) -> Vec<&[u8]> {
    if pcm16le.len() <= MAX_REPLAY_SEGMENT_BYTES {
        return vec![pcm16le];
    }

    let mut segments = Vec::new();
    let mut start = 0usize;
    let align = |n: usize| (n / 2) * 2;

    while start < pcm16le.len() {
        let remaining = pcm16le.len() - start;
        if remaining <= MAX_REPLAY_SEGMENT_BYTES {
            segments.push(&pcm16le[start..]);
            break;
        }

        let search_lo = align(start + MIN_REPLAY_SEGMENT_BYTES);
        let search_hi = align(start + MAX_REPLAY_SEGMENT_BYTES);
        let mut best_split = search_hi;
        let mut best_rms = f32::MAX;

        let mut pos = search_lo;
        while pos + TARGET_CHUNK_BYTES <= search_hi {
            let rms = compute_pcm16_rms_dbfs(&pcm16le[pos..pos + TARGET_CHUNK_BYTES]);
            if rms < best_rms {
                best_rms = rms;
                best_split = align(pos + TARGET_CHUNK_BYTES / 2);
            }
            pos += TARGET_CHUNK_BYTES;
        }

        if best_split <= start {
            best_split = search_hi;
        }
        segments.push(&pcm16le[start..best_split]);
        start = best_split;
    }

    segments
}

/// Stream a complete 16kHz PCM16LE mono buffer to `gemini-transcribe-live-1` with automatic
/// segmentation for long audio (>45s), 5-key failover, and clean finalization.
pub async fn transcribe_pcm16_with_failover(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    pcm16le: &[u8],
    setup: &SessionSetupOptions,
    initial_excluded: &HashSet<usize>,
    event_tx: &Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> Result<ReplayResult> {
    let segments = split_pcm16_into_segments(pcm16le);
    let mut combined_parts: Vec<String> = Vec::with_capacity(segments.len());
    let mut detected_lang: Option<String> = None;
    let mut last_slot: usize = 1;
    let mut total_latency_ms: u64 = 0;

    for (seg_idx, segment) in segments.iter().enumerate() {
        let mut tried = initial_excluded.clone();
        let mut last_err: Option<KothaError> = None;
        let mut seg_ok = false;

        for attempt_idx in 0..5 {
            let (slot, api_key) = {
                let mut pool = key_pool
                    .lock()
                    .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
                match pool.select_next(&tried, Utc::now()) {
                    Ok(pair) => pair,
                    Err(e) => {
                        if attempt_idx == 0 {
                            return Err(e);
                        }
                        break;
                    }
                }
            };
            tried.insert(slot);

            emit_event(
                event_tx,
                LiveSessionEvent::Connecting {
                    slot,
                    attempt: (attempt_idx + 1) as u32,
                    reconnecting: attempt_idx > 0 || seg_idx > 0,
                },
            );

            match transcribe_pcm16_single_key(slot, &api_key, segment, setup, event_tx).await {
                Ok((transcript, lang, latency_ms)) => {
                    record_pool_success(key_pool, key_pool_path, slot, latency_ms);
                    let trimmed = transcript.trim().to_string();
                    if !trimmed.is_empty() {
                        combined_parts.push(trimmed);
                    }
                    if detected_lang.is_none() && lang.is_some() {
                        detected_lang = lang;
                    }
                    last_slot = slot;
                    total_latency_ms += latency_ms;
                    seg_ok = true;
                    break;
                }
                Err((kind, err)) => {
                    // Only penalize key health for real auth/quota errors, never transient WS closes
                    if kind != KeyFailureKind::Transient {
                        record_pool_failure(key_pool, key_pool_path, slot, kind, err.to_string());
                    }
                    last_err = Some(err);
                }
            }
        }

        if !seg_ok {
            if !combined_parts.is_empty() {
                emit_event(
                    event_tx,
                    LiveSessionEvent::Warning {
                        message: format!(
                            "Segment {} of {} failed; keeping partial transcript.",
                            seg_idx + 1,
                            segments.len()
                        ),
                    },
                );
                break;
            }
            return Err(last_err.unwrap_or_else(|| KothaError::AllKeysExhausted("No usable API keys".into())));
        }
    }

    Ok(ReplayResult {
        transcript: combined_parts.join(" "),
        detected_language: detected_lang,
        api_key_slot: last_slot,
        latency_ms: total_latency_ms,
    })
}

async fn transcribe_pcm16_single_key(
    slot: usize,
    api_key: &str,
    pcm16le: &[u8],
    setup: &SessionSetupOptions,
    event_tx: &Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> std::result::Result<(String, Option<String>, u64), (KeyFailureKind, KothaError)> {
    let t0 = Instant::now();
    let ws_url = build_live_ws_url(api_key);
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(10), connect_async(&ws_url))
        .await
        .map_err(|_| (KeyFailureKind::Transient, KothaError::Timeout("WebSocket connect".into())))?
        .map_err(|e| {
            let msg = e.to_string();
            (classify_error_text(&msg), KothaError::WebSocket(msg))
        })?;

    let setup_msg = serde_json::to_string(&build_setup_message(setup))
        .map_err(|e| (KeyFailureKind::Transient, KothaError::Json(e)))?;
    ws.send(Message::Text(setup_msg.into()))
        .await
        .map_err(|e| (KeyFailureKind::Transient, KothaError::WebSocket(e.to_string())))?;

    // Wait for setupComplete (Pitfall #1)
    let setup_deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let rem = setup_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err((KeyFailureKind::Transient, KothaError::Timeout("setupComplete".into())));
        }
        match tokio::time::timeout(rem, ws.next()).await {
            Ok(Some(Ok(msg))) => {
                if let Some(txt) = ws_message_as_text(msg) {
                    if let Ok(parsed) = serde_json::from_str::<ServerMessage>(&txt) {
                        if let Some(err) = parsed.error {
                            let m = err.message.unwrap_or_else(|| "API error".into());
                            return Err((classify_error_text(&m), KothaError::Protocol(m)));
                        }
                        if parsed.setup_complete.is_some() {
                            break;
                        }
                    }
                }
            }
            Ok(Some(Err(e))) => {
                let m = e.to_string();
                return Err((classify_error_text(&m), KothaError::WebSocket(m)));
            }
            Ok(None) => {
                return Err((KeyFailureKind::Transient, KothaError::WebSocket("Closed before setupComplete".into())));
            }
            Err(_) => {
                return Err((KeyFailureKind::Transient, KothaError::Timeout("setupComplete".into())));
            }
        }
    }

    emit_event(
        event_tx,
        LiveSessionEvent::Connected {
            slot,
            reconnected: false,
        },
    );

    if setup.vad_mode == VadMode::Manual {
        let start = serde_json::to_string(&build_activity_start_message()).unwrap_or_default();
        ws.send(Message::Text(start.into()))
            .await
            .map_err(|e| (KeyFailureKind::Transient, KothaError::WebSocket(e.to_string())))?;
    }

    let mut assembler = TranscriptAssembler::new(setup.mode);

    // Stream 100ms chunks paced smoothly; stop immediately if server closes early
    let mut server_closed = false;
    for chunk in pcm16le.chunks(TARGET_CHUNK_BYTES) {
        if server_closed {
            break;
        }
        let msg = serde_json::to_string(&build_audio_chunk_message(chunk, TARGET_SAMPLE_RATE_HZ))
            .unwrap_or_default();
        if let Err(e) = ws.send(Message::Text(msg.into())).await {
            let err_str = e.to_string();
            if err_str.to_lowercase().contains("closing")
                || err_str.to_lowercase().contains("closed")
                || !assembler.full_final_text().is_empty()
            {
                server_closed = true;
                break;
            }
            return Err((classify_error_text(&err_str), KothaError::WebSocket(err_str)));
        }

        // Drain any inbound server updates non-blockingly between chunks
        while let Ok(item) =
            tokio::time::timeout(Duration::from_millis(12), ws.next()).await
        {
            match item {
                Some(Ok(Message::Close(_))) | None => {
                    server_closed = true;
                    break;
                }
                Some(Ok(in_msg)) => {
                    if let Some(txt) = ws_message_as_text(in_msg) {
                        if let Ok(parsed) = serde_json::from_str::<ServerMessage>(&txt) {
                            if let Some(err) = &parsed.error {
                                let m = err.message.clone().unwrap_or_else(|| "API error".into());
                                return Err((classify_error_text(&m), KothaError::Protocol(m)));
                            }
                            let u = assembler.apply_server_message(&parsed);
                            if !u.interim_text.is_empty() {
                                emit_event(
                                    event_tx,
                                    LiveSessionEvent::InterimTranscript {
                                        text: u.interim_text,
                                        detected_language: u.detected_language.clone(),
                                    },
                                );
                            }
                            if u.finalized_this_event {
                                emit_event(
                                    event_tx,
                                    LiveSessionEvent::FinalTranscript {
                                        text: u.full_final_text,
                                        detected_language: u.detected_language,
                                    },
                                );
                            }
                        }
                    }
                }
                Some(Err(_)) => {
                    server_closed = true;
                    break;
                }
            }
        }
    }

    if !server_closed {
        let end_msg = match setup.vad_mode {
            VadMode::Manual => serde_json::to_string(&build_activity_end_message()),
            VadMode::Auto => serde_json::to_string(&build_audio_stream_end_message()),
        }
        .unwrap_or_default();
        if let Err(e) = ws.send(Message::Text(end_msg.into())).await {
            let err_str = e.to_string();
            if !err_str.to_lowercase().contains("closing")
                && !err_str.to_lowercase().contains("closed")
                && assembler.full_final_text().is_empty()
            {
                return Err((classify_error_text(&err_str), KothaError::WebSocket(err_str)));
            }
        }
    }

    let rms = compute_pcm16_rms_dbfs(pcm16le);
    let wait_deadline = Instant::now() + Duration::from_secs(10);
    let mut activity_end_at: Option<Instant> = None;

    loop {
        let rem = wait_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            break;
        }
        let step = rem.min(Duration::from_millis(250));
        match tokio::time::timeout(step, ws.next()).await {
            Ok(Some(Ok(msg))) => {
                if let Some(txt) = ws_message_as_text(msg) {
                    if let Ok(parsed) = serde_json::from_str::<ServerMessage>(&txt) {
                        if let Some(err) = &parsed.error {
                            let m = err.message.clone().unwrap_or_else(|| "API error".into());
                            return Err((classify_error_text(&m), KothaError::Protocol(m)));
                        }
                        let u = assembler.apply_server_message(&parsed);
                        if !u.interim_text.is_empty() {
                            emit_event(
                                event_tx,
                                LiveSessionEvent::InterimTranscript {
                                    text: u.interim_text,
                                    detected_language: u.detected_language.clone(),
                                },
                            );
                        }
                        if u.finalized_this_event {
                            emit_event(
                                event_tx,
                                LiveSessionEvent::FinalTranscript {
                                    text: u.full_final_text,
                                    detected_language: u.detected_language,
                                },
                            );
                            break;
                        }
                        if u.activity_end && activity_end_at.is_none() {
                            activity_end_at = Some(Instant::now());
                        }
                        if u.turn_complete {
                            break;
                        }
                    }
                }
            }
            Ok(Some(Err(e))) => {
                if !assembler.full_final_text().is_empty() {
                    break;
                }
                let m = e.to_string();
                return Err((classify_error_text(&m), KothaError::WebSocket(m)));
            }
            Ok(None) => break,
            Err(_) => {
                if let Some(ae) = activity_end_at {
                    if ae.elapsed() >= Duration::from_millis(1800) && rms < -46.0 {
                        break;
                    }
                }
            }
        }
    }

    let _ = ws.close(None).await;
    let final_text = assembler.full_final_text();
    let lang = assembler.detected_language().map(|s| s.to_string());
    Ok((final_text, lang, t0.elapsed().as_millis() as u64))
}

#[allow(clippy::too_many_arguments)]
async fn open_connection_with_failover(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    base_setup: &SessionSetupOptions,
    resumption_handle: Option<String>,
    tried_slots: &mut HashSet<usize>,
    attempt: &mut u32,
    reconnecting: bool,
    event_tx: &Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> Result<ActiveConn> {
    let mut last_err: Option<KothaError> = None;

    for _ in 0..5 {
        let (slot, key) = {
            let mut pool = key_pool
                .lock()
                .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
            match pool.select_next(tried_slots, Utc::now()) {
                Ok(pair) => pair,
                Err(e) => {
                    return Err(last_err.unwrap_or(e));
                }
            }
        };
        tried_slots.insert(slot);
        *attempt += 1;

        emit_event(
            event_tx,
            LiveSessionEvent::Connecting {
                slot,
                attempt: *attempt,
                reconnecting,
            },
        );

        let opened_at = Instant::now();
        let ws_url = build_live_ws_url(&key);
        match tokio::time::timeout(Duration::from_secs(8), connect_async(&ws_url)).await {
            Ok(Ok((mut ws, _))) => {
                let mut opts = base_setup.clone();
                opts.resumption_handle = resumption_handle.clone();
                let setup_json = serde_json::to_string(&build_setup_message(&opts))?;
                if let Err(e) = ws.send(Message::Text(setup_json.into())).await {
                    let msg = e.to_string();
                    record_pool_failure(key_pool, key_pool_path, slot, classify_error_text(&msg), msg.clone());
                    last_err = Some(KothaError::WebSocket(msg));
                    continue;
                }

                return Ok(ActiveConn {
                    ws,
                    slot,
                    setup_complete: false,
                    activity_started: false,
                    sent_cursor: 0,
                    opened_at,
                    resumption_handle,
                    go_away_received: false,
                });
            }
            Ok(Err(e)) => {
                let msg = e.to_string();
                record_pool_failure(key_pool, key_pool_path, slot, classify_error_text(&msg), msg.clone());
                last_err = Some(KothaError::WebSocket(msg));
            }
            Err(_) => {
                record_pool_failure(
                    key_pool,
                    key_pool_path,
                    slot,
                    KeyFailureKind::Transient,
                    "Connection timed out".into(),
                );
                last_err = Some(KothaError::Timeout("WebSocket connect".into()));
            }
        }
    }

    Err(last_err.unwrap_or_else(|| KothaError::AllKeysExhausted("All keys failed".into())))
}

pub fn update_vault_entry_transcript(
    vault: &AudioVault,
    entry: &mut VaultEntry,
    new_transcript: String,
    detected_language: Option<String>,
    api_key_slot: usize,
) -> Result<()> {
    entry.word_count = new_transcript.split_whitespace().count();
    entry.transcript = new_transcript;
    if detected_language.is_some() {
        entry.detected_language = detected_language;
    }
    entry.api_key_slot = Some(api_key_slot);
    entry.session_recovered = true;
    vault.upsert_entry(entry.clone())
}

fn record_pool_success(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    slot: usize,
    latency_ms: u64,
) {
    if let Ok(mut pool) = key_pool.lock() {
        pool.record_success(slot, latency_ms, Utc::now());
        if let Some(p) = key_pool_path {
            let _ = pool.save_to_file(p);
        }
    }
}

fn record_pool_failure(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    slot: usize,
    kind: KeyFailureKind,
    reason: String,
) {
    if let Ok(mut pool) = key_pool.lock() {
        pool.record_failure(slot, kind, reason, Utc::now());
        if let Some(p) = key_pool_path {
            let _ = pool.save_to_file(p);
        }
    }
}

fn emit_event(tx: &Option<mpsc::UnboundedSender<LiveSessionEvent>>, ev: LiveSessionEvent) {
    if let Some(sender) = tx {
        let _ = sender.send(ev);
    }
}

fn ws_message_as_text(msg: Message) -> Option<String> {
    match msg {
        Message::Text(t) => Some(t.to_string()),
        Message::Binary(b) => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    }
}

fn classify_http_status(code: u16, body: &str) -> KeyFailureKind {
    match code {
        401 | 403 => KeyFailureKind::InvalidAuth,
        400 if body.contains("API_KEY_INVALID") || body.contains("API key not valid") => {
            KeyFailureKind::InvalidAuth
        }
        429 => KeyFailureKind::RateLimited,
        _ => KeyFailureKind::Transient,
    }
}

fn classify_error_text(text: &str) -> KeyFailureKind {
    let lower = text.to_lowercase();
    if lower.contains("403")
        || lower.contains("401")
        || lower.contains("api_key_invalid")
        || lower.contains("api key not valid")
        || lower.contains("permission_denied")
        || lower.contains("unauthenticated")
    {
        KeyFailureKind::InvalidAuth
    } else if lower.contains("429")
        || lower.contains("resource_exhausted")
        || lower.contains("quota")
        || lower.contains("rate limit")
    {
        KeyFailureKind::RateLimited
    } else {
        KeyFailureKind::Transient
    }
}

fn summarize_api_error(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
            return msg.to_string();
        }
    }
    body.chars().take(180).collect()
}

/// Free-tier fast translation fallback models ordered by quality & latency.
const TRANSLATE_FALLBACK_MODELS: &[&str] = &[
    "gemini-2.5-flash",
    "gemini-2.0-flash",
    "gemini-2.0-flash-lite",
];

/// Translates transcribed multilingual speech (Bangla, Hindi, Urdu, English, mixed)
/// into the user's chosen target language using free-tier Gemini Flash REST with
/// automatic model fallback and 5-key failover.
pub async fn translate_text_with_failover(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    text: &str,
    target_language: &str,
) -> Result<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let target = target_language.trim();
    let target = if target.is_empty() { "English" } else { target };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| KothaError::Protocol(format!("HTTP client error: {e}")))?;

    let prompt = format!(
        "Translate the following spoken text into {target}. \
It may mix Bangla, English, Hindi, Urdu, or other languages. \
Preserve meaning and natural tone. Output ONLY the final translated text with no quotes, explanations, or markdown.\n\n{trimmed}"
    );

    let payload = serde_json::json!({
        "contents": [{
            "parts": [{ "text": prompt }]
        }],
        "generationConfig": {
            "temperature": 0.1,
        }
    });

    let mut tried = HashSet::new();
    let mut last_err: Option<KothaError> = None;

    for _ in 0..5 {
        let (slot, api_key) = {
            let mut pool = key_pool
                .lock()
                .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
            match pool.select_next(&tried, Utc::now()) {
                Ok(pair) => pair,
                Err(e) => {
                    if last_err.is_none() {
                        last_err = Some(e);
                    }
                    break;
                }
            }
        };
        tried.insert(slot);

        let mut auth_failed = false;
        for model in TRANSLATE_FALLBACK_MODELS {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={}",
                urlencoding::encode(api_key.trim())
            );
            let t0 = Instant::now();
            match client.post(&url).json(&payload).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    if status.is_success() {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
                            let translated = json
                                .pointer("/candidates/0/content/parts")
                                .and_then(|p| p.as_array())
                                .map(|parts| {
                                    parts
                                        .iter()
                                        .filter(|p| !p.get("thought").and_then(|t| t.as_bool()).unwrap_or(false))
                                        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                        .collect::<Vec<_>>()
                                        .join("")
                                })
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            if !translated.is_empty() {
                                record_pool_success(key_pool, key_pool_path, slot, t0.elapsed().as_millis() as u64);
                                return Ok(translated);
                            }
                        }
                    } else {
                        let kind = classify_http_status(status.as_u16(), &body);
                        let msg = summarize_api_error(&body);
                        if kind == KeyFailureKind::InvalidAuth {
                            record_pool_failure(key_pool, key_pool_path, slot, kind, msg.clone());
                            last_err = Some(KothaError::Protocol(msg));
                            auth_failed = true;
                            break;
                        }
                        if kind == KeyFailureKind::RateLimited {
                            last_err = Some(KothaError::Protocol(msg));
                            continue;
                        }
                        last_err = Some(KothaError::Protocol(format!("HTTP {}: {msg}", status.as_u16())));
                    }
                }
                Err(e) => {
                    last_err = Some(KothaError::Protocol(e.to_string()));
                }
            }
        }

        if auth_failed {
            continue;
        }
    }

    Err(last_err.unwrap_or_else(|| KothaError::Protocol("Translation failed across all fallback models.".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_pcm16_segments_handles_6_minute_audio() {
        // 6 minutes of 16kHz mono PCM16LE = 11,520,000 bytes
        let total = 360 * TARGET_SAMPLE_RATE_HZ as usize * 2;
        let pcm = vec![0u8; total];
        let segs = split_pcm16_into_segments(&pcm);
        assert!(segs.len() >= 8, "6m audio should split into >=8 safe <=45s segments");
        let sum: usize = segs.iter().map(|s| s.len()).sum();
        assert_eq!(sum, total, "segments must preserve every audio byte");
        for s in &segs {
            assert!(s.len() <= MAX_REPLAY_SEGMENT_BYTES);
            assert_eq!(s.len() % 2, 0, "segments must stay PCM16 sample-aligned");
        }
    }
}

