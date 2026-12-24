//! The final transcript: the complete recording goes to Google's file transcription model.
//!
//! The live model has to decide while the person is still speaking, and in SMART mode it also
//! rewrites grammar and obeys spoken "editing commands". This pass hears whole sentences and is
//! asked for the words as they were spoken.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::audio_vault::build_wav_header;
use crate::error::{KothaError, Result};
use crate::gemini_rest::{is_paused, post_json, RestFailureKind};
use crate::key_pool::{ApiKeyPool, KeyFailureKind};
use crate::live_client::{record_pool_failure, record_pool_success, split_at_pauses};
use crate::protocol::{SessionSetupOptions, TranscriptionMode, MAX_CUSTOM_VOCABULARY, TARGET_SAMPLE_RATE_HZ};

/// Free limits published by Google on 2026-12-24: 30 requests per minute, 300 per day.
pub const FINAL_MODEL: &str = "gemini-transcribe-1";

const BYTES_PER_SECOND: usize = TARGET_SAMPLE_RATE_HZ as usize * 2;
/// A request may be 20 MB, and base64 makes the audio a third larger.
const MAX_PART_BYTES: usize = 6 * 60 * BYTES_PER_SECOND;
const MIN_PART_BYTES: usize = 5 * 60 * BYTES_PER_SECOND;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalTranscript {
    pub text: String,
    pub detected_language: Option<String>,
    pub slot: usize,
}

/// Raises a quiet recording to a normal level. A loud one is not changed, and the gain is limited
/// so that the noise of an empty room does not become loud enough to be taken for words.
pub(crate) fn normalize_level(pcm: &[u8]) -> Vec<u8> {
    const TARGET_PEAK: f32 = 0.7 * 32_767.0;
    const MAX_GAIN: f32 = 8.0;
    let samples: Vec<i16> = pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let mut levels: Vec<u16> = samples.iter().map(|s| s.unsigned_abs()).collect();
    if levels.is_empty() {
        return Vec::new();
    }
    // One click or a key press must not decide the level of the whole recording.
    let rank = (levels.len() * 999 / 1000).min(levels.len() - 1);
    let peak = (*levels.select_nth_unstable(rank).1).max(1) as f32;
    let gain = (TARGET_PEAK / peak).clamp(1.0, MAX_GAIN);
    if gain < 1.25 {
        return pcm.to_vec();
    }
    samples
        .iter()
        .flat_map(|&s| {
            // Rounds off the few samples above the limit instead of cutting them flat.
            let x = s as f32 * gain / 32_767.0;
            let y = if x.abs() <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh()) };
            ((y * 32_767.0) as i16).to_le_bytes()
        })
        .collect()
}

fn request_body(pcm: &[u8], setup: &SessionSetupOptions) -> Value {
    // Speech often starts with the first sample. A little silence keeps the first word intact.
    let pad = vec![0u8; BYTES_PER_SECOND / 5];
    let mut wav = build_wav_header(TARGET_SAMPLE_RATE_HZ, 1, (pcm.len() + 2 * pad.len()) as u32).to_vec();
    wav.extend_from_slice(&pad);
    wav.extend_from_slice(pcm);
    wav.extend_from_slice(&pad);

    let vocabulary: Vec<&str> = setup
        .custom_vocabulary
        .iter()
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .take(MAX_CUSTOM_VOCABULARY)
        .collect();
    let mode = match setup.mode {
        TranscriptionMode::Smart => "smart",
        TranscriptionMode::Verbatim => "verbatim",
    };
    json!({
        "model": FINAL_MODEL,
        // Google keeps requests to this address for later use unless it is told not to.
        "store": false,
        "input": [{ "type": "audio", "data": BASE64.encode(wav), "mime_type": "audio/wav" }],
        "generation_config": { "transcription_config": {
            "language_codes": setup.language_codes,
            "custom_vocabulary": vocabulary,
            "mode": { "type": mode }
        }}
    })
}

