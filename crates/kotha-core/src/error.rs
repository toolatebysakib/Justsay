use thiserror::Error;

#[derive(Debug, Error)]
pub enum KothaError {
    #[error("No Gemini API keys are configured. Add at least one Google AI Studio API key in Settings.")]
    NoApiKeys,

    #[error("All configured API keys are currently unavailable or in cooldown: {0}")]
    AllKeysExhausted(String),

    #[error("Invalid API key: {0}")]
    InvalidApiKey(String),

    #[error("Rate limit exceeded (HTTP/WS 429): {0}")]
    RateLimited(String),

    #[error("WebSocket connection error: {0}")]
    WebSocket(String),

    #[error("HTTP request error: {0}")]
    Http(String),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Audio vault error: {0}")]
    AudioVault(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Session timed out waiting for {0}")]
    Timeout(String),

    #[error("Session cancelled by user")]
    Cancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, KothaError>;
