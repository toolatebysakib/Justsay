//! Plain HTTPS calls to the Gemini API, used for the final transcript and for translation.
//!
//! Google counts free requests per project, model, minute and day. When a model says "limit
//! reached", it is left alone until the time Google names, and another model does the work.

use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestFailureKind {
    /// Google does not know this API key.
    InvalidKey,
    /// Too many requests to this model with this key.
    LimitReached,
    /// The model was retired, or this key may not use it.
    ModelUnavailable,
    /// Google did not accept the request itself.
    Rejected,
    /// Network trouble or a busy server.
    Transient,
}

#[derive(Debug, Clone)]
pub struct RestFailure {
    pub kind: RestFailureKind,
    pub message: String,
}

impl RestFailure {
    pub(crate) fn new(kind: RestFailureKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

const RETIRED_PAUSE: Duration = Duration::from_secs(12 * 3600);
const DEFAULT_LIMIT_PAUSE: Duration = Duration::from_secs(60);

fn pauses() -> &'static Mutex<HashMap<(String, String), Instant>> {
    static PAUSES: OnceLock<Mutex<HashMap<(String, String), Instant>>> = OnceLock::new();
    PAUSES.get_or_init(Default::default)
}

/// Whether `model` recently refused `api_key`, so that asking again now would only waste time.
pub(crate) fn is_paused(api_key: &str, model: &str) -> bool {
    pauses()
        .lock()
        .map(|p| p.get(&(api_key.to_string(), model.to_string())).is_some_and(|&t| t > Instant::now()))
        .unwrap_or(false)
}

fn pause(api_key: &str, model: &str, duration: Duration) {
    if let Ok(mut p) = pauses().lock() {
        p.insert((api_key.to_string(), model.to_string()), Instant::now() + duration);
    }
}

/// When `model` answers again, if every one of `api_keys` has used up its limit for it.
/// `None` while at least one key still works.
pub fn limit_resets_in(model: &str, api_keys: &[String]) -> Option<Duration> {
    let now = Instant::now();
    let paused = pauses().lock().ok()?;
    api_keys
        .iter()
        .map(|key| {
            paused
                .get(&(key.trim().to_string(), model.to_string()))
                .map(|until| until.saturating_duration_since(now))
                .filter(|left| !left.is_zero())
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .min()
}

/// Google resets daily limits at midnight in California: 08:00 UTC, or 07:00 UTC in summer.
/// The later of the two is used.
fn until_daily_reset(now: DateTime<Utc>) -> Duration {
    let past = ChronoDuration::seconds(now.num_seconds_from_midnight() as i64);
    let mut wait = ChronoDuration::hours(8) - past;
    if wait <= ChronoDuration::zero() {
        wait = wait + ChronoDuration::hours(24);
    }
    wait.to_std().unwrap_or(DEFAULT_LIMIT_PAUSE)
}

/// How long Google wants the caller to wait after "429 limit reached".
fn limit_pause(body: &str, now: DateTime<Utc>) -> Duration {
    let details = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/error/details").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default();
    let daily = details
        .iter()
        .filter_map(|d| d.get("violations").and_then(|v| v.as_array()))
        .flatten()
        .filter_map(|v| v.get("quotaId").and_then(|q| q.as_str()))
        .any(|id| id.contains("PerDay"));
    if daily {
        return until_daily_reset(now);
    }
    details
        .iter()
        .filter_map(|d| d.get("retryDelay").and_then(|r| r.as_str()))
        .filter_map(|r| r.trim_end_matches('s').parse::<f64>().ok())
        .find(|secs| (0.0..=86_400.0).contains(secs))
        .map(|secs| Duration::from_secs_f64(secs + 1.0))
        .unwrap_or(DEFAULT_LIMIT_PAUSE)
}

fn error_message(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(str::to_string))
        .unwrap_or_default();
    let detail: String = detail.chars().take(240).collect();
    format!("HTTP {status} {detail}").trim().to_string()
}

fn classify(status: u16, body: &str) -> RestFailureKind {
    let bad_key = body.contains("API_KEY_INVALID") || body.contains("API key not valid");
    match status {
        400 | 403 if bad_key => RestFailureKind::InvalidKey,
        401 => RestFailureKind::InvalidKey,
        // A 403 can also mean that only this model is closed to the project.
        403 | 404 => RestFailureKind::ModelUnavailable,
        429 => RestFailureKind::LimitReached,
        408 | 500..=599 => RestFailureKind::Transient,
        _ => RestFailureKind::Rejected,
    }
}

/// Tests use keys like `mock-<websocket port>-<http port>` to reach a local server.
fn base_url(api_key: &str) -> String {
    #[cfg(test)]
    if let Some(rest) = api_key.strip_prefix("mock-") {
        let port = rest.split('-').nth(1).and_then(|p| p.parse::<u16>().ok()).unwrap_or(1);
        return format!("http://127.0.0.1:{port}");
    }
    let _ = api_key;
    "https://generativelanguage.googleapis.com".to_string()
}

/// Sends `payload` for `model` and returns Google's JSON answer. The key travels in a header, so
/// it cannot show up in an error message that contains the address.
pub(crate) async fn post_json(
    client: &reqwest::Client,
    api_key: &str,
    model: &str,
    path: &str,
    payload: &Value,
    timeout: Duration,
) -> Result<Value, RestFailure> {
    let api_key = api_key.trim();
    let sent = client
        .post(format!("{}{path}", base_url(api_key)))
        .header("x-goog-api-key", api_key)
        .timeout(timeout)
        .json(payload)
        .send()
        .await;
    let network = |e: reqwest::Error| {
        RestFailure::new(RestFailureKind::Transient, e.without_url().to_string())
    };
    let response = sent.map_err(network)?;
    let status = response.status();
    let body = response.text().await.map_err(network)?;
    if !status.is_success() {
        let kind = classify(status.as_u16(), &body);
        match kind {
            RestFailureKind::LimitReached => pause(api_key, model, limit_pause(&body, Utc::now())),
            RestFailureKind::ModelUnavailable => pause(api_key, model, RETIRED_PAUSE),
            _ => {}
        }
        return Err(RestFailure::new(kind, error_message(status.as_u16(), &body)));
    }
    serde_json::from_str(&body)
        .map_err(|_| RestFailure::new(RestFailureKind::Transient, "Google's answer was not readable"))
}

#[cfg(test)]
pub(crate) mod fake {
    //! A tiny HTTP server that answers with prepared replies and remembers what it was asked.
    use super::*;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Debug, Clone)]
    pub struct Request {
        pub head: String,
        pub json: Value,
    }