fn read_answer(answer: &Value) -> Option<(String, Option<String>)> {
    let status = answer.get("status").and_then(|s| s.as_str()).unwrap_or("completed");
    if status != "completed" {
        return None;
    }
    let mut text = String::new();
    let mut language = None;
    let contents = answer
        .get("steps")?
        .as_array()?
        .iter()
        .filter(|step| step.get("type").and_then(|t| t.as_str()).is_none_or(|t| t == "model_output"))
        .filter_map(|step| step.get("content").and_then(|c| c.as_array()))
        .flatten();
    for content in contents {
        if let Some(t) = content.get("text").and_then(|t| t.as_str()) {
            text.push_str(t);
        }
        if language.is_none() {
            language = content
                .get("annotations")
                .and_then(|a| a.as_array())
                .into_iter()
                .flatten()
                .find_map(|a| a.get("language_code").and_then(|l| l.as_str()))
                .map(str::to_string);
        }
    }
    Some((text.trim().to_string(), language))
}

/// How long to wait for `bytes` of audio. Most of it is upload time.
pub(crate) fn time_limit(bytes: usize) -> Duration {
    Duration::from_millis((6_000 + (bytes / BYTES_PER_SECOND) as u64 * 250).min(60_000))
}

async fn transcribe_part(
    client: &reqwest::Client,
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    pcm: &[u8],
    setup: &SessionSetupOptions,
) -> Result<FinalTranscript> {
    let body = request_body(pcm, setup);
    let mut tried = HashSet::new();
    let mut last_error = None;
    loop {
        let selected = key_pool
            .lock()
            .map_err(|_| KothaError::Config("Key pool lock poisoned".into()))?
            .select_next(&tried, chrono::Utc::now());
        let (slot, key) = match selected {
            Ok(found) => found,
            Err(e) => return Err(last_error.unwrap_or(e)),
        };
        tried.insert(slot);
        if is_paused(&key, FINAL_MODEL) {
            last_error.get_or_insert_with(|| {
                KothaError::RateLimited(format!("{FINAL_MODEL} is waiting for its limit to reset"))
            });
            continue;
        }
        let asked_at = Instant::now();
        match post_json(client, &key, FINAL_MODEL, "/v1beta/interactions", &body, time_limit(pcm.len())).await {
            Ok(answer) => {
                let (text, detected_language) = read_answer(&answer)
                    .ok_or_else(|| KothaError::Protocol("Google's answer had no transcript".into()))?;
                record_pool_success(key_pool, key_pool_path, slot, asked_at.elapsed().as_millis() as u64);
                return Ok(FinalTranscript { text, detected_language, slot });
            }
            Err(failure) => {
                tracing::warn!("Final transcript failed: {}", failure.message);
                match failure.kind {
                    RestFailureKind::InvalidKey => {
                        record_pool_failure(
                            key_pool,
                            key_pool_path,
                            slot,
                            KeyFailureKind::InvalidAuth,
                            failure.message.clone(),
                        );
                        last_error = Some(KothaError::InvalidApiKey(failure.message));
                    }
                    RestFailureKind::LimitReached => last_error = Some(KothaError::RateLimited(failure.message)),
                    RestFailureKind::ModelUnavailable => last_error = Some(KothaError::Http(failure.message)),
                    // Another key would get the same answer, and the live transcript is ready.
                    RestFailureKind::Rejected | RestFailureKind::Transient => {
                        return Err(KothaError::Http(failure.message));
                    }
                }
            }
        }
    }
}

