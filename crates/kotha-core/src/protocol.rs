use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};

/// Canonical production streaming speech-to-text model for Kotha.
/// Always uses Gemini Transcribe Live 1 (no offline models).
pub const GEMINI_TRANSCRIBE_LIVE_MODEL: &str = "models/gemini-transcribe-live-1";
pub const GEMINI_TRANSCRIBE_LIVE_MODEL_ID: &str = "gemini-transcribe-live-1";

/// Maximum custom vocabulary terms supported by Gemini Transcribe Live 1.
pub const MAX_CUSTOM_VOCABULARY: usize = 1_000;

/// Maximum sourceText payload size (64 KiB) for SMART voice editing.
pub const MAX_SOURCE_TEXT_BYTES: usize = 65_536;

/// Target audio format: 16 kHz mono 16-bit little-endian PCM.
pub const TARGET_SAMPLE_RATE_HZ: u32 = 16_000;
pub const TARGET_CHANNELS: u16 = 1;
pub const TARGET_CHUNK_MS: u32 = 100;
pub const TARGET_CHUNK_SAMPLES: usize = (TARGET_SAMPLE_RATE_HZ as usize * TARGET_CHUNK_MS as usize) / 1000; // 1600
pub const TARGET_CHUNK_BYTES: usize = TARGET_CHUNK_SAMPLES * 2; // 3200 bytes

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum TranscriptionMode {
    #[default]
    Smart,
    Verbatim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VadMode {
    #[default]
    Manual,
    Auto,
}

/// Build the BidiGenerateContent WebSocket URL on generativelanguage.googleapis.com.
/// Works identically for both `AQ.*` and `AIza*` Google AI Studio API keys.
pub fn build_live_ws_url(api_key: &str) -> String {
    format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key={}",
        urlencoding::encode(api_key.trim())
    )
}

/// Build the HTTP model metadata endpoint URL for key & model readiness verification.
pub fn build_model_info_url(api_key: &str) -> String {
    format!(
        "https://generativelanguage.googleapis.com/v1beta/{}?key={}",
        GEMINI_TRANSCRIBE_LIVE_MODEL,
        urlencoding::encode(api_key.trim())
    )
}

