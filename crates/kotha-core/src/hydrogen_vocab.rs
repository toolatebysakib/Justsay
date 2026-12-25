use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use crate::error::{KothaError, Result};
use crate::key_pool::{ApiKeyPool, MAX_API_KEYS};
use crate::protocol::MAX_CUSTOM_VOCABULARY;

pub const GEMINI_HYDROGEN_MODEL_ID: &str = "gemini-4-hydrogen";

pub fn build_hydrogen_generate_url(api_key: &str) -> String {
    format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        GEMINI_HYDROGEN_MODEL_ID,
        urlencoding::encode(api_key.trim())
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DailySlotUsage {
    pub date: String, // YYYY-MM-DD (UTC)
    pub requests: u32,
    pub exhausted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct HydrogenState {
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub daily_usage: HashMap<usize, DailySlotUsage>,
    pub total_terms_learned: u64,
    pub last_added_terms: Vec<String>,
    pub last_key_slot: Option<usize>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HydrogenStatusSnapshot {
    pub enabled: bool,
    pub interval_minutes: u32,
    pub max_requests_per_key_per_day: u32,
    pub vocab_count: usize,
    pub vocab_limit: usize,
    pub daily_requests_used: u32,
    pub daily_requests_capacity: u32,
    pub active_slot: Option<usize>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_added_terms: Vec<String>,
    pub total_terms_learned: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HydrogenSyncOutcome {
    pub added_terms: Vec<String>,
    pub used_slot: Option<usize>,
    pub skipped_reason: Option<String>,
    pub vocab_total: usize,
}

impl HydrogenState {
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        let st: Self = serde_json::from_str(&raw)?;
        Ok(st)
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        let data = serde_json::to_string_pretty(self)?;
        crate::storage::write_atomic(path, data.as_bytes())
    }

    pub fn reset_stale_days(&mut self, today: &str) {
        for usage in self.daily_usage.values_mut() {
            if usage.date != today {
                usage.date = today.to_string();
                usage.requests = 0;
                usage.exhausted = false;
            }
        }
    }

    pub fn select_available_slot(
        &mut self,
        pool: &ApiKeyPool,
        max_per_key: u32,
        today: &str,
    ) -> Option<(usize, String)> {
        self.reset_stale_days(today);
        for slot in 1..=MAX_API_KEYS {
            let Some(entry) = pool.slots.get(slot - 1) else {
                continue;
            };
            if !entry.enabled || entry.key.trim().is_empty() {
                continue;
            }
            let usage = self.daily_usage.entry(slot).or_insert_with(|| DailySlotUsage {
                date: today.to_string(),
                requests: 0,
                exhausted: false,
            });
            if !usage.exhausted && usage.requests < max_per_key {
                return Some((slot, entry.key.clone()));
            }
        }
        None
    }

    pub fn build_snapshot(
        &mut self,
        pool: &ApiKeyPool,
        enabled: bool,
        interval_minutes: u32,
        max_per_key: u32,
        vocab_count: usize,
        vocab_limit: usize,
        now: DateTime<Utc>,
    ) -> HydrogenStatusSnapshot {
        let today = now.format("%Y-%m-%d").to_string();
        self.reset_stale_days(&today);

        let configured_slots: Vec<usize> = pool
            .slots
            .iter()
            .filter(|s| s.enabled && !s.key.trim().is_empty())
            .map(|s| s.slot)
            .collect();

        let daily_requests_used: u32 = configured_slots
            .iter()
            .filter_map(|slot| self.daily_usage.get(slot))
            .map(|u| u.requests)
            .sum();

        let daily_requests_capacity = (configured_slots.len() as u32) * max_per_key;
        let active_slot = self
            .select_available_slot(pool, max_per_key, &today)
            .map(|(s, _)| s);

        HydrogenStatusSnapshot {
            enabled,
            interval_minutes,
            max_requests_per_key_per_day: max_per_key,
            vocab_count,
            vocab_limit,
            daily_requests_used,
            daily_requests_capacity,
            active_slot,
            last_run_at: self.last_run_at,
            last_synced_at: self.last_synced_at,
            last_added_terms: self.last_added_terms.clone(),
            total_terms_learned: self.total_terms_learned,
            last_error: self.last_error.clone(),
        }
    }
}

pub fn build_hydrogen_prompt(existing_vocab: &[String], transcripts: &[String]) -> String {
    let existing_list = if existing_vocab.is_empty() {
        "None".to_string()
    } else {
        existing_vocab.join(", ")
    };

    let joined_transcripts = transcripts
        .iter()
        .map(|t| format!("- {}", t.trim()))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "You maintain a speech-recognition custom vocabulary for a bilingual Bengali+English dictation tool.\n\n\
        Already saved custom vocabulary (DO NOT repeat or return any of these, case-insensitive):\n\
        {existing_list}\n\n\
        Recent voice transcripts:\n\
        {joined_transcripts}\n\n\
        Task:\n\
        Identify ONLY genuine English words, software/tech terms, or brand names that were spoken in English \
        but transcribed in Bengali script (e.g. \"হুইস্পার ফ্লো\" -> \"Wispr Flow\", \"নোটিফিকেশন\" -> \"notification\", \
        \"ডিজাইন\" -> \"design\", \"হট কি\" -> \"hotkey\", \"রাইট অল্ট\" -> \"Right Alt\").\n\
        Rules:\n\
        1. Return their standard proper English spelling (ASCII/Latin characters only).\n\
        2. NEVER include native Bengali words.\n\
        3. NEVER include anything already present in the saved vocabulary above.\n\
        4. Keep multi-word brand/tool names intact (e.g. \"Wispr Flow\", \"Google Drive\").\n\
        5. Return JSON matching {{\"terms\": [\"...\"]}}. If none are found, return {{\"terms\": []}}."
    )
}

pub fn build_hydrogen_request_body(prompt: &str) -> serde_json::Value {
    // Gemini 4 Hydrogen API rules:
    // - Do NOT send temperature, topP, topK, thinkingBudget, or MINIMAL.
    // - Use thinkingConfig.thinkingLevel = "LOW" + responseMimeType + responseSchema.
    serde_json::json!({
        "contents": [{
            "role": "user",
            "parts": [{ "text": prompt }]
        }],
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseSchema": {
                "type": "OBJECT",
                "properties": {
                    "terms": {
                        "type": "ARRAY",
                        "items": { "type": "STRING" }
                    }
                },
                "required": ["terms"]
            },
            "thinkingConfig": {
                "thinkingLevel": "LOW"
            }
        }
    })
}