/// Transcribes a complete 16 kHz mono recording.
pub async fn transcribe_recording(
    key_pool: &Arc<Mutex<ApiKeyPool>>,
    key_pool_path: Option<&Path>,
    pcm16le: &[u8],
    setup: &SessionSetupOptions,
) -> Result<FinalTranscript> {
    let client = reqwest::Client::builder()
        .build()
        .map_err(|e| KothaError::Http(e.to_string()))?;
    let audio = normalize_level(pcm16le);
    let mut whole: Option<FinalTranscript> = None;
    for part in split_at_pauses(&audio, MIN_PART_BYTES, MAX_PART_BYTES) {
        let next = transcribe_part(&client, key_pool, key_pool_path, part, setup).await?;
        whole = Some(match whole.take() {
            None => next,
            Some(mut so_far) => {
                so_far.text = format!("{} {}", so_far.text, next.text).trim().to_string();
                so_far.detected_language = so_far.detected_language.or(next.detected_language);
                so_far.slot = next.slot;
                so_far
            }
        });
    }
    let mut whole = whole.ok_or_else(|| KothaError::Protocol("The recording is empty".into()))?;
    if setup.mode == TranscriptionMode::Verbatim {
        whole.text = drop_hesitations(&whole.text);
    }
    Ok(whole)
}

/// Whether the final transcript can replace the live one. Much less text means that the final
/// model missed something.
pub(crate) fn covers(final_text: &str, live_text: &str) -> bool {
    let letters = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
    let (new, old) = (letters(final_text), letters(live_text));
    new > 0 && (old < 12 || new * 2 >= old)
}