// ---------------------------------------------------------------------------
// Outgoing Client Wire Messages (camelCase per Gemini Live BidiGenerateContent)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientSetupEnvelope {
    pub setup: SetupConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupConfig {
    pub model: String,
    pub generation_config: GenerationConfig,
    pub input_audio_transcription: InputAudioTranscriptionConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realtime_input_config: Option<RealtimeInputConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_resumption: Option<SessionResumptionSetup>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationConfig {
    pub response_modalities: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputAudioTranscriptionConfig {
    pub mode: TranscriptionMode,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_vocabulary: Vec<String>,
    pub language_codes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeInputConfig {
    pub automatic_activity_detection: AutomaticActivityDetectionConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomaticActivityDetectionConfig {
    pub disabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionResumptionSetup {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientRealtimeInputEnvelope {
    pub realtime_input: RealtimeInputPayload,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeInputPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioBlob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_start: Option<EmptyObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_end: Option<EmptyObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_stream_end: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioBlob {
    pub mime_type: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct EmptyObject {}

#[derive(Debug, Clone)]
pub struct SessionSetupOptions {
    pub mode: TranscriptionMode,
    pub vad_mode: VadMode,
    pub custom_vocabulary: Vec<String>,
    pub language_codes: Vec<String>,
    pub source_text: Option<String>,
    pub resumption_handle: Option<String>,
}

impl Default for SessionSetupOptions {
    fn default() -> Self {
        Self {
            mode: TranscriptionMode::Smart,
            vad_mode: VadMode::Manual,
            custom_vocabulary: Vec::new(),
            language_codes: Vec::new(),
            source_text: None,
            resumption_handle: None,
        }
    }
}

pub fn build_setup_message(opts: &SessionSetupOptions) -> ClientSetupEnvelope {
    let custom_vocabulary: Vec<String> = opts
        .custom_vocabulary
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(MAX_CUSTOM_VOCABULARY)
        .collect();

    // source_text is ONLY valid when mode == SMART and non-empty, capped at 64 KiB.
    let source_text = if opts.mode == TranscriptionMode::Smart {
        opts.source_text.as_ref().and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(truncate_utf8_bytes(trimmed, MAX_SOURCE_TEXT_BYTES))
            }
        })
    } else {
        None
    };

    let realtime_input_config = match opts.vad_mode {
        VadMode::Manual => Some(RealtimeInputConfig {
            automatic_activity_detection: AutomaticActivityDetectionConfig { disabled: true },
        }),
        VadMode::Auto => None,
    };

    ClientSetupEnvelope {
        setup: SetupConfig {
            model: GEMINI_TRANSCRIBE_LIVE_MODEL.to_string(),
            generation_config: GenerationConfig {
                response_modalities: vec!["TEXT".to_string()],
            },
            input_audio_transcription: InputAudioTranscriptionConfig {
                mode: opts.mode,
                custom_vocabulary,
                language_codes: opts.language_codes.clone(),
                source_text,
            },
            realtime_input_config,
            session_resumption: Some(SessionResumptionSetup {
                handle: opts.resumption_handle.clone(),
            }),
        },
    }
}

pub fn build_audio_chunk_message(pcm16le: &[u8], sample_rate_hz: u32) -> ClientRealtimeInputEnvelope {
    ClientRealtimeInputEnvelope {
        realtime_input: RealtimeInputPayload {
            audio: Some(AudioBlob {
                mime_type: format!("audio/pcm;rate={sample_rate_hz}"),
                data: BASE64.encode(pcm16le),
            }),
            ..Default::default()
        },
    }
}

pub fn build_activity_start_message() -> ClientRealtimeInputEnvelope {
    ClientRealtimeInputEnvelope {
        realtime_input: RealtimeInputPayload {
            activity_start: Some(EmptyObject {}),
            ..Default::default()
        },
    }
}

pub fn build_activity_end_message() -> ClientRealtimeInputEnvelope {
    ClientRealtimeInputEnvelope {
        realtime_input: RealtimeInputPayload {
            activity_end: Some(EmptyObject {}),
            ..Default::default()
        },
    }
}

pub fn build_audio_stream_end_message() -> ClientRealtimeInputEnvelope {
    ClientRealtimeInputEnvelope {
        realtime_input: RealtimeInputPayload {
            audio_stream_end: Some(true),
            ..Default::default()
        },
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

// ---------------------------------------------------------------------------
// Incoming Server Wire Messages
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerMessage {
    #[serde(default)]
    pub setup_complete: Option<serde_json::Value>,
    #[serde(default)]
    pub server_content: Option<ServerContent>,
    #[serde(default)]
    pub voice_activity: Option<VoiceActivity>,
    #[serde(default)]
    pub session_resumption_update: Option<SessionResumptionUpdate>,
    #[serde(default)]
    pub go_away: Option<GoAway>,
    #[serde(default)]
    pub error: Option<ServerError>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerContent {
    #[serde(default)]
    pub interim_input_transcription: Option<TranscriptionSegment>,
    #[serde(default)]
    pub input_transcription: Option<TranscriptionSegment>,
    #[serde(default)]
    pub turn_complete: Option<bool>,
    #[serde(default)]
    pub interrupted: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionSegment {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub language_code: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceActivity {
    #[serde(rename = "type", default)]
    pub activity_type: Option<String>,
    #[serde(default)]
    pub audio_offset: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionResumptionUpdate {
    #[serde(default)]
    pub new_handle: Option<String>,
    #[serde(default)]
    pub resumable: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GoAway {
    #[serde(default)]
    pub time_left: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerError {
    #[serde(default)]
    pub code: Option<i64>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

// ---------------------------------------------------------------------------
// Transcript Assembler State Machine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptUpdate {
    pub full_final_text: String,
    pub interim_text: String,
    pub detected_language: Option<String>,
    pub finalized_this_event: bool,
    pub turn_complete: bool,
    pub activity_end: bool,
}

/// Manages `SMART` cumulative replacement vs `VERBATIM` segment appending,
/// plus multi-connection prefix snapshotting when failing over to a fresh session.
#[derive(Debug, Clone)]
pub struct TranscriptAssembler {
    mode: TranscriptionMode,
    /// Finalized text preserved from earlier fresh connections during failover.
    prefix_text: String,
    /// Finalized text produced by the currently active WebSocket connection.
    current_session_final: String,
    /// Live interim hypothesis (always replaced, never appended).
    interim_text: String,
    /// Last detected BCP-47 language code.
    detected_language: Option<String>,
}

impl TranscriptAssembler {
    pub fn new(mode: TranscriptionMode) -> Self {
        Self {
            mode,
            prefix_text: String::new(),
            current_session_final: String::new(),
            interim_text: String::new(),
            detected_language: None,
        }
    }

    pub fn mode(&self) -> TranscriptionMode {
        self.mode
    }

    pub fn full_final_text(&self) -> String {
        join_segments(&self.prefix_text, &self.current_session_final)
    }

    pub fn interim_text(&self) -> &str {
        &self.interim_text
    }

    pub fn display_text(&self) -> String {
        join_segments(&self.full_final_text(), &self.interim_text)
    }

    pub fn detected_language(&self) -> Option<&str> {
        self.detected_language.as_deref()
    }

    /// Call before opening a brand-new WebSocket without `sessionResumption`
    /// so text already finalized in the previous connection is preserved.
    pub fn snapshot_prefix_for_fresh_connection(&mut self) {
        self.prefix_text = self.full_final_text();
        self.current_session_final.clear();
        self.interim_text.clear();
    }

    /// Apply a parsed `ServerMessage` to the transcript state.
    pub fn apply_server_message(&mut self, msg: &ServerMessage) -> TranscriptUpdate {
        let mut finalized_this_event = false;
        let mut turn_complete = false;
        let mut activity_end = false;

        if let Some(va) = &msg.voice_activity {
            if va.activity_type.as_deref() == Some("ACTIVITY_END") {
                activity_end = true;
            }
        }

        if let Some(sc) = &msg.server_content {
            if let Some(interim) = &sc.interim_input_transcription {
                if let Some(lang) = &interim.language_code {
                    if !lang.trim().is_empty() {
                        self.detected_language = Some(lang.clone());
                    }
                }
                self.interim_text = interim.text.clone().unwrap_or_default().trim().to_string();
            }

            if let Some(final_seg) = &sc.input_transcription {
                finalized_this_event = true;
                if let Some(lang) = &final_seg.language_code {
                    if !lang.trim().is_empty() {
                        self.detected_language = Some(lang.clone());
                    }
                }

                // Treat unset text (e.g. voice-edit "Delete everything") as empty string.
                let next_text = final_seg.text.clone().unwrap_or_default().trim().to_string();
                match self.mode {
                    TranscriptionMode::Smart => {
                        // CRITICAL: In SMART mode, server_content.inputTranscription.text
                        // is the ENTIRE cumulative session transcript so far — REPLACE, do not append!
                        self.current_session_final = next_text;
                    }
                    TranscriptionMode::Verbatim => {
                        // In VERBATIM mode, each turn emits a segment delta — append cleanly.
                        if !next_text.is_empty() {
                            self.current_session_final =
                                join_segments(&self.current_session_final, &next_text);
                        }
                    }
                }
                self.interim_text.clear();
            }

            if sc.turn_complete == Some(true) {
                turn_complete = true;
                self.interim_text.clear();
            }
        }

        TranscriptUpdate {
            full_final_text: self.full_final_text(),
            interim_text: self.interim_text.clone(),
            detected_language: self.detected_language.clone(),
            finalized_this_event,
            turn_complete,
            activity_end,
        }
    }
}

pub(crate) fn join_segments(a: &str, b: &str) -> String {
    let left = a.trim_end();
    let right = b.trim_start();
    if left.is_empty() {
        return right.to_string();
    }
    if right.is_empty() {
        return left.to_string();
    }
    // If right starts with punctuation that attaches directly, avoid stray space.
    let no_space_prefix = matches!(
        right.chars().next(),
        Some('.' | ',' | '!' | '?' | ';' | ':' | '।' | ')' | ']')
    );
    if no_space_prefix {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_message_uses_transcribe_live_1_and_omits_source_text_in_verbatim() {
        let opts = SessionSetupOptions {
            mode: TranscriptionMode::Verbatim,
            vad_mode: VadMode::Manual,
            custom_vocabulary: vec!["Kotha".into(), " ".into(), "WhatsApp".into()],
            language_codes: vec![],
            source_text: Some("Should be omitted in verbatim".into()),
            resumption_handle: None,
        };
        let env = build_setup_message(&opts);
        let json = serde_json::to_value(&env).unwrap();
        assert_eq!(json["setup"]["model"], "models/gemini-transcribe-live-1");
        assert_eq!(json["setup"]["inputAudioTranscription"]["mode"], "VERBATIM");
        assert!(json["setup"]["inputAudioTranscription"]["sourceText"].is_null());
        assert_eq!(
            json["setup"]["inputAudioTranscription"]["customVocabulary"],
            serde_json::json!(["Kotha", "WhatsApp"])
        );
        assert_eq!(
            json["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"],
            true
        );
    }

    #[test]
    fn smart_mode_replaces_cumulative_transcript_instead_of_appending() {
        let mut asm = TranscriptAssembler::new(TranscriptionMode::Smart);

        let m1: ServerMessage = serde_json::from_str(
            r#"{
                "serverContent": {
                    "interimInputTranscription": { "text": "Hello world" }
                }
            }"#,
        )
        .unwrap();
        let u1 = asm.apply_server_message(&m1);
        assert_eq!(u1.interim_text, "Hello world");
        assert_eq!(u1.full_final_text, "");

        let m2: ServerMessage = serde_json::from_str(
            r#"{
                "serverContent": {
                    "inputTranscription": { "text": "Hello world.", "languageCode": "en" },
                    "turnComplete": true
                }
            }"#,
        )
        .unwrap();
        let u2 = asm.apply_server_message(&m2);
        assert_eq!(u2.full_final_text, "Hello world.");
        assert_eq!(u2.detected_language.as_deref(), Some("en"));

        // Second SMART turn contains the CUMULATIVE session text, not a delta
        let m3: ServerMessage = serde_json::from_str(
            r#"{
                "serverContent": {
                    "inputTranscription": { "text": "Hello world. Actually make that good morning!", "languageCode": "en" }
                }
            }"#,
        )
        .unwrap();
        let u3 = asm.apply_server_message(&m3);
        assert_eq!(
            u3.full_final_text,
            "Hello world. Actually make that good morning!"
        );

        // Unset text (e.g., "Delete everything") clears current session text
        let m4: ServerMessage = serde_json::from_str(
            r#"{
                "serverContent": {
                    "inputTranscription": {}
                }
            }"#,
        )
        .unwrap();
        let u4 = asm.apply_server_message(&m4);
        assert_eq!(u4.full_final_text, "");
    }

    #[test]
    fn verbatim_mode_appends_turns_and_preserves_prefix_on_reconnect() {
        let mut asm = TranscriptAssembler::new(TranscriptionMode::Verbatim);

        let m1: ServerMessage = serde_json::from_str(
            r#"{"serverContent":{"inputTranscription":{"text":"আমি এখন","languageCode":"bn"}}}"#,
        )
        .unwrap();
        asm.apply_server_message(&m1);
        assert_eq!(asm.full_final_text(), "আমি এখন");

        asm.snapshot_prefix_for_fresh_connection();

        let m2: ServerMessage = serde_json::from_str(
            r#"{"serverContent":{"inputTranscription":{"text":"কোড লিখছি।","languageCode":"bn"}}}"#,
        )
        .unwrap();
        asm.apply_server_message(&m2);
        assert_eq!(asm.full_final_text(), "আমি এখন কোড লিখছি।");
    }

    #[test]
    fn live_ws_url_handles_aq_and_aiza_identically() {
        let u1 = build_live_ws_url("AQ.Ab8_example_key");
        let u2 = build_live_ws_url("AIza_example_key");
        assert!(u1.starts_with("wss://generativelanguage.googleapis.com/ws/"));
        assert!(u2.starts_with("wss://generativelanguage.googleapis.com/ws/"));
    }
}
