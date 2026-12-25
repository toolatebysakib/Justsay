pub mod audio_vault;
pub mod config;
pub mod error;
pub mod final_pass;
pub mod gemini_rest;
pub mod hydrogen_vocab;
pub mod key_pool;
pub mod live_client;
pub mod protocol;
pub mod secrets;
pub mod storage;
pub mod translate;
pub mod updates;

pub use audio_vault::{
    build_wav_header, compute_pcm16_rms_dbfs, compute_pcm_levels, read_wav_pcm16, AudioVault,
    VaultEntry, WavStreamWriter,
};
pub use config::{
    default_data_dir, default_paste_profiles, AppConfig, AppTheme, HudStyle, HydrogenVocabConfig,
    LiveTypingMode, PasteProfile, PasteStrategy, PillPosition, PillSize, PortableConfigBundle,
    TextSnippet,
};
pub use error::{KothaError, Result};
pub use hydrogen_vocab::{
    build_hydrogen_generate_url, build_hydrogen_prompt, build_hydrogen_request_body,
    merge_learned_terms, parse_hydrogen_terms_response, sync_english_vocab_with_hydrogen,
    DailySlotUsage, HydrogenState, HydrogenStatusSnapshot, HydrogenSyncOutcome,
    GEMINI_HYDROGEN_MODEL_ID,
};
pub use key_pool::{
    detect_key_format, mask_api_key, ApiKeyPool, ApiKeyPublicInfo, ApiKeySlot, KeyFailureKind,
    KeyHealth, RotationStrategy, MAX_API_KEYS,
};
pub use live_client::{
    test_api_key, transcribe_pcm16_with_failover, transcribe_saved_wav,
    update_vault_entry_transcript, FailureReason, KeyTestResult, LiveSession, LiveSessionEvent,
    LiveSessionOptions, LiveSessionOutcome, ReplayResult,
};
pub use protocol::{
    build_live_ws_url, build_model_info_url, SessionSetupOptions, TranscriptAssembler,
    TranscriptUpdate, TranscriptionMode, VadMode, GEMINI_TRANSCRIBE_LIVE_MODEL,
    GEMINI_TRANSCRIBE_LIVE_MODEL_ID, MAX_CUSTOM_VOCABULARY, TARGET_CHANNELS, TARGET_CHUNK_BYTES,
    TARGET_CHUNK_MS, TARGET_CHUNK_SAMPLES, TARGET_SAMPLE_RATE_HZ,
};
pub use final_pass::{transcribe_recording, FinalTranscript, FINAL_MODEL};
pub use gemini_rest::limit_resets_in;
pub use translate::{translate_text, Translation, TRANSLATE_MODELS};
pub use updates::{check_for_update, UpdateInfo, DOWNLOAD_PAGE};