/// Removes "um" and "uh" from Bangla and English. No other word is touched.
pub(crate) fn drop_hesitations(text: &str) -> String {
    const HESITATIONS: &[&str] = &["um", "umm", "ummm", "uh", "uhh", "uhm", "erm", "উম", "উমম", "উম্ম"];
    // "um" is an ordinary word in German and Portuguese.
    let foreign = text
        .chars()
        .any(|c| c.is_alphabetic() && !c.is_ascii() && !('\u{0980}'..='\u{09FF}').contains(&c));
    let word_of = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let found = |w: &str| HESITATIONS.contains(&word_of(w).as_str());
    if foreign || !text.split_whitespace().any(found) {
        return text.to_string();
    }
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut out: Vec<String> = Vec::new();
        let mut capitalize = false;
        for word in line.split_whitespace() {
            if found(word) {
                let ends_sentence = word.ends_with(['.', '?', '!', '।']);
                match out.last_mut() {
                    Some(prev) if ends_sentence => {
                        let end = word.chars().next_back().unwrap_or('.');
                        let kept = prev.trim_end_matches([',', '.', '?', '!', '।']).to_string();
                        *prev = format!("{kept}{end}");
                    }
                    Some(_) => {}
                    None => capitalize = word.starts_with(|c: char| c.is_uppercase()),
                }
                continue;
            }
            let mut word = word.to_string();
            if capitalize {
                capitalize = false;
                if let Some(first) = word.chars().next() {
                    word = first.to_uppercase().chain(word.chars().skip(1)).collect();
                }
            }
            out.push(word);
        }
        lines.push(out.join(" "));
    }
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gemini_rest::fake::serve;

    fn pool(ports: &[u16]) -> Arc<Mutex<ApiKeyPool>> {
        let mut pool = ApiKeyPool::new();
        for (i, port) in ports.iter().enumerate() {
            pool.set_slot_key(i + 1, format!("mock-1-{port}-f{i}"), None, Some(true)).unwrap();
        }
        Arc::new(Mutex::new(pool))
    }

    fn says(text: &str) -> Value {
        json!({"status": "completed", "steps": [
            {"type": "thought", "content": [{"type": "text", "text": "hidden"}]},
            {"type": "model_output", "content": [{"type": "text", "text": text,
                "annotations": [{"type": "word_info", "language_code": "bn"}]}]}
        ]})
    }

    fn tone(ms: usize, level: i16) -> Vec<u8> {
        (0..ms * 16).flat_map(|i| (if (i / 40) % 2 == 0 { level } else { -level }).to_le_bytes()).collect()
    }

    fn setup() -> SessionSetupOptions {
        SessionSetupOptions {
            mode: TranscriptionMode::Verbatim,
            custom_vocabulary: vec![" Justsay ".into(), "".into()],
            language_codes: vec!["bn-BD".into(), "en-US".into()],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn sends_the_whole_recording_and_asks_for_the_spoken_words() {
        let (port, seen) = serve(|_| (200, says("আজকে meeting আছে।"), 0)).await;
        let out = transcribe_recording(&pool(&[port]), None, &tone(1000, 9000), &setup()).await.unwrap();
        assert_eq!(out.text, "আজকে meeting আছে।");
        assert_eq!(out.detected_language.as_deref(), Some("bn"));
        let seen = seen.lock().unwrap();
        assert!(seen[0].head.starts_with("POST /v1beta/interactions "));
        let body = &seen[0].json;
        assert_eq!(body["store"], false, "Google must not keep the recording");
        let cfg = &body["generation_config"]["transcription_config"];
        assert_eq!(cfg["mode"]["type"], "verbatim");
        assert_eq!(cfg["custom_vocabulary"], json!(["Justsay"]));
        assert_eq!(cfg["language_codes"], json!(["bn-BD", "en-US"]));
        let wav = BASE64.decode(body["input"][0]["data"].as_str().unwrap()).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        // One second of speech and 200 ms of silence on either side.
        assert_eq!(wav.len(), 44 + 1400 * 32);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize, wav.len() - 44);
    }

    #[tokio::test]
    async fn a_key_at_its_limit_hands_over_to_the_next_and_is_left_alone() {
        let (full, asked) = serve(|_| (429, json!({"error": {"message": "quota"}}), 0)).await;
        let (free, _) = serve(|_| (200, says("ok then"), 0)).await;
        let pool = pool(&[full, free]);
        for _ in 0..3 {
            let out = transcribe_recording(&pool, None, &tone(500, 9000), &setup()).await.unwrap();
            assert_eq!(out.slot, 2);
        }
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refused_request_fails_at_once_instead_of_trying_every_key() {
        let (port, asked) = serve(|_| (400, json!({"error": {"message": "Unknown field"}}), 0)).await;
        let pool = pool(&[port, port, port]);
        assert!(transcribe_recording(&pool, None, &tone(500, 9000), &setup()).await.is_err());
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn quiet_speech_is_raised_and_loud_speech_is_left_alone() {
        let peak = |pcm: &[u8]| pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        let mut quiet = tone(1000, 1000);
        quiet[100..102].copy_from_slice(&30_000i16.to_le_bytes()); // a click
        let raised = normalize_level(&quiet);
        assert_eq!(raised.len(), quiet.len());
        assert_eq!(i16::from_le_bytes([raised[2000], raised[2001]]).unsigned_abs(), 8000);
        assert!(peak(&raised) <= 32_767);
        assert_eq!(normalize_level(&tone(1000, 20_000)), tone(1000, 20_000));
        assert!(peak(&normalize_level(&tone(1000, 20))) <= 160, "noise stays quiet");
        assert!(normalize_level(&[]).is_empty());
    }

    #[test]
    fn a_much_shorter_final_text_does_not_replace_the_live_one() {
        assert!(covers("আজকে meeting আছে", "আজকে মিটিং আছে"));
        assert!(covers("Send it tomorrow.", "Um, send it, no, um, send it tomorrow."));
        assert!(!covers("Hello.", "Hello, can you send me the file before the meeting tomorrow?"));
        assert!(!covers("", "Hi"));
        assert!(covers("Yes", ""));
    }

    #[test]
    fn only_hesitations_are_removed() {
        assert_eq!(drop_hesitations("Um, so I, uh, want tea."), "So I, want tea.");
        assert_eq!(drop_hesitations("আমি উম, office যাচ্ছি"), "আমি office যাচ্ছি");
        assert_eq!(drop_hesitations("I want tea, um."), "I want tea.");
        assert_eq!(drop_hesitations("The umbrella is wet"), "The umbrella is wet");
        assert_eq!(drop_hesitations("Es geht um Bücher"), "Es geht um Bücher");
        assert_eq!(drop_hesitations("Um."), "");
        assert_eq!(drop_hesitations("a\nb"), "a\nb");
    }
}
