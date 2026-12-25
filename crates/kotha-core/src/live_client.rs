use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{protocol::CloseFrame, Error as WsError, Message},
};
use uuid::Uuid;

use crate::final_pass::{self, covers, transcribe_recording, FinalTranscript};
use crate::audio_vault::{compute_pcm16_rms_dbfs, read_wav_pcm16, AudioVault, VaultEntry, WavStreamWriter};
use crate::error::{KothaError, Result};
use crate::key_pool::{ApiKeyPool, KeyFailureKind};
use crate::protocol::{
    build_activity_end_message, build_activity_start_message, build_audio_chunk_message,
    build_audio_stream_end_message, build_live_ws_url, build_model_info_url, build_setup_message,
    join_segments, ServerMessage, SessionSetupOptions, TranscriptAssembler, TranscriptUpdate, VadMode,
    GEMINI_TRANSCRIBE_LIVE_MODEL_ID, TARGET_CHUNK_BYTES, TARGET_SAMPLE_RATE_HZ,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long Gemini may take to answer the setup message before the connection counts as dead.
const SETUP_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(8)
};
/// A send only blocks this long when the network is gone but the socket has not noticed yet.
const SEND_TIMEOUT: Duration = Duration::from_secs(5);
/// After the user stops speaking: wait this long for a pending reconnect, then replay instead.
const FINISH_RECONNECT_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(700)
} else {
    Duration::from_secs(6)
};
/// Upper bound from "stop" to the end-of-audio message, whatever the connection is doing.
const FINISH_FLUSH_LIMIT: Duration = if cfg!(test) {
    Duration::from_millis(1500)
} else {
    Duration::from_secs(12)
};
/// Shortest audio worth sending again after a failure.
const MIN_REPLAY_MS: u64 = 350;
/// Connections that opened and then died without producing any text. After this many in a row the
/// recording continues offline and is sent once at the end, instead of streaming the same audio
/// again and again on the user's quota.
const MAX_WASTED_CONNECTIONS: u32 = 5;
/// After the first late segment, how long to wait for the next one that is known to be missing.
const MORE_SEGMENTS_WAIT: Duration = Duration::from_millis(1500);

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

/// Why speech could not be turned into text, for a message the user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureReason {
    KeyRejected,
    LimitReached,
    NoConnection,
}

impl FailureReason {
    fn from_error(error: &KothaError) -> Self {
        match (error, classify_error_text(&error.to_string())) {
            (KothaError::NoApiKeys, _) | (_, KeyFailureKind::InvalidAuth) => Self::KeyRejected,
            (_, KeyFailureKind::RateLimited) => Self::LimitReached,
            _ => Self::NoConnection,
        }
    }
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
    /// Speech was recorded, but some of it could not be transcribed. The audio is saved.
    pub incomplete: bool,
    /// Set together with `incomplete` when the cause is known.
    pub failure: Option<FailureReason>,
    /// The text comes from the final pass over the complete recording.
    pub final_pass: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone)]
pub struct LiveSessionOptions {
    pub setup: SessionSetupOptions,
    /// Optional debug injection: simulate an unexpected socket drop after sending N audio bytes once.
    pub debug_drop_after_bytes: Option<usize>,
    /// Transcribe the complete recording once more at the end with the more accurate file model.
    /// The live text is used when that fails.
    pub final_pass: bool,
}

impl Default for LiveSessionOptions {
    fn default() -> Self {
        Self {
            setup: SessionSetupOptions::default(),
            debug_drop_after_bytes: None,
            final_pass: false,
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
                // The request URL carries the API key; never put it in a message.
                message: format!("Could not reach Google: {}", e.without_url()),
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
    let ws_url = live_ws_url(trimmed);
    let ws_res = tokio::time::timeout(Duration::from_secs(10), connect_async(&ws_url)).await;
    let (mut ws, _) = match ws_res {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => {
            let msg = ws_error_text(&e);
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
            Ok(Some(Ok(Message::Close(frame)))) => {
                // Gemini explains rejected setups (bad key, no quota) in the close frame.
                let reason = close_reason(frame.as_ref());
                return KeyTestResult {
                    slot,
                    ok: false,
                    model: GEMINI_TRANSCRIBE_LIVE_MODEL_ID.to_string(),
                    latency_ms: None,
                    http_ok: true,
                    ws_setup_ok: false,
                    failure_kind: Some(classify_error_text(&reason)),
                    message: reason,
                };
            }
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
}

/// A connection being opened in the background while audio keeps being recorded.
///
/// Always a new session. Resuming the old one would skip audio that was sent after Gemini issued
/// the session handle, and nothing tells the app how much that was.
type PendingConnect = Pin<Box<dyn Future<Output = Result<ActiveConn>> + Send>>;

/// Why the current connection has to be replaced.
struct Dropped {
    reason: String,
    /// The server announced the disconnect, so nothing is wrong with the key.
    graceful: bool,
}

impl Dropped {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            graceful: false,
        }
    }
}

/// Delay before reconnect number `failures` in a row that made no progress.
fn reconnect_delay(failures: u32) -> Duration {
    match failures {
        0 | 1 => Duration::ZERO,
        n => Duration::from_millis(500u64 << (n - 2).min(4)),
    }
}

fn pcm_ms(bytes: usize) -> u64 {
    bytes as u64 * 1000 / (TARGET_SAMPLE_RATE_HZ as u64 * 2)
}

/// Whether `pcm` is long and loud enough to contain speech. The loudest half second counts too,
/// so one sentence inside a long silence is not averaged away.
fn has_speech(pcm: &[u8]) -> bool {
    pcm_ms(pcm.len()) >= MIN_REPLAY_MS
        && (compute_pcm16_rms_dbfs(pcm) > -46.0
            || pcm
                .chunks(TARGET_CHUNK_BYTES * 5)
                .any(|window| compute_pcm16_rms_dbfs(window) > -40.0))
}

/// Like `has_speech`, but also true for a quiet microphone, as long as something clearly stands out
/// from the background noise.
fn may_contain_speech(pcm: &[u8]) -> bool {
    if has_speech(pcm) {
        return true;
    }
    let mut levels: Vec<f32> = pcm.chunks(TARGET_CHUNK_BYTES).map(compute_pcm16_rms_dbfs).collect();
    levels.sort_by(f32::total_cmp);
    let noise = levels.get(levels.len() / 5).copied().unwrap_or(-96.0);
    // The third loudest 100 ms, so that a click alone does not count.
    let loud = levels.iter().rev().nth(2).copied().unwrap_or(-96.0);
    pcm_ms(pcm.len()) >= MIN_REPLAY_MS && loud > -58.0 && loud > noise + 10.0
}

/// Stretches of speech in `pcm` as byte ranges, separated by pauses of at least half a second.
/// Speech has to stand out from the background noise of the same recording.
fn utterances(pcm: &[u8]) -> Vec<(usize, usize)> {
    const MIN_PAUSE_CHUNKS: usize = 5;
    const MIN_SPEECH_CHUNKS: usize = 3;
    let levels: Vec<f32> = pcm.chunks(TARGET_CHUNK_BYTES).map(compute_pcm16_rms_dbfs).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let noise = sorted.get(sorted.len() / 5).copied().unwrap_or(-96.0);
    let threshold = (noise + 8.0).clamp(-46.0, -30.0);

    let mut runs: Vec<(usize, usize, usize)> = Vec::new(); // start, end, loud chunks
    for (i, _) in levels.iter().enumerate().filter(|(_, &level)| level > threshold) {
        match runs.last_mut() {
            Some(run) if i - run.1 < MIN_PAUSE_CHUNKS => {
                run.1 = i + 1;
                run.2 += 1;
            }
            _ => runs.push((i, i + 1, 1)),
        }
    }
    runs.into_iter()
        .filter(|run| run.2 >= MIN_SPEECH_CHUNKS)
        .map(|(start, end, _)| {
            (start * TARGET_CHUNK_BYTES, (end * TARGET_CHUNK_BYTES).min(pcm.len()))
        })
        .collect()
}

/// Where audio without text begins once a finished segment has arrived. Gemini needs a moment
/// after a pause, so the next sentence may already be on its way: it is not covered yet.
fn cursor_after_final(pcm: &[u8], previous: usize, sent: usize) -> usize {
    const RECENT_BYTES: usize = 2 * TARGET_SAMPLE_RATE_HZ as usize * 2;
    // Gemini answers only after a pause. If the last words are followed by one, they are covered,
    // even when a shorter pause came before them.
    const STILL_SPEAKING_BYTES: usize = 3 * TARGET_CHUNK_BYTES;
    let previous = previous.min(sent);
    let spoken = utterances(&pcm[previous..sent]);
    if !spoken.last().is_some_and(|&(_, end)| previous + end + STILL_SPEAKING_BYTES >= sent) {
        return sent;
    }
    spoken
        .iter()
        .skip(1)
        .map(|&(start, _)| (previous + start).saturating_sub(TARGET_CHUNK_BYTES))
        .find(|&start| start + RECENT_BYTES >= sent)
        .unwrap_or(sent)
}

async fn send_json<T: Serialize>(ws: &mut WsStream, payload: &T) -> std::result::Result<(), String> {
    let text = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    match tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::Text(text.into()))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(ws_error_text(&e)),
        Err(_) => Err("Sending audio timed out".into()),
    }
}