    pub type Seen = Arc<Mutex<Vec<Request>>>;

    /// `reply` gets each request and returns status, body and a delay in milliseconds.
    pub async fn serve(
        reply: impl Fn(&Request) -> (u16, Value, u64) + Send + Sync + 'static,
    ) -> (u16, Seen) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Seen::default();
        let log = seen.clone();
        let reply = Arc::new(reply);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (log, reply) = (log.clone(), reply.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buf = vec![0u8; 65_536];
                    let (head, body_at, length) = loop {
                        let n = stream.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buf[..n]);
                        let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                        let head = String::from_utf8_lossy(&data[..end]).to_string();
                        let length: usize = head
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap()))
                            .unwrap_or(0);
                        break (head, end + 4, length);
                    };
                    while data.len() < body_at + length {
                        let n = stream.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buf[..n]);
                    }
                    let request = Request {
                        head,
                        json: serde_json::from_slice(&data[body_at..]).unwrap_or(Value::Null),
                    };
                    let (status, body, delay) = reply(&request);
                    log.lock().unwrap().push(request);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    let body = body.to_string();
                    let answer = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(answer.as_bytes()).await;
                });
            }
        });
        (port, seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn waits_as_long_as_google_says() {
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 6, 0, 0).unwrap();
        let minute = r#"{"error":{"details":[{"violations":[{"quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"}]},{"retryDelay":"34.5s"}]}}"#;
        assert_eq!(limit_pause(minute, now), Duration::from_secs_f64(35.5));
        let day = r#"{"error":{"details":[{"violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"}]},{"retryDelay":"20s"}]}}"#;
        assert_eq!(limit_pause(day, now), Duration::from_secs(2 * 3600));
        let evening = Utc.with_ymd_and_hms(2026, 12, 24, 20, 0, 0).unwrap();
        assert_eq!(limit_pause(day, evening), Duration::from_secs(12 * 3600));
        assert_eq!(limit_pause("not json", now), DEFAULT_LIMIT_PAUSE);
        assert_eq!(limit_pause(r#"{"error":{"details":[{"retryDelay":"NaNs"}]}}"#, now), DEFAULT_LIMIT_PAUSE);
    }

    #[test]
    fn the_reset_time_is_known_only_when_every_key_is_used_up() {
        let keys = ["limit-a".to_string(), " limit-b ".to_string()];
        assert_eq!(limit_resets_in("m", &[]), None);
        pause("limit-a", "m", Duration::from_secs(500));
        assert_eq!(limit_resets_in("m", &keys), None);
        pause("limit-b", "m", Duration::from_secs(90));
        let left = limit_resets_in("m", &keys).unwrap();
        assert!(left <= Duration::from_secs(90) && left > Duration::from_secs(80));
        assert_eq!(limit_resets_in("other", &keys), None);
    }

    #[test]
    fn a_closed_model_is_not_a_bad_key() {
        assert_eq!(classify(400, "API key not valid."), RestFailureKind::InvalidKey);
        assert_eq!(classify(403, "PERMISSION_DENIED"), RestFailureKind::ModelUnavailable);
        assert_eq!(classify(404, ""), RestFailureKind::ModelUnavailable);
        assert_eq!(classify(400, "Unknown field"), RestFailureKind::Rejected);
        assert_eq!(classify(503, ""), RestFailureKind::Transient);
    }
}