/// Extract non-thought text from Gemini 4 Hydrogen `generateContent` JSON response
/// and parse `{"terms": [...]}`.
pub fn parse_hydrogen_terms_response(raw_json: &str) -> Result<Vec<String>> {
    let val: serde_json::Value = serde_json::from_str(raw_json)?;
    let parts = val
        .pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array())
        .ok_or_else(|| KothaError::Protocol("Missing candidates[0].content.parts in Hydrogen response".into()))?;

    let mut text = String::new();
    for part in parts {
        if part.get("thought").and_then(|b| b.as_bool()) == Some(true) {
            continue;
        }
        if let Some(t) = part.get("text").and_then(|s| s.as_str()) {
            text.push_str(t);
        }
    }

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let clean_json = trimmed
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    #[derive(Deserialize)]
    struct TermsEnvelope {
        #[serde(default)]
        terms: Vec<String>,
    }

    let parsed: TermsEnvelope = serde_json::from_str(clean_json)?;
    Ok(parsed.terms)
}

/// Merge extracted candidate English terms into `existing_vocab` (case-insensitive dedup,
/// ASCII/Latin letter validation, capped at `max_vocab <= 1000`).
pub fn merge_learned_terms(
    existing_vocab: &mut Vec<String>,
    candidates: &[String],
    max_vocab: usize,
) -> Vec<String> {
    let cap = max_vocab.min(MAX_CUSTOM_VOCABULARY);
    if existing_vocab.len() >= cap {
        return Vec::new();
    }

    let mut seen: HashSet<String> = existing_vocab
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .collect();
    let mut added = Vec::new();

    for raw in candidates {
        if existing_vocab.len() >= cap {
            break;
        }
        let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.len() < 2 || clean.len() > 48 {
            continue;
        }
        // Only accept terms containing ASCII letters and standard English/tech characters (no Bengali script leakage)
        if !clean.chars().any(|c| c.is_ascii_alphabetic())
            || !clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+' | '/' | '\''))
        {
            continue;
        }
        let lower = clean.to_ascii_lowercase();
        if !seen.insert(lower) {
            continue;
        }
        existing_vocab.push(clean.clone());
        added.push(clean);
    }

    added
}