/// Sends up to `max_chunks` pending 100 ms chunks. A shorter remainder is only sent when
/// `include_partial` is set.
async fn send_pending_audio(
    conn: &mut ActiveConn,
    pcm: &[u8],
    vad_mode: VadMode,
    max_chunks: usize,
    include_partial: bool,
) -> std::result::Result<(), String> {
    if vad_mode == VadMode::Manual && !conn.activity_started {
        send_json(&mut conn.ws, &build_activity_start_message()).await?;
        conn.activity_started = true;
    }
    for _ in 0..max_chunks {
        let remaining = pcm.len().saturating_sub(conn.sent_cursor);
        if remaining == 0 || (remaining < TARGET_CHUNK_BYTES && !include_partial) {
            break;
        }
        let end = conn.sent_cursor + remaining.min(TARGET_CHUNK_BYTES);
        let chunk = build_audio_chunk_message(&pcm[conn.sent_cursor..end], TARGET_SAMPLE_RATE_HZ);
        send_json(&mut conn.ws, &chunk).await?;
        conn.sent_cursor = end;
    }
    Ok(())
}

/// Sends everything still pending, then tells Gemini that the speaker is done.
async fn flush_and_finalize(
    conn: &mut ActiveConn,
    pcm: &[u8],
    vad_mode: VadMode,
) -> std::result::Result<(), String> {
    send_pending_audio(conn, pcm, vad_mode, usize::MAX, true).await?;
    match vad_mode {
        VadMode::Manual => send_json(&mut conn.ws, &build_activity_end_message()).await,
        VadMode::Auto => {
            // About 200 ms of quiet lets automatic voice detection commit the last words.
            let tail = vec![0u8; TARGET_CHUNK_BYTES * 2];
            send_json(&mut conn.ws, &build_audio_chunk_message(&tail, TARGET_SAMPLE_RATE_HZ)).await?;
            send_json(&mut conn.ws, &build_audio_stream_end_message()).await
        }
    }
}

/// Says goodbye without making the caller wait for a network that may be gone.
fn close_in_background(mut ws: WsStream) {
    tokio::spawn(async move {
        let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
    });
}

/// The final pass, running while the live connection finishes.
struct FinalPassTask {
    handle: tokio::task::JoinHandle<Option<FinalTranscript>>,
    deadline: tokio::time::Instant,
}

impl FinalPassTask {
    fn start(
        key_pool: Arc<Mutex<ApiKeyPool>>,
        key_pool_path: Option<PathBuf>,
        pcm: Vec<u8>,
        setup: SessionSetupOptions,
    ) -> Self {
        let deadline = tokio::time::Instant::now() + final_pass::time_limit(pcm.len());
        let handle = tokio::spawn(async move {
            transcribe_recording(&key_pool, key_pool_path.as_deref(), &pcm, &setup).await.ok()
        });
        Self { handle, deadline }
    }

    /// `None` when the final pass failed or took too long. May be polled again after being dropped.
    async fn result(&mut self) -> Option<FinalTranscript> {
        tokio::time::timeout_at(self.deadline, &mut self.handle).await.ok()?.ok()?
    }
}

impl Drop for FinalPassTask {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_live_session_actor(
    recording_id: String,
    wav_filename: String,
    wav_path: PathBuf,
    mut wav_writer: WavStreamWriter,
    key_pool: Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<PathBuf>,
    options: LiveSessionOptions,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCmd>,
    event_tx: Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) {
    let session_start = Instant::now();
    let vad_mode = options.setup.vad_mode;
    // Voice edits rewrite `source_text` as a whole, so partial results cannot be joined.
    let is_voice_edit = options
        .setup
        .source_text
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());

    let mut assembler = TranscriptAssembler::new(options.setup.mode);
    let mut pcm_buffer: Vec<u8> = Vec::with_capacity(TARGET_CHUNK_BYTES * 40);
    let mut finalized_pcm_cursor: usize = 0;
    let mut session_recovered = false;
    let mut used_replay_fallback = false;
    let mut last_good_slot: usize = 1;
    let mut active_conn: Option<ActiveConn> = None;
    let mut finishing_reply: Option<oneshot::Sender<Result<LiveSessionOutcome>>> = None;
    let mut finish_requested_at: Option<Instant> = None;
    let mut finish_instant_direct = false;
    let mut finalize_sent_at: Option<Instant> = None;
    let mut activity_end_seen_at: Option<Instant> = None;
    // Speech segments still without text when the end of the audio was announced.
    let mut segments_expected: usize = 0;
    let mut finals_after_end: usize = 0;
    let mut last_final_after_end_at: Option<Instant> = None;
    let mut turn_complete_after_end_at: Option<Instant> = None;
    let mut wasted_connections: u32 = 0;
    let mut connection_failure: Option<FailureReason> = None;
    let mut last_header_flush = Instant::now();
    let mut debug_drop_armed = options.debug_drop_after_bytes;
    let mut stalled_connections: u32 = 0;
    // Set when Gemini confirmed (or we are satisfied) that nothing after the last final is missing.
    let mut finished_cleanly = false;
    let mut final_task: Option<FinalPassTask> = None;
    let mut final_transcript: Option<FinalTranscript> = None;

