use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

use crate::error::{KothaError, Result};

pub const MAX_API_KEYS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RotationStrategy {
    Healthiest,
    RoundRobin,
    #[default]
    Priority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyHealth {
    #[default]
    Untested,
    Healthy,
    Cooldown,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyFailureKind {
    RateLimited,
    Transient,
    InvalidAuth,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeySlot {
    pub slot: usize, // 1..=5
    pub label: String,
    pub key: String,
    pub enabled: bool,
    pub health: KeyHealth,
    pub latency_ema_ms: Option<u64>,
    pub success_count: u64,
    pub error_count: u64,
    pub consecutive_failures: u32,
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub last_tested_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// Safe redaction for UI & logs (never leaks full key).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyPublicInfo {
    pub slot: usize,
    pub label: String,
    pub masked_key: String,
    pub key_format: String,
    pub has_key: bool,
    pub enabled: bool,
    pub health: KeyHealth,
    pub latency_ema_ms: Option<u64>,
    pub success_count: u64,
    pub error_count: u64,
    pub cooldown_remaining_secs: i64,
    pub last_used_at: Option<DateTime<Utc>>,
    pub last_tested_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyPool {
    pub strategy: RotationStrategy,
    pub round_robin_cursor: usize,
    pub slots: Vec<ApiKeySlot>,
}

impl Default for ApiKeyPool {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiKeyPool {
    pub fn new() -> Self {
        let slots = (1..=MAX_API_KEYS)
            .map(|slot| ApiKeySlot {
                slot,
                label: format!("Key #{slot}"),
                key: String::new(),
                enabled: true,
                health: KeyHealth::Untested,
                latency_ema_ms: None,
                success_count: 0,
                error_count: 0,
                consecutive_failures: 0,
                cooldown_until: None,
                last_used_at: None,
                last_tested_at: None,
                last_error: None,
            })
            .collect();
        Self {
            strategy: RotationStrategy::Priority,
            round_robin_cursor: 0,
            slots,
        }
    }

    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let raw = std::fs::read_to_string(path)?;
        let mut pool: Self = serde_json::from_str(&raw)?;
        pool.normalize_slots();
        Ok(pool)
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(path, data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            let _ = std::fs::set_permissions(path, perms);
        }
        Ok(())
    }

    fn normalize_slots(&mut self) {
        let mut normalized = Self::new().slots;
        for existing in &self.slots {
            if (1..=MAX_API_KEYS).contains(&existing.slot) {
                normalized[existing.slot - 1] = existing.clone();
            }
        }
        self.slots = normalized;
    }

    pub fn set_slot_key(&mut self, slot: usize, key: String, label: Option<String>, enabled: Option<bool>) -> Result<()> {
        if !(1..=MAX_API_KEYS).contains(&slot) {
            return Err(KothaError::Config(format!("Slot must be 1..={MAX_API_KEYS}")));
        }
        let entry = &mut self.slots[slot - 1];
        let trimmed = key.trim().to_string();
        let changed = entry.key != trimmed;
        entry.key = trimmed;
        if let Some(lbl) = label {
            let l = lbl.trim();
            if !l.is_empty() {
                entry.label = l.to_string();
            }
        }
        if let Some(en) = enabled {
            entry.enabled = en;
        }
        if changed {
            entry.health = KeyHealth::Untested;
            entry.consecutive_failures = 0;
            entry.cooldown_until = None;
            entry.last_error = None;
            entry.latency_ema_ms = None;
        }
        Ok(())
    }

    pub fn clear_slot(&mut self, slot: usize) -> Result<()> {
        if !(1..=MAX_API_KEYS).contains(&slot) {
            return Err(KothaError::Config(format!("Slot must be 1..={MAX_API_KEYS}")));
        }
        let entry = &mut self.slots[slot - 1];
        entry.key.clear();
        entry.health = KeyHealth::Untested;
        entry.latency_ema_ms = None;
        entry.consecutive_failures = 0;
        entry.cooldown_until = None;
        entry.last_error = None;
        Ok(())
    }

    pub fn configured_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| s.enabled && !s.key.trim().is_empty())
            .count()
    }

    /// Expire elapsed cooldowns cleanly before selection.
    pub fn refresh_cooldowns(&mut self, now: DateTime<Utc>) {
        for s in &mut self.slots {
            if s.health == KeyHealth::Cooldown {
                if let Some(until) = s.cooldown_until {
                    if now >= until {
                        s.health = KeyHealth::Healthy;
                        s.cooldown_until = None;
                    }
                } else {
                    s.health = KeyHealth::Healthy;
                }
            }
        }
    }

    /// Select the next usable API key slot, skipping `exclude_slots` (already tried in current call).
    pub fn select_next(&mut self, exclude_slots: &HashSet<usize>, now: DateTime<Utc>) -> Result<(usize, String)> {
        if self.configured_count() == 0 {
            return Err(KothaError::NoApiKeys);
        }
        self.refresh_cooldowns(now);

        let candidates: Vec<&ApiKeySlot> = self
            .slots
            .iter()
            .filter(|s| {
                s.enabled
                    && !s.key.trim().is_empty()
                    && !exclude_slots.contains(&s.slot)
                    && s.health != KeyHealth::Invalid
                    && s.cooldown_until.map(|u| now >= u).unwrap_or(true)
            })
            .collect();

        if candidates.is_empty() {
            // If all non-invalid keys are in cooldown, pick the one whose cooldown expires earliest
            let mut fallback: Vec<&ApiKeySlot> = self
                .slots
                .iter()
                .filter(|s| {
                    s.enabled
                        && !s.key.trim().is_empty()
                        && !exclude_slots.contains(&s.slot)
                        && s.health != KeyHealth::Invalid
                })
                .collect();
            if fallback.is_empty() {
                return Err(KothaError::AllKeysExhausted(
                    "All configured keys are disabled, invalid, or already failed in this session.".into(),
                ));
            }
            fallback.sort_by_key(|s| s.cooldown_until.unwrap_or(now));
            let picked = fallback[0];
            return Ok((picked.slot, picked.key.clone()));
        }

        let chosen_slot = match self.strategy {
            RotationStrategy::Priority => candidates.iter().min_by_key(|s| s.slot).unwrap().slot,
            RotationStrategy::RoundRobin => {
                let ordered: Vec<usize> = candidates.iter().map(|s| s.slot).collect();
                let next = ordered
                    .iter()
                    .copied()
                    .find(|&slot| slot > self.round_robin_cursor)
                    .unwrap_or(ordered[0]);
                self.round_robin_cursor = next;
                next
            }
            RotationStrategy::Healthiest => {
                let mut sorted = candidates;
                sorted.sort_by_key(|s| {
                    let health_rank = match s.health {
                        KeyHealth::Healthy => 0,
                        KeyHealth::Untested => 1,
                        KeyHealth::Cooldown => 2,
                        KeyHealth::Invalid => 3,
                    };
                    let latency = s.latency_ema_ms.unwrap_or(250);
                    (health_rank, s.consecutive_failures, latency, s.slot as u64 as u32)
                });
                sorted[0].slot
            }
        };

        let slot_mut = &mut self.slots[chosen_slot - 1];
        slot_mut.last_used_at = Some(now);
        Ok((slot_mut.slot, slot_mut.key.clone()))
    }

    pub fn record_success(&mut self, slot: usize, latency_ms: u64, now: DateTime<Utc>) {
        if !(1..=MAX_API_KEYS).contains(&slot) {
            return;
        }
        let s = &mut self.slots[slot - 1];
        s.health = KeyHealth::Healthy;
        s.consecutive_failures = 0;
        s.cooldown_until = None;
        s.last_error = None;
        s.success_count += 1;
        s.last_used_at = Some(now);
        s.latency_ema_ms = Some(match s.latency_ema_ms {
            Some(prev) => (prev * 7 + latency_ms * 3) / 10,
            None => latency_ms,
        });
    }

    pub fn record_test_result(
        &mut self,
        slot: usize,
        ok: bool,
        latency_ms: Option<u64>,
        failure_kind: Option<KeyFailureKind>,
        error_msg: Option<String>,
        now: DateTime<Utc>,
    ) {
        if !(1..=MAX_API_KEYS).contains(&slot) {
            return;
        }
        let s = &mut self.slots[slot - 1];
        s.last_tested_at = Some(now);
        if ok {
            s.health = KeyHealth::Healthy;
            s.consecutive_failures = 0;
            s.cooldown_until = None;
            s.last_error = None;
            if let Some(ms) = latency_ms {
                s.latency_ema_ms = Some(ms);
            }
        } else {
            let kind = failure_kind.unwrap_or(KeyFailureKind::Transient);
            self.record_failure(slot, kind, error_msg.unwrap_or_else(|| "Verification failed".into()), now);
        }
    }

    pub fn record_failure(
        &mut self,
        slot: usize,
        kind: KeyFailureKind,
        reason: String,
        now: DateTime<Utc>,
    ) {
        if !(1..=MAX_API_KEYS).contains(&slot) {
            return;
        }
        let s = &mut self.slots[slot - 1];
        s.error_count += 1;
        s.consecutive_failures += 1;
        s.last_error = Some(reason);
        match kind {
            KeyFailureKind::InvalidAuth => {
                s.health = KeyHealth::Invalid;
                s.cooldown_until = None;
            }
            KeyFailureKind::RateLimited => {
                let backoff_secs = match s.consecutive_failures {
                    1 => 30,
                    2 => 120,
                    _ => 300,
                };
                s.health = KeyHealth::Cooldown;
                s.cooldown_until = Some(now + Duration::seconds(backoff_secs));
            }
            KeyFailureKind::Transient => {
                // Single transient WebSocket drops / "sending after closing" errors
                // must NOT turn healthy keys red in the UI.
                if s.consecutive_failures >= 3 {
                    s.health = KeyHealth::Cooldown;
                    s.cooldown_until = Some(now + Duration::seconds(15));
                }
            }
        }
    }

    pub fn public_summaries(&self, now: DateTime<Utc>) -> Vec<ApiKeyPublicInfo> {
        self.slots
            .iter()
            .map(|s| {
                let remaining = s
                    .cooldown_until
                    .map(|u| (u - now).num_seconds().max(0))
                    .unwrap_or(0);
                ApiKeyPublicInfo {
                    slot: s.slot,
                    label: s.label.clone(),
                    masked_key: mask_api_key(&s.key),
                    key_format: detect_key_format(&s.key).to_string(),
                    has_key: !s.key.trim().is_empty(),
                    enabled: s.enabled,
                    health: if s.health == KeyHealth::Cooldown && remaining == 0 {
                        KeyHealth::Healthy
                    } else {
                        s.health
                    },
                    latency_ema_ms: s.latency_ema_ms,
                    success_count: s.success_count,
                    error_count: s.error_count,
                    cooldown_remaining_secs: remaining,
                    last_used_at: s.last_used_at,
                    last_tested_at: s.last_tested_at,
                    last_error: s.last_error.clone(),
                }
            })
            .collect()
    }
}

pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 10 {
        return "••••••••".to_string();
    }
    let prefix: String = chars[..6].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

pub fn detect_key_format(key: &str) -> &'static str {
    let t = key.trim();
    if t.is_empty() {
        "Empty"
    } else if t.starts_with("AQ.") {
        "AI Studio (AQ)"
    } else if t.starts_with("AIza") {
        "AI Studio (AIza)"
    } else {
        "Custom Key"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_supports_five_keys_and_rotates_round_robin() {
        let mut pool = ApiKeyPool::new();
        pool.strategy = RotationStrategy::RoundRobin;
        for i in 1..=5 {
            pool.set_slot_key(i, format!("AQ.Ab8_test_key_{i}_abcdefgh"), None, None)
                .unwrap();
        }
        let now = Utc::now();
        let empty = HashSet::new();
        let mut picked = Vec::new();
        for _ in 0..6 {
            let (slot, _) = pool.select_next(&empty, now).unwrap();
            picked.push(slot);
        }
        assert_eq!(picked, vec![1, 2, 3, 4, 5, 1]);
    }

    #[test]
    fn pool_fails_over_on_invalid_and_cooldown_keys() {
        let mut pool = ApiKeyPool::new();
        pool.strategy = RotationStrategy::Priority;
        pool.set_slot_key(1, "AQ.key_one_000000000".into(), None, None).unwrap();
        pool.set_slot_key(2, "AIzaSy_key_two_000000".into(), None, None).unwrap();
        pool.set_slot_key(3, "AQ.key_three_0000000".into(), None, None).unwrap();

        let now = Utc::now();
        pool.record_failure(1, KeyFailureKind::InvalidAuth, "403".into(), now);
        pool.record_failure(2, KeyFailureKind::RateLimited, "429".into(), now);

        let (slot, _) = pool.select_next(&HashSet::new(), now).unwrap();
        assert_eq!(slot, 3);

        // After 35 seconds, slot 2 cooldown (30s) expires and becomes usable again
        let later = now + Duration::seconds(35);
        let (slot_later, _) = pool.select_next(&HashSet::new(), later).unwrap();
        assert_eq!(slot_later, 2);
    }

    #[test]
    fn masks_both_aq_and_aiza_safely() {
        let m1 = mask_api_key("AQ.Ab8RN6ExampleTestKey1234");
        assert!(m1.starts_with("AQ.Ab8"));
        assert!(m1.ends_with("1234"));
        assert!(!m1.contains("Example"));
        assert_eq!(detect_key_format("AQ.Ab8RN6ExampleTestKey1234"), "AI Studio (AQ)");
        assert_eq!(detect_key_format("AIzaSyTestExampleKey5678"), "AI Studio (AIza)");
    }

    #[test]
    fn default_strategy_is_priority_and_prefers_slot_one() {
        let mut pool = ApiKeyPool::new();
        assert_eq!(pool.strategy, RotationStrategy::Priority);
        for i in 1..=5 {
            pool.set_slot_key(i, format!("AQ.Ab8_key_{i}_abcdefgh"), None, None)
                .unwrap();
        }
        // Even if slot 5 already has lower EMA latency, Priority starts from Slot 1
        pool.record_test_result(5, true, Some(45), None, None, Utc::now());
        let (slot, _) = pool.select_next(&HashSet::new(), Utc::now()).unwrap();
        assert_eq!(slot, 1);
    }
}