/// Run one Gemini 4 Hydrogen extraction cycle across eligible API keys (up to `max_requests_per_key_per_day` per key).
pub async fn sync_english_vocab_with_hydrogen(
    pool: &ApiKeyPool,
    state: &mut HydrogenState,
    vocab: &mut Vec<String>,
    recent_transcripts: &[String],
    max_requests_per_key_per_day: u32,
    max_vocabulary_size: usize,
    newest_transcript_at: Option<DateTime<Utc>>,
) -> Result<HydrogenSyncOutcome> {
    let now = Utc::now();
    let cap = max_vocabulary_size.min(MAX_CUSTOM_VOCABULARY);
    state.last_run_at = Some(now);

    if vocab.len() >= cap {
        return Ok(HydrogenSyncOutcome {
            added_terms: Vec::new(),
            used_slot: None,
            skipped_reason: Some(format!("Vocabulary reached {cap} term limit")),
            vocab_total: vocab.len(),
        });
    }

    let non_empty: Vec<String> = recent_transcripts
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    if non_empty.is_empty() {
        return Ok(HydrogenSyncOutcome {
            added_terms: Vec::new(),
            used_slot: None,
            skipped_reason: Some("No new dictation transcripts in this window".into()),
            vocab_total: vocab.len(),
        });
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| KothaError::Http(e.to_string()))?;

    let today = now.format("%Y-%m-%d").to_string();
    let prompt = build_hydrogen_prompt(vocab, &non_empty);
    let body = build_hydrogen_request_body(&prompt);

    let mut tried_slots = HashSet::new();
    let mut last_err: Option<String> = None;

    for _ in 0..MAX_API_KEYS {
        // Pick first enabled key with daily Hydrogen budget remaining
        state.reset_stale_days(&today);
        let picked = (1..=MAX_API_KEYS).find_map(|slot| {
            if tried_slots.contains(&slot) {
                return None;
            }
            let entry = pool.slots.get(slot - 1)?;
            if !entry.enabled || entry.key.trim().is_empty() {
                return None;
            }
            let usage = state.daily_usage.entry(slot).or_insert_with(|| DailySlotUsage {
                date: today.clone(),
                requests: 0,
                exhausted: false,
            });
            if !usage.exhausted && usage.requests < max_requests_per_key_per_day {
                Some((slot, entry.key.clone()))
            } else {
                None
            }
        });

        let Some((slot, api_key)) = picked else {
            break;
        };
        tried_slots.insert(slot);

        let url = build_hydrogen_generate_url(&api_key);
        let resp = match client.post(&url).json(&body).send().await {
            Ok(r) => r,
            Err(e) => {
                // The request URL carries the API key, so it must not reach the saved error text.
                let msg = format!("Hydrogen network error on K{slot}: {}", e.without_url());
                last_err = Some(msg);
                continue;
            }
        };

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();

        if status.as_u16() == 429 {
            if let Some(u) = state.daily_usage.get_mut(&slot) {
                u.exhausted = true;
            }
            last_err = Some(format!("K{slot} reached daily Hydrogen limit (429); rotating"));
            continue;
        }

        if status.as_u16() == 401 || status.as_u16() == 403 {
            if let Some(u) = state.daily_usage.get_mut(&slot) {
                u.exhausted = true;
            }
            last_err = Some(format!("K{slot} unauthorized for Hydrogen ({status})"));
            continue;
        }

        if !status.is_success() {
            last_err = Some(format!("Hydrogen HTTP {status} on K{slot}: {}", text.chars().take(180).collect::<String>()));
            continue;
        }

        let extracted = parse_hydrogen_terms_response(&text)?;
        let added = merge_learned_terms(vocab, &extracted, cap);

        let usage = state.daily_usage.entry(slot).or_insert_with(|| DailySlotUsage {
            date: today.clone(),
            requests: 0,
            exhausted: false,
        });
        usage.requests = usage.requests.saturating_add(1);
        if usage.requests >= max_requests_per_key_per_day {
            usage.exhausted = true;
        }

        state.last_key_slot = Some(slot);
        state.last_synced_at = Some(newest_transcript_at.unwrap_or(now));
        state.last_error = None;
        state.total_terms_learned += added.len() as u64;
        if !added.is_empty() {
            state.last_added_terms = added.clone();
        }

        return Ok(HydrogenSyncOutcome {
            added_terms: added,
            used_slot: Some(slot),
            skipped_reason: None,
            vocab_total: vocab.len(),
        });
    }

    let err_summary = last_err.unwrap_or_else(|| "All API keys exhausted today's Hydrogen quota".to_string());
    state.last_error = Some(err_summary.clone());
    Err(KothaError::RateLimited(err_summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn hydrogen_rotates_slots_at_20_requests_and_resets_next_day() {
        let mut pool = ApiKeyPool::new();
        pool.set_slot_key(1, "AQ.key_one_00000000".into(), None, Some(true)).unwrap();
        pool.set_slot_key(2, "AIzaSy_key_two_000".into(), None, Some(true)).unwrap();

        let mut st = HydrogenState::default();
        let today = Utc::now().format("%Y-%m-%d").to_string();

        // Initially picks slot 1
        assert_eq!(st.select_available_slot(&pool, 20, &today).unwrap().0, 1);

        // Exhaust slot 1 at 20 requests -> rotates to slot 2
        st.daily_usage.insert(
            1,
            DailySlotUsage {
                date: today.clone(),
                requests: 20,
                exhausted: false,
            },
        );
        assert_eq!(st.select_available_slot(&pool, 20, &today).unwrap().0, 2);

        // Next UTC day resets slot 1 back to 0
        let tomorrow = (Utc::now() + Duration::days(1)).format("%Y-%m-%d").to_string();
        assert_eq!(st.select_available_slot(&pool, 20, &tomorrow).unwrap().0, 1);
    }

    #[test]
    fn parse_hydrogen_ignores_thought_parts_and_merges_with_cap() {
        let raw = r#"{
          "candidates": [{
            "content": {
              "parts": [
                { "thought": true, "text": "Let me analyze..." },
                { "text": "{\"terms\": [\"Wispr Flow\", \"notification\", \"Kotha\", \"বাংলা\", \"Right Alt\"]}" }
              ]
            }
          }]
        }"#;

        let parsed = parse_hydrogen_terms_response(raw).unwrap();
        assert_eq!(parsed.len(), 5);

        let mut vocab = vec!["Kotha".to_string(), "Existing".to_string()];
        // Cap at 4 total terms (so only 2 new terms should be added!)
        let added = merge_learned_terms(&mut vocab, &parsed, 4);
        // "Kotha" skipped (case-insensitive dup), "বাংলা" skipped (non-ASCII), cap stops at 4
        assert_eq!(added, vec!["Wispr Flow".to_string(), "notification".to_string()]);
        assert_eq!(vocab.len(), 4);
    }

    #[test]
    fn hydrogen_request_body_omits_forbidden_sampling_fields() {
        let body = build_hydrogen_request_body("test prompt");
        let gc = &body["generationConfig"];
        assert!(gc.get("temperature").is_none());
        assert!(gc.get("topP").is_none());
        assert!(gc.get("topK").is_none());
        assert!(gc["thinkingConfig"].get("thinkingBudget").is_none());
        assert_eq!(gc["thinkingConfig"]["thinkingLevel"], "LOW");
    }
}