    let begin_connect = |avoid_slot: Option<usize>, reconnecting: bool, delay: Duration| -> PendingConnect {
        let key_pool = key_pool.clone();
        let key_pool_path = key_pool_path.clone();
        let setup = options.setup.clone();
        let event_tx = event_tx.clone();
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            open_connection_with_failover(
                key_pool,
                key_pool_path,
                setup,
                avoid_slot,
                reconnecting,
                event_tx,
            )
            .await
        })
    };

    // The connection opens in the background: audio reaches the WAV file from the first moment,
    // and Cancel works at once even when the network is down.
    let mut pending: Option<PendingConnect> =
        Some(begin_connect(None, false, Duration::ZERO));

    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        let mut dropped: Option<Dropped> = None;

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
                        finish_requested_at = Some(Instant::now());
                        finish_instant_direct = instant_direct;
                        if pcm_buffer.is_empty() {
                            break;
                        }
                        if options.final_pass && !instant_direct && !is_voice_edit && may_contain_speech(&pcm_buffer) {
                            final_task = Some(FinalPassTask::start(
                                key_pool.clone(),
                                key_pool_path.clone(),
                                pcm_buffer.clone(),
                                options.setup.clone(),
                            ));
                        }
                        // Flush on the next loop turn instead of up to 50 ms later.
                        tick.reset_immediately();
                    }
                    Some(SessionCmd::Cancel(reply)) => {
                        if let Some(conn) = active_conn.take() {
                            close_in_background(conn.ws);
                        }
                        let _ = wav_writer.finalize();
                        let _ = std::fs::remove_file(&wav_path);
                        let _ = reply.send(());
                        return;
                    }
                    None => {
                        // The app dropped the session without finishing it. The WAV file stays.
                        let _ = wav_writer.finalize();
                        return;
                    }
                }
            }

            opened = async {
                match pending.as_mut() {
                    Some(opening) => opening.as_mut().await,
                    None => std::future::pending().await,
                }
            } => {
                pending = None;
                match opened {
                    Ok(mut conn) => {
                        if is_voice_edit {
                            assembler = TranscriptAssembler::new(options.setup.mode);
                            finalized_pcm_cursor = 0;
                        } else {
                            // Keep finished text and send the unfinished audio again.
                            assembler.snapshot_prefix_for_fresh_connection();
                            conn.sent_cursor = finalized_pcm_cursor;
                        }
                        last_good_slot = conn.slot;
                        active_conn = Some(conn);
                    }
                    Err(e) => {
                        emit_event(&event_tx, LiveSessionEvent::Warning {
                            message: format!("No connection ({e}). Still recording."),
                        });
                        let hopeless = matches!(e, KothaError::NoApiKeys | KothaError::AllKeysExhausted(_));
                        if !hopeless || connection_failure.is_none() {
                            connection_failure = Some(FailureReason::from_error(&e));
                        }
                        if finish_requested_at.is_none() && !hopeless {
                            stalled_connections += 1;
                            pending = Some(begin_connect(
                                None,
                                true,
                                reconnect_delay(stalled_connections + 1),
                            ));
                        }
                    }
                }
            }

            ws_item = async {
                match active_conn.as_mut() {
                    Some(conn) => conn.ws.next().await,
                    None => std::future::pending().await,
                }
            } => {
                match ws_item {
                    Some(Ok(Message::Close(frame))) => {
                        let reason = close_reason(frame.as_ref());
                        let kind = classify_error_text(&reason);
                        if let (Some(conn), true) = (&active_conn, kind != KeyFailureKind::Transient) {
                            record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, kind, reason.clone());
                        }
                        dropped = Some(Dropped::failed(reason));
                    }
                    Some(Ok(msg)) => {
                        let parsed = ws_message_as_text(msg)
                            .and_then(|txt| serde_json::from_str::<ServerMessage>(&txt).ok());
                        if let Some(parsed) = parsed {
                            if let Some(err) = &parsed.error {
                                let err_msg = err.message.clone().unwrap_or_else(|| "Server error".into());
                                let kind = classify_error_text(&err_msg);
                                if let Some(conn) = &active_conn {
                                    record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, kind, err_msg.clone());
                                }
                                dropped = Some(Dropped::failed(err_msg));
                            } else {
                                if parsed.setup_complete.is_some() {
                                    if let Some(conn) = active_conn.as_mut() {
                                        conn.setup_complete = true;
                                        let rtt = conn.opened_at.elapsed().as_millis() as u64;
                                        record_pool_success(&key_pool, key_pool_path.as_deref(), conn.slot, rtt);
                                        emit_event(&event_tx, LiveSessionEvent::Connected {
                                            slot: conn.slot,
                                            reconnected: session_recovered,
                                        });
                                    }
                                }

                                if parsed.go_away.is_some() {
                                    dropped = Some(Dropped {
                                        reason: "Server requested graceful handoff (goAway)".into(),
                                        graceful: true,
                                    });
                                }

                                let update = assembler.apply_server_message(&parsed);
                                if !update.interim_text.is_empty() {
                                    emit_event(&event_tx, LiveSessionEvent::InterimTranscript {
                                        text: update.interim_text.clone(),
                                        detected_language: update.detected_language.clone(),
                                    });
                                }
                                if update.finalized_this_event {
                                    stalled_connections = 0;
                                    wasted_connections = 0;
                                    connection_failure = None;
                                    if let Some(conn) = &active_conn {
                                        finalized_pcm_cursor = if vad_mode == VadMode::Manual {
                                            conn.sent_cursor
                                        } else {
                                            cursor_after_final(&pcm_buffer, finalized_pcm_cursor, conn.sent_cursor)
                                        };
                                    }
                                    emit_event(&event_tx, LiveSessionEvent::FinalTranscript {
                                        text: update.full_final_text.clone(),
                                        detected_language: update.detected_language.clone(),
                                    });
                                }
                                if update.activity_end && activity_end_seen_at.is_none() {
                                    activity_end_seen_at = Some(Instant::now());
                                }
                                if finalize_sent_at.is_some() {
                                    if update.finalized_this_event {
                                        finals_after_end += 1;
                                        last_final_after_end_at = Some(Instant::now());
                                    }
                                    if update.turn_complete {
                                        turn_complete_after_end_at = Some(Instant::now());
                                    }
                                    // Text for an earlier sentence can arrive after the end was
                                    // announced. That is not the end while a later one is missing.
                                    let all_arrived = finals_after_end >= segments_expected;
                                    let ended = all_arrived
                                        && if update.turn_complete {
                                            finals_after_end > 0
                                                || vad_mode == VadMode::Manual
                                                || !assembler.full_final_text().trim().is_empty()
                                        } else {
                                            update.finalized_this_event && finish_instant_direct
                                        };
                                    if ended {
                                        finished_cleanly = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Some(Err(e)) => {
                        let msg = ws_error_text(&e);
                        if let Some(conn) = &active_conn {
                            record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, classify_error_text(&msg), msg.clone());
                        }
                        dropped = Some(Dropped::failed(format!("WebSocket error: {msg}")));
                    }
                    None => dropped = Some(Dropped::failed("WebSocket closed unexpectedly")),
                }
            }

            done = async {
                match final_task.as_mut() {
                    Some(task) => task.result().await,
                    None => std::future::pending().await,
                }
            } => {
                final_task = None;
                // No need to wait for the live model any longer when this text is complete.
                if let Some(found) = done.filter(|f| covers(&f.text, &assembler.display_text())) {
                    final_transcript = Some(found);
                    break;
                }
            }

            _ = tick.tick() => {
                if let Some(conn) = active_conn.as_mut() {
                    let sent = if !conn.setup_complete {
                        if conn.opened_at.elapsed() >= SETUP_TIMEOUT {
                            Err("Gemini did not answer the connection setup".to_string())
                        } else {
                            Ok(())
                        }
                    } else if finish_requested_at.is_none() {
                        // Up to 6 chunks per tick catches up quickly after a reconnect without flooding.
                        send_pending_audio(conn, &pcm_buffer, vad_mode, 6, false).await
                    } else if finalize_sent_at.is_none() {
                        let flushed = flush_and_finalize(conn, &pcm_buffer, vad_mode).await;
                        if flushed.is_ok() {
                            finalize_sent_at = Some(Instant::now());
                            finals_after_end = 0;
                            turn_complete_after_end_at = None;
                            segments_expected = match vad_mode {
                                VadMode::Manual => 1,
                                VadMode::Auto => utterances(&pcm_buffer[finalized_pcm_cursor..]).len(),
                            };
                        }
                        flushed
                    } else {
                        Ok(())
                    };
                    if let Err(e) = sent {
                        record_pool_failure(&key_pool, key_pool_path.as_deref(), conn.slot, classify_error_text(&e), e.clone());
                        dropped = Some(Dropped::failed(e));
                    } else if debug_drop_armed.is_some_and(|at| conn.sent_cursor >= at) {
                        debug_drop_armed = None;
                        dropped = Some(Dropped::failed("Simulated mid-session connection drop"));
                    }
                }

                if let (Some(asked_at), None) = (finish_requested_at, finalize_sent_at) {
                    // Never keep the user waiting on a dead network; the replay below takes over.
                    let reconnecting = active_conn.is_none() && dropped.is_none();
                    if (reconnecting && pending.is_none())
                        || (reconnecting && asked_at.elapsed() >= FINISH_RECONNECT_WAIT)
                        || asked_at.elapsed() >= FINISH_FLUSH_LIMIT
                    {
                        break;
                    }
                }

                // Finalize timeout guards (fast drain + instant_direct + adaptive safety cap)
                if let Some(sent_at) = finalize_sent_at {
                    let has_final = !assembler.full_final_text().trim().is_empty();
                    let has_interim = !assembler.interim_text().trim().is_empty();
                    let all_arrived = finals_after_end >= segments_expected;
                    // Instant mode accepts the draft of the last words, but not their absence.
                    if finish_instant_direct
                        && (has_interim || (has_final && all_arrived))
                        && sent_at.elapsed() >= Duration::from_millis(if all_arrived { 120 } else { 700 })
                    {
                        finished_cleanly = true;
                        break;
                    }
                    let last_answer = last_final_after_end_at.max(turn_complete_after_end_at);
                    if let (Some(answered_at), false) = (last_answer, has_interim) {
                        let drain = match vad_mode {
                            _ if !all_arrived => MORE_SEGMENTS_WAIT,
                            VadMode::Manual => Duration::from_millis(100),
                            VadMode::Auto => Duration::from_millis(180),
                        };
                        if answered_at.elapsed() >= drain && (has_final || last_final_after_end_at.is_some()) {
                            finished_cleanly = true;
                            break;
                        }
                    }
                    if sent_at.elapsed() >= Duration::from_millis(1200)
                        && has_final
                        && !has_interim
                        && all_arrived
                        && activity_end_seen_at.is_some()
                    {
                        finished_cleanly = true;
                        break;
                    }
                    // Measured only here: scanning a long recording on every tick is wasteful.
                    if activity_end_seen_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(1800))
                        && !has_speech(&pcm_buffer)
                    {
                        finished_cleanly = true;
                        break;
                    }
                    let cap_ms = if has_final || has_interim { 4500 } else { 8000 };
                    if sent_at.elapsed() >= Duration::from_millis(cap_ms) {
                        break;
                    }
                }
            }
        }

        if let Some(drop) = dropped {
            let Some(conn) = active_conn.take() else {
                continue;
            };
            let from_slot = conn.slot;
            close_in_background(conn.ws);
            if last_final_after_end_at.is_some() && finals_after_end >= segments_expected {
                // Gemini closed after delivering the last words, which is a normal ending.
                finished_cleanly = true;
                break;
            }
            session_recovered = true;
            stalled_connections += 1;
            finalize_sent_at = None;
            activity_end_seen_at = None;
            last_final_after_end_at = None;
            if !drop.graceful {
                wasted_connections += 1;
                connection_failure = Some(match classify_error_text(&drop.reason) {
                    KeyFailureKind::InvalidAuth => FailureReason::KeyRejected,
                    KeyFailureKind::RateLimited => FailureReason::LimitReached,
                    KeyFailureKind::Transient => FailureReason::NoConnection,
                });
            }

            let avoid_slot = (!drop.graceful).then_some(from_slot);
            emit_event(&event_tx, LiveSessionEvent::Recovering {
                reason: drop.reason,
                from_slot,
                to_slot: from_slot,
            });
            if wasted_connections < MAX_WASTED_CONNECTIONS {
                pending = Some(begin_connect(
                    avoid_slot,
                    true,
                    reconnect_delay(stalled_connections),
                ));
            }
        }
    }

    if let Some(conn) = active_conn.take() {
        close_in_background(conn.ws);
    }
    drop(pending);

    let (duration_ms, rms_dbfs) = wav_writer.finalize().unwrap_or_else(|_| {
        (pcm_ms(pcm_buffer.len()), compute_pcm16_rms_dbfs(&pcm_buffer))
    });

    let mut final_text = if finish_instant_direct && !assembler.interim_text().trim().is_empty() {
        assembler.display_text()
    } else {
        assembler.full_final_text()
    };
    let mut detected_language = assembler.detected_language().map(|s| s.to_string());
    let mut incomplete = false;
    let mut failure = None;

    if let Some(mut task) = final_task.take() {
        final_transcript = task.result().await.filter(|f| covers(&f.text, &assembler.display_text()));
    }
    let final_pass = final_transcript.is_some();
    if let Some(found) = final_transcript {
        final_text = found.text;
        detected_language = found.detected_language.or(detected_language);
        last_good_slot = found.slot;
        finished_cleanly = true;
        connection_failure = None;
    }

    // Safety net: whatever speech Gemini did not turn into text is sent again from the local copy.
    // With no text at all that is the whole recording; otherwise it is the part after the last
    // finished segment, which used to be dropped silently when a connection died near the end.
    let replay_from = if final_text.trim().is_empty() || is_voice_edit {
        0
    } else {
        finalized_pcm_cursor.min(pcm_buffer.len())
    };
    let missing_audio = &pcm_buffer[replay_from..];
    let needs_replay = (final_text.trim().is_empty() || !finished_cleanly) && has_speech(missing_audio);
    if needs_replay {
        emit_event(
            &event_tx,
            LiveSessionEvent::Recovering {
                reason: "Sending the saved audio again".into(),
                from_slot: last_good_slot,
                to_slot: last_good_slot,
            },
        );
        let replay = transcribe_pcm16_with_failover(
            &key_pool,
            key_pool_path.as_deref(),
            missing_audio,
            &options.setup,
            &HashSet::new(),
            &event_tx,
        )
        .await;
        match replay {
            Ok(replay) if !replay.transcript.trim().is_empty() => {
                final_text = if replay_from == 0 {
                    replay.transcript
                } else {
                    join_segments(&final_text, &replay.transcript)
                };
                if replay.detected_language.is_some() {
                    detected_language = replay.detected_language;
                }
                last_good_slot = replay.api_key_slot;
                session_recovered = true;
                used_replay_fallback = true;
                incomplete = !replay.complete;
                failure = incomplete.then_some(FailureReason::NoConnection);
            }
            other => {
                incomplete = other.is_err();
                failure = other.err().map(|e| {
                    // "No key left to try" hides the reason why the keys failed.
                    match (e, connection_failure) {
                        (KothaError::AllKeysExhausted(_), Some(known)) => known,
                        (e, _) => FailureReason::from_error(&e),
                    }
                });
                // A draft of the last words is better than nothing.
                let interim = assembler.interim_text().trim();
                if !interim.is_empty() && !finish_instant_direct {
                    final_text = if is_voice_edit {
                        interim.to_string()
                    } else {
                        join_segments(&final_text, interim)
                    };
                }
            }
        }
    } else if final_text.trim().is_empty() && !assembler.interim_text().trim().is_empty() {
        final_text = assembler.interim_text().trim().to_string();
    } else if final_text.trim().is_empty()
        && connection_failure.is_some()
        && duration_ms >= MIN_REPLAY_MS
        && rms_dbfs > -65.0
    {
        // Too quiet to be sure it is speech, but Google never heard it: do not call it silence.
        incomplete = true;
        failure = connection_failure;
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
        incomplete,
        failure,
        final_pass,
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
    /// False when part of the audio could not be transcribed.
    pub complete: bool,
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
    split_at_pauses(pcm16le, MIN_REPLAY_SEGMENT_BYTES, MAX_REPLAY_SEGMENT_BYTES)
}

/// Cuts audio into parts of `min` to `max` bytes at the quietest moment in between.
pub(crate) fn split_at_pauses(pcm16le: &[u8], min: usize, max: usize) -> Vec<&[u8]> {
    if pcm16le.len() <= max {
        return vec![pcm16le];
    }

    let mut segments = Vec::new();
    let mut start = 0usize;
    let align = |n: usize| (n / 2) * 2;

    while start < pcm16le.len() {
        let remaining = pcm16le.len() - start;
        if remaining <= max {
            segments.push(&pcm16le[start..]);
            break;
        }

        let search_lo = align(start + min);
        let search_hi = align(start + max);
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
    let mut complete = true;

    for (seg_idx, segment) in segments.iter().enumerate() {
        let mut tried = initial_excluded.clone();
        let mut last_err: Option<KothaError> = None;
        let mut best_partial = String::new();
        let mut seg_ok = false;
        // With one key there is nothing to fail over to, so every key gets a second chance.
        let mut second_round_left = true;

        for attempt_idx in 0..MAX_REPLAY_ATTEMPTS {
            let selected = {
                let mut pool = key_pool
                    .lock()
                    .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
                pool.select_next(&tried, Utc::now())
            };
            let (slot, api_key) = match selected {
                Ok(pair) => pair,
                Err(e) => {
                    if second_round_left && !tried.is_empty() {
                        second_round_left = false;
                        tried.clear();
                        if last_err.is_some() {
                            tokio::time::sleep(REPLAY_RETRY_PAUSE).await;
                        }
                        continue;
                    }
                    last_err.get_or_insert(e);
                    break;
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
                Err(failure) => {
                    // Only penalize key health for real auth/quota errors, never transient WS closes
                    if failure.kind != KeyFailureKind::Transient {
                        record_pool_failure(
                            key_pool,
                            key_pool_path,
                            slot,
                            failure.kind,
                            failure.error.to_string(),
                        );
                    }
                    if failure.partial.len() > best_partial.len() {
                        best_partial = failure.partial;
                    }
                    last_err = Some(failure.error);
                }
            }
        }

        if !seg_ok {
            if !best_partial.trim().is_empty() {
                combined_parts.push(best_partial.trim().to_string());
            }
            if combined_parts.is_empty() {
                return Err(last_err
                    .unwrap_or_else(|| KothaError::AllKeysExhausted("No usable API keys".into())));
            }
            emit_event(
                event_tx,
                LiveSessionEvent::Warning {
                    message: format!(
                        "Part {} of {} could not be transcribed; keeping the rest.",
                        seg_idx + 1,
                        segments.len()
                    ),
                },
            );
            complete = false;
            break;
        }
    }

    Ok(ReplayResult {
        transcript: combined_parts.join(" "),
        detected_language: detected_lang,
        api_key_slot: last_slot,
        complete,
        latency_ms: total_latency_ms,
    })
}

const MAX_REPLAY_ATTEMPTS: usize = 10;
const REPLAY_RETRY_PAUSE: Duration = Duration::from_millis(600);
/// Replayed audio arrives faster than real time, so several finished segments can still be on
/// their way after the first one. Stop only after this much silence from the server.
const REPLAY_SETTLE: Duration = Duration::from_millis(1500);

struct ReplayFailure {
    kind: KeyFailureKind,
    error: KothaError,
    /// Text received before the connection failed.
    partial: String,
}

impl From<(KeyFailureKind, KothaError)> for ReplayFailure {
    fn from((kind, error): (KeyFailureKind, KothaError)) -> Self {
        Self {
            kind,
            error,
            partial: String::new(),
        }
    }
}

async fn transcribe_pcm16_single_key(
    slot: usize,
    api_key: &str,
    pcm16le: &[u8],
    setup: &SessionSetupOptions,
    event_tx: &Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> std::result::Result<(String, Option<String>, u64), ReplayFailure> {
    let t0 = Instant::now();
    let transient = |m: String| (KeyFailureKind::Transient, KothaError::WebSocket(m));
    let classified = |m: String| (classify_error_text(&m), KothaError::WebSocket(m));

    let (mut ws, _) = tokio::time::timeout(CONNECT_TIMEOUT, connect_async(live_ws_url(api_key)))
        .await
        .map_err(|_| (KeyFailureKind::Transient, KothaError::Timeout("WebSocket connect".into())))?
        .map_err(|e| classified(ws_error_text(&e)))?;

    send_json(&mut ws, &build_setup_message(setup))
        .await
        .map_err(transient)?;

    // Wait for setupComplete (Pitfall #1)
    let setup_deadline = Instant::now() + SETUP_TIMEOUT;
    loop {
        let rem = setup_deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(rem, ws.next()).await {
            Ok(Some(Ok(Message::Close(frame)))) => {
                return Err(classified(close_reason(frame.as_ref())).into());
            }
            Ok(Some(Ok(msg))) => {
                let parsed = ws_message_as_text(msg)
                    .and_then(|txt| serde_json::from_str::<ServerMessage>(&txt).ok());
                if let Some(parsed) = parsed {
                    if let Some(err) = parsed.error {
                        let m = err.message.unwrap_or_else(|| "API error".into());
                        return Err((classify_error_text(&m), KothaError::Protocol(m)).into());
                    }
                    if parsed.setup_complete.is_some() {
                        break;
                    }
                }
            }
            Ok(Some(Err(e))) => return Err(classified(ws_error_text(&e)).into()),
            Ok(None) => return Err(transient("Closed before setupComplete".into()).into()),
            Err(_) => {
                return Err(
                    (KeyFailureKind::Transient, KothaError::Timeout("setupComplete".into())).into(),
                );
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

    let mut assembler = TranscriptAssembler::new(setup.mode);
    if setup.vad_mode == VadMode::Manual {
        send_json(&mut ws, &build_activity_start_message())
            .await
            .map_err(transient)?;
    }

    // Returns the server's farewell as an error when it stops listening early.
    let handle_item = |item: Option<std::result::Result<Message, WsError>>,
                           assembler: &mut TranscriptAssembler|
     -> std::result::Result<Option<TranscriptUpdate>, (KeyFailureKind, KothaError)> {
        let msg = match item {
            None => return Err(transient("Connection closed".into())),
            Some(Err(e)) => return Err(classified(ws_error_text(&e))),
            Some(Ok(Message::Close(frame))) => return Err(classified(close_reason(frame.as_ref()))),
            Some(Ok(msg)) => msg,
        };
        let Some(parsed) =
            ws_message_as_text(msg).and_then(|txt| serde_json::from_str::<ServerMessage>(&txt).ok())
        else {
            return Ok(None);
        };
        if let Some(err) = &parsed.error {
            let m = err.message.clone().unwrap_or_else(|| "API error".into());
            return Err((classify_error_text(&m), KothaError::Protocol(m)));
        }
        let update = assembler.apply_server_message(&parsed);
        if !update.interim_text.is_empty() {
            emit_event(
                event_tx,
                LiveSessionEvent::InterimTranscript {
                    text: update.interim_text.clone(),
                    detected_language: update.detected_language.clone(),
                },
            );
        }
        if update.finalized_this_event {
            emit_event(
                event_tx,
                LiveSessionEvent::FinalTranscript {
                    text: update.full_final_text.clone(),
                    detected_language: update.detected_language.clone(),
                },
            );
        }
        Ok(Some(update))
    };

    // Stream 100 ms chunks, reading whatever arrives in between.
    let stream_result = async {
        for chunk in pcm16le.chunks(TARGET_CHUNK_BYTES) {
            send_json(&mut ws, &build_audio_chunk_message(chunk, TARGET_SAMPLE_RATE_HZ))
                .await
                .map_err(classified)?;
            while let Ok(item) = tokio::time::timeout(Duration::from_millis(12), ws.next()).await {
                handle_item(item, &mut assembler)?;
            }
        }
        match setup.vad_mode {
            VadMode::Manual => send_json(&mut ws, &build_activity_end_message()).await,
            VadMode::Auto => send_json(&mut ws, &build_audio_stream_end_message()).await,
        }
        .map_err(classified)
    }
    .await;
    if let Err((kind, error)) = stream_result {
        // Part of the audio never arrived: this is a failure even if some text came back.
        return Err(ReplayFailure {
            kind,
            error,
            partial: assembler.display_text(),
        });
    }

    let speech = has_speech(pcm16le);
    // Google answers a few seconds of audio quickly or not at all.
    let first_answer = if pcm_ms(pcm16le.len()) < 5_000 { 6 } else { 10 };
    let mut deadline = Instant::now() + Duration::from_secs(first_answer);
    let hard_deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let rem = deadline
            .min(hard_deadline)
            .saturating_duration_since(Instant::now());
        match tokio::time::timeout(rem, ws.next()).await {
            Err(_) => break,
            Ok(item) => match handle_item(item, &mut assembler) {
                Ok(Some(update)) => {
                    if update.finalized_this_event || update.turn_complete {
                        deadline = Instant::now() + REPLAY_SETTLE;
                    } else if !update.interim_text.is_empty() {
                        deadline = deadline.max(Instant::now() + Duration::from_secs(5));
                    } else if update.activity_end && !speech {
                        deadline = deadline.min(Instant::now() + REPLAY_SETTLE);
                    }
                }
                Ok(None) => {}
                // All audio was delivered, so a close after the text is a normal ending.
                Err(_) if !assembler.display_text().is_empty() => break,
                Err(failure) => return Err(failure.into()),
            },
        }
    }

    close_in_background(ws);
    let lang = assembler.detected_language().map(|s| s.to_string());
    Ok((assembler.display_text(), lang, t0.elapsed().as_millis() as u64))
}

/// Opens a WebSocket and sends the setup message, trying other keys when one fails.
/// `avoid_slot` is the key whose connection just died: others are preferred, but it is used
/// again when it is the only one left.
async fn open_connection_with_failover(
    key_pool: Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<PathBuf>,
    setup: SessionSetupOptions,
    mut avoid_slot: Option<usize>,
    reconnecting: bool,
    event_tx: Option<mpsc::UnboundedSender<LiveSessionEvent>>,
) -> Result<ActiveConn> {
    let path = key_pool_path.as_deref();
    let mut tried: HashSet<usize> = avoid_slot.into_iter().collect();
    let mut last_err: Option<KothaError> = None;
    let mut attempt = 0;

    loop {
        let (slot, key) = {
            let mut pool = key_pool
                .lock()
                .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?;
            match pool.select_next(&tried, Utc::now()) {
                Ok(target) => {
                    tried.insert(target.0);
                    target
                }
                Err(e) => match avoid_slot.take() {
                    Some(slot) => {
                        tried.remove(&slot);
                        continue;
                    }
                    None => return Err(last_err.unwrap_or(e)),
                },
            }
        };
        attempt += 1;

        emit_event(
            &event_tx,
            LiveSessionEvent::Connecting {
                slot,
                attempt,
                reconnecting,
            },
        );

        let opened_at = Instant::now();
        let failure = match tokio::time::timeout(CONNECT_TIMEOUT, connect_async(live_ws_url(&key))).await {
            Ok(Ok((mut ws, _))) => {
                match send_json(&mut ws, &build_setup_message(&setup)).await {
                    Ok(()) => {
                        return Ok(ActiveConn {
                            ws,
                            slot,
                            setup_complete: false,
                            activity_started: false,
                            sent_cursor: 0,
                            opened_at,
                        });
                    }
                    Err(e) => e,
                }
            }
            Ok(Err(e)) => ws_error_text(&e),
            Err(_) => "Connection timed out".to_string(),
        };
        record_pool_failure(&key_pool, path, slot, classify_error_text(&failure), failure.clone());
        last_err = Some(KothaError::WebSocket(failure));
    }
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

pub(crate) fn record_pool_success(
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

pub(crate) fn record_pool_failure(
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
    if contains_status_code(&lower, "403")
        || contains_status_code(&lower, "401")
        || lower.contains("api_key_invalid")
        || lower.contains("api key not valid")
        || lower.contains("permission_denied")
        || lower.contains("unauthenticated")
    {
        KeyFailureKind::InvalidAuth
    } else if contains_status_code(&lower, "429")
        || lower.contains("resource_exhausted")
        || lower.contains("quota")
        || lower.contains("rate limit")
    {
        KeyFailureKind::RateLimited
    } else {
        KeyFailureKind::Transient
    }
}

/// Matches `code` only as a number of its own, so "received 14031 bytes" is not a 403.
fn contains_status_code(text: &str, code: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == code)
}

/// The endpoint for `api_key`. Tests use keys like `mock-<port>-x` to reach a local server.
fn live_ws_url(api_key: &str) -> String {
    #[cfg(test)]
    if let Some(port) = api_key.strip_prefix("mock-").and_then(|r| r.split('-').next()) {
        return format!("ws://127.0.0.1:{port}/");
    }
    build_live_ws_url(api_key)
}

fn close_reason(frame: Option<&CloseFrame<'_>>) -> String {
    match frame {
        Some(f) if !f.reason.trim().is_empty() => f.reason.trim().to_string(),
        Some(f) => format!("Server closed the connection (code {})", u16::from(f.code)),
        None => "Server closed the connection".to_string(),
    }
}

/// Includes Google's explanation when the connection was refused with an HTTP error.
fn ws_error_text(err: &WsError) -> String {
    if let WsError::Http(resp) = err {
        let detail = resp
            .body()
            .as_ref()
            .map(|b| summarize_api_error(&String::from_utf8_lossy(b)))
            .unwrap_or_default();
        return format!("HTTP {} {}", resp.status().as_u16(), detail)
            .trim()
            .to_string();
    }
    err.to_string()
}

fn summarize_api_error(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
            return msg.to_string();
        }
    }
    body.chars().take(180).collect()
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
    // ---- Sessions against a scripted local server ----

    use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    /// What the fake Gemini server does with one connection.
    #[derive(Clone)]
    enum Script {
        /// Answers normally: on end of audio it sends this final text.
        Answer(&'static str),
        /// Sends this final text after `after` audio bytes, then cuts the connection
        /// once `cut` bytes have arrived.
        FinalThenCut { text: &'static str, after: usize, cut: usize },
        /// Accepts the setup message and never replies.
        Silent,
        /// Rejects the setup with a close frame.
        Reject(&'static str),
        /// Announces a disconnect after this many audio bytes, offering a session handle.
        GoAway(usize),
        /// Sends the first text only after the end of the audio, the second 600 ms later.
        LateSegments(&'static str, &'static str),
        /// Completes the setup, then cuts the connection after this many audio bytes.
        CutAfter(usize),
    }

    #[derive(Default)]
    struct Seen {
        connections: AtomicUsize,
        /// Audio bytes received by each connection.
        audio: Mutex<Vec<usize>>,
        /// Setup messages received by each connection.
        setups: Mutex<Vec<String>>,
    }

    async fn serve(scripts: Vec<Script>) -> (u16, Arc<Seen>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Seen::default());
        let shared = seen.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let idx = shared.connections.fetch_add(1, Ordering::SeqCst);
                let script = scripts.get(idx).or(scripts.last()).unwrap().clone();
                shared.audio.lock().unwrap().push(0);
                shared.setups.lock().unwrap().push(String::new());
                tokio::spawn(run_script(stream, script, idx, shared.clone()));
            }
        });
        (port, seen)
    }

    async fn run_script(stream: tokio::net::TcpStream, script: Script, idx: usize, seen: Arc<Seen>) {
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut received = 0usize;
        let mut final_sent = false;
        while let Some(Ok(msg)) = ws.next().await {
            let Some(text) = ws_message_as_text(msg) else { continue };
            let json: serde_json::Value = serde_json::from_str(&text).unwrap();
            if json.get("setup").is_some() {
                seen.setups.lock().unwrap()[idx] = text;
                match &script {
                    Script::Silent => continue,
                    Script::Reject(reason) => {
                        let _ = ws
                            .close(Some(CloseFrame { code: CloseCode::Policy, reason: (*reason).into() }))
                            .await;
                        return;
                    }
                    _ => ws.send(Message::Text(r#"{"setupComplete":{}}"#.into())).await.unwrap(),
                }
                continue;
            }
            let input = &json["realtimeInput"];
            if let Some(data) = input["audio"]["data"].as_str() {
                received += BASE64.decode(data).unwrap().len();
                seen.audio.lock().unwrap()[idx] = received;
            }
            let say = |t: &str| {
                Message::Text(
                    serde_json::json!({"serverContent": {"inputTranscription": {"text": t}}})
                        .to_string()
                        .into(),
                )
            };
            match &script {
                Script::Answer(text)
                    if input.get("activityEnd").is_some() || input.get("audioStreamEnd").is_some() =>
                {
                    ws.send(say(text)).await.unwrap();
                }
                Script::FinalThenCut { text, after, cut } => {
                    if received >= *after && !final_sent {
                        final_sent = true;
                        ws.send(say(text)).await.unwrap();
                    }
                    if received >= *cut {
                        return;
                    }
                }
                Script::LateSegments(first, second) if input.get("audioStreamEnd").is_some() => {
                    ws.send(say(first)).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    ws.send(say(second)).await.unwrap();
                }
                Script::CutAfter(at) if received >= *at => return,
                Script::GoAway(at) if received >= *at && !final_sent => {
                    final_sent = true;
                    let update = r#"{"sessionResumptionUpdate":{"newHandle":"h1","resumable":true}}"#;
                    ws.send(Message::Text(update.into())).await.unwrap();
                    ws.send(Message::Text(r#"{"goAway":{}}"#.into())).await.unwrap();
                }
                _ => {}
            }
        }
    }

    fn pool_with(ports: &[u16]) -> Arc<Mutex<ApiKeyPool>> {
        let mut pool = ApiKeyPool::new();
        for (i, port) in ports.iter().enumerate() {
            pool.set_slot_key(i + 1, format!("mock-{port}-testkey{i}"), None, Some(true)).unwrap();
        }
        Arc::new(Mutex::new(pool))
    }

    fn start(pool: &Arc<Mutex<ApiKeyPool>>, dir: &Path) -> LiveSession {
        let vault = Arc::new(AudioVault::new(dir.to_path_buf()).unwrap());
        LiveSession::start(pool.clone(), None, vault, LiveSessionOptions::default(), None).unwrap()
    }

    fn start_auto(pool: &Arc<Mutex<ApiKeyPool>>, dir: &Path) -> LiveSession {
        let vault = Arc::new(AudioVault::new(dir.to_path_buf()).unwrap());
        let mut options = LiveSessionOptions::default();
        options.setup.vad_mode = VadMode::Auto;
        LiveSession::start(pool.clone(), None, vault, options, None).unwrap()
    }

    /// Loud square wave, so the silence check treats it as speech.
    fn speech(ms: usize) -> Vec<u8> {
        (0..ms * 16)
            .flat_map(|i| (if (i / 40) % 2 == 0 { 8000i16 } else { -8000 }).to_le_bytes())
            .collect()
    }

    async fn speak(session: &LiveSession, ms: usize) {
        for chunk in speech(ms).chunks(3200) {
            session.push_pcm16le(chunk);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn one_key_reconnects_after_a_drop_and_keeps_both_halves() {
        let dir = tempfile::tempdir().unwrap();
        let (port, seen) = serve(vec![
            Script::FinalThenCut { text: "first half", after: 16_000, cut: 32_000 },
            Script::Answer("second half"),
        ])
        .await;
        let session = start(&pool_with(&[port]), dir.path());
        speak(&session, 1500).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        speak(&session, 600).await;
        let out = session.finish().await.unwrap();
        assert_eq!(out.transcript, "first half second half");
        assert!(out.session_recovered && !out.incomplete);
        assert_eq!(out.duration_ms, 2100);
        assert_eq!(seen.connections.load(Ordering::SeqCst), 2);
        // Everything after the last finished text was sent again, nothing was skipped.
        let audio = seen.audio.lock().unwrap().clone();
        assert!(audio[1] >= 2100 * 32 - audio[0], "resent only {} bytes", audio[1]);
    }

    #[tokio::test]
    async fn words_after_the_last_final_are_recovered_from_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let (port, _) = serve(vec![
            Script::FinalThenCut { text: "first half", after: 16_000, cut: usize::MAX },
            Script::Answer("second half"),
        ])
        .await;
        let session = start(&pool_with(&[port]), dir.path());
        speak(&session, 2000).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        // The first connection never answers the end of the audio.
        let out = session.finish().await.unwrap();
        assert!(out.used_replay_fallback, "{out:?}");
        assert_eq!(out.transcript, "first half second half");
    }

    #[tokio::test]
    async fn a_server_that_never_answers_setup_cannot_hang_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let (port, _) = serve(vec![Script::Silent]).await;
        let session = start(&pool_with(&[port]), dir.path());
        speak(&session, 800).await;
        let out = tokio::time::timeout(Duration::from_secs(20), session.finish())
            .await
            .expect("finish must return")
            .unwrap();
        assert!(out.incomplete);
        assert_eq!(out.transcript, "");
        assert!(out.wav_path.exists(), "the recording must survive");
    }

    #[tokio::test]
    async fn cancel_is_immediate_while_still_connecting() {
        let dir = tempfile::tempdir().unwrap();
        // Accepts TCP but never completes the WebSocket handshake.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let session = start(&pool_with(&[port]), dir.path());
        speak(&session, 300).await;
        let t0 = Instant::now();
        session.cancel().await;
        assert!(t0.elapsed() < Duration::from_millis(500));
        let left = std::fs::read_dir(dir.path().join("recordings")).unwrap().count();
        assert_eq!(left, 0, "a cancelled recording is not kept");
    }

    #[tokio::test]
    async fn rejected_key_is_marked_and_the_next_key_takes_over() {
        let dir = tempfile::tempdir().unwrap();
        let (bad, _) = serve(vec![Script::Reject("API key not valid. Please pass a valid API key.")]).await;
        let (good, _) = serve(vec![Script::Answer("hello there")]).await;
        let pool = pool_with(&[bad, good]);
        let session = start(&pool, dir.path());
        speak(&session, 800).await;
        let out = session.finish().await.unwrap();
        assert_eq!(out.transcript, "hello there");
        assert_eq!(out.api_key_slot, 2);
        assert_eq!(pool.lock().unwrap().slots[0].health, crate::key_pool::KeyHealth::Invalid);
    }

    #[tokio::test]
    async fn planned_handoff_sends_everything_without_text_again() {
        let dir = tempfile::tempdir().unwrap();
        let (port, seen) = serve(vec![Script::GoAway(16_000), Script::Answer("all of it")]).await;
        let session = start(&pool_with(&[port, port]), dir.path());
        speak(&session, 1500).await;
        let out = session.finish().await.unwrap();
        assert_eq!(out.transcript, "all of it");
        assert_eq!(out.api_key_slot, 1);
        // A resumed session would miss what was sent after the handle was issued.
        assert!(!seen.setups.lock().unwrap()[1].contains("h1"));
        assert!(seen.audio.lock().unwrap()[1] >= 1500 * 32);
    }

    #[tokio::test]
    async fn a_late_answer_for_the_first_sentence_does_not_cut_off_the_second() {
        for instant in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (port, _) = serve(vec![Script::LateSegments("One.", "One. Two.")]).await;
            let session = start_auto(&pool_with(&[port]), dir.path());
            speak(&session, 1000).await;
            session.push_pcm16le(&vec![0u8; 800 * 32]);
            speak(&session, 1000).await;
            let out = if instant { session.finish_instant().await } else { session.finish().await }.unwrap();
            assert_eq!(out.transcript, "One. Two.", "instant: {instant}");
        }
    }

    #[test]
    fn a_sentence_already_under_way_is_not_counted_as_transcribed() {
        let mut pcm = speech(3000);
        pcm.extend(vec![0u8; 800 * 32]);
        let second = pcm.len();
        pcm.extend(speech(700));
        assert_eq!(utterances(&pcm).len(), 2);
        assert_eq!(cursor_after_final(&pcm, 0, pcm.len()), second - TARGET_CHUNK_BYTES);
        // Nothing new was said: everything sent is covered.
        assert_eq!(cursor_after_final(&pcm, 0, second), second);
        assert!(utterances(&vec![0u8; 64_000]).is_empty());
        // One answer for "hello, (short pause) world" covers both, or "world" would appear twice.
        pcm.extend(vec![0u8; 700 * 32]);
        assert_eq!(cursor_after_final(&pcm, 0, pcm.len()), pcm.len());
    }

    #[tokio::test]
    async fn a_connection_that_keeps_dying_does_not_burn_quota() {
        let dir = tempfile::tempdir().unwrap();
        let (port, seen) = serve(vec![Script::CutAfter(3200)]).await;
        let pool = pool_with(&[port]);
        let vault = Arc::new(AudioVault::new(dir.path().to_path_buf()).unwrap());
        let session =
            LiveSession::start(pool, None, vault, LiveSessionOptions::default(), None).unwrap();
        speak(&session, 1000).await;
        // Pauses between attempts add up to 7.5 s.
        tokio::time::sleep(Duration::from_secs(12)).await;
        assert_eq!(seen.connections.load(Ordering::SeqCst), MAX_WASTED_CONNECTIONS as usize);
        session.cancel().await;
    }

    #[tokio::test]
    async fn a_rejected_only_key_is_reported_as_such() {
        let dir = tempfile::tempdir().unwrap();
        let (bad, _) = serve(vec![Script::Reject("API key not valid.")]).await;
        let session = start(&pool_with(&[bad]), dir.path());
        speak(&session, 800).await;
        let out = session.finish().await.unwrap();
        assert!(out.incomplete);
        assert_eq!(out.failure, Some(FailureReason::KeyRejected));
        assert!(out.wav_path.exists());
    }

    #[test]
    fn a_quiet_microphone_is_heard_but_steady_noise_is_not() {
        let quiet = |level: i16, ms: usize| -> Vec<u8> {
            (0..ms * 16).flat_map(|i| (if (i / 40) % 2 == 0 { level } else { -level }).to_le_bytes()).collect()
        };
        let mut pcm = quiet(8, 1000);
        assert!(!may_contain_speech(&quiet(100, 2000)));
        pcm.extend(quiet(100, 900)); // about -50 dBFS
        assert!(!has_speech(&pcm) && may_contain_speech(&pcm));
    }

    fn pool_with_http(ws: u16, http: u16) -> Arc<Mutex<ApiKeyPool>> {
        let mut pool = ApiKeyPool::new();
        pool.set_slot_key(1, format!("mock-{ws}-{http}-live"), None, Some(true)).unwrap();
        Arc::new(Mutex::new(pool))
    }

    async fn dictate(ws: Script, status: u16, text: &'static str, delay: u64, ms: usize) -> LiveSessionOutcome {
        let dir = tempfile::tempdir().unwrap();
        let (ws, _) = serve(vec![ws]).await;
        let (http, _) = crate::gemini_rest::fake::serve(move |_| {
            let steps = serde_json::json!([{"type": "model_output", "content": [{"type": "text", "text": text}]}]);
            (status, serde_json::json!({"status": "completed", "steps": steps}), delay)
        })
        .await;
        let vault = Arc::new(AudioVault::new(dir.path().to_path_buf()).unwrap());
        let options = LiveSessionOptions { final_pass: true, ..Default::default() };
        let session = LiveSession::start(pool_with_http(ws, http), None, vault, options, None).unwrap();
        speak(&session, ms).await;
        session.finish().await.unwrap()
    }

    #[tokio::test]
    async fn the_final_pass_replaces_the_live_text() {
        for delay in [0, 900] {
            let out = dictate(Script::Answer("a rough draft of it"), 200, "the exact words of it", delay, 800).await;
            assert_eq!(out.transcript, "the exact words of it");
            assert!(out.final_pass && !out.incomplete);
        }
    }

    #[tokio::test]
    async fn the_live_text_stays_when_the_final_pass_fails_or_misses_words() {
        let live = "a long enough sentence from the live model";
        for (status, text) in [(500, "x"), (429, "x"), (200, ""), (200, "a long")] {
            let out = dictate(Script::Answer(live), status, text, 0, 800).await;
            assert_eq!(out.transcript, live, "{status} {text:?}");
            assert!(!out.final_pass && !out.incomplete);
        }
    }

    #[tokio::test]
    async fn the_final_pass_saves_a_dictation_without_a_live_connection() {
        let t0 = Instant::now();
        let out = dictate(Script::Silent, 200, "still here", 0, 800).await;
        assert_eq!(out.transcript, "still here");
        assert!(!out.incomplete && out.failure.is_none());
        assert!(t0.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn error_text_is_classified_without_false_matches() {
        assert_eq!(classify_error_text("HTTP 403 Forbidden"), KeyFailureKind::InvalidAuth);
        assert_eq!(classify_error_text("API key not valid."), KeyFailureKind::InvalidAuth);
        assert_eq!(classify_error_text("You exceeded your current quota"), KeyFailureKind::RateLimited);
        assert_eq!(classify_error_text("received 14031 of 24290 bytes"), KeyFailureKind::Transient);
    }

    #[tokio::test]
    async fn network_errors_never_contain_the_api_key() {
        let url = build_model_info_url("AIzaSecretForThisTest").replace(
            "https://generativelanguage.googleapis.com",
            "http://127.0.0.1:1",
        );
        let err = reqwest::Client::new().get(url).send().await.unwrap_err();
        assert!(err.to_string().contains("AIzaSecretForThisTest"), "reqwest prints the URL");
        assert!(!err.without_url().to_string().contains("AIzaSecretForThisTest"));
    }
}
