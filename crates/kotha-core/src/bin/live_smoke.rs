use kotha_core::{
    mask_api_key, read_wav_pcm16, test_api_key, transcribe_saved_wav, ApiKeyPool, AudioVault,
    LiveSession, LiveSessionEvent, LiveSessionOptions, RotationStrategy, SessionSetupOptions,
    TranscriptionMode, VadMode, TARGET_CHUNK_BYTES,
};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

fn synthesize_speech_wav(voice: &str, text: &str, out_wav: &Path) {
    let raw_wav = out_wav.with_extension("raw.wav");
    let st = Command::new("espeak-ng")
        .args(["-v", voice, "-s", "145", "-w"])
        .arg(&raw_wav)
        .arg(text)
        .status()
        .expect("espeak-ng failed to execute");
    assert!(st.success(), "espeak-ng exited non-zero");

    let st2 = Command::new("ffmpeg")
        .args(["-y", "-i"])
        .arg(&raw_wav)
        .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(out_wav)
        .status()
        .expect("ffmpeg failed to execute");
    assert!(st2.success(), "ffmpeg exited non-zero");
    let _ = std::fs::remove_file(&raw_wav);
}

fn load_env_keys() -> Vec<(usize, String)> {
    let mut keys = Vec::new();
    for slot in 1..=5 {
        let var = format!("KOTHA_TEST_KEY_{slot}");
        if let Ok(val) = std::env::var(&var) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() {
                keys.push((slot, trimmed));
            }
        }
    }
    keys
}

#[tokio::main]
async fn main() {
    let keys = load_env_keys();
    if keys.is_empty() {
        eprintln!("No KOTHA_TEST_KEY_1..5 environment variables provided; skipping live smoke.");
        std::process::exit(1);
    }

    println!("=== [1/7] Testing {} API keys against gemini-transcribe-live-1 ===", keys.len());
    let mut pool = ApiKeyPool::new();
    for (slot, key) in &keys {
        let res = test_api_key(key, Some(*slot)).await;
        println!(
            "  Slot #{slot} ({}) -> ok={} http={} ws={} latency={:?}ms msg={}",
            mask_api_key(key),
            res.ok,
            res.http_ok,
            res.ws_setup_ok,
            res.latency_ms,
            res.message
        );
        assert!(res.ok, "Key slot #{slot} failed test_api_key: {}", res.message);
        pool.set_slot_key(*slot, key.clone(), Some(format!("TestKey #{slot}")), Some(true))
            .unwrap();
    }

    let temp_dir = std::env::temp_dir().join(format!("kotha-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let vault = Arc::new(AudioVault::new(temp_dir.join("vault")).unwrap());
    let en_wav = temp_dir.join("en.wav");
    let bn_wav = temp_dir.join("bn.wav");

    synthesize_speech_wav(
        "en-us",
        "Hello Kotha, please send a message on WhatsApp to Antigravity using Gemini Transcribe Live One.",
        &en_wav,
    );
    synthesize_speech_wav(
        "bn",
        "হ্যালো কথা, আজকের মিটিং কেমন চলছে?",
        &bn_wav,
    );

    let (_, en_pcm) = read_wav_pcm16(&en_wav).unwrap();
    let (_, bn_pcm) = read_wav_pcm16(&bn_wav).unwrap();
    let pool_arc = Arc::new(Mutex::new(pool));

    // Test 2: Live streaming SMART + Manual VAD + Custom Vocabulary (English)
    println!("\n=== [2/7] Live streaming SMART mode + Manual VAD + CustomVocabulary (English) ===");
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let ev_logger = tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            match ev {
                LiveSessionEvent::InterimTranscript { text, .. } => println!("  [interim] {text}"),
                LiveSessionEvent::FinalTranscript { text, detected_language } => {
                    println!("  [final {:?}] {text}", detected_language)
                }
                LiveSessionEvent::Recovering { reason, from_slot, to_slot } => {
                    println!("  [recovering K{from_slot}->K{to_slot}] {reason}")
                }
                LiveSessionEvent::Warning { message } => println!("  [warn] {message}"),
                _ => {}
            }
        }
    });

    let opts = LiveSessionOptions {
        setup: SessionSetupOptions {
            mode: TranscriptionMode::Smart,
            vad_mode: VadMode::Manual,
            custom_vocabulary: vec!["Kotha".into(), "WhatsApp".into(), "Antigravity".into()],
            ..Default::default()
        },
        debug_drop_after_bytes: None,
        final_pass: false,
    };
    let session = LiveSession::start(pool_arc.clone(), None, vault.clone(), opts, Some(ev_tx)).unwrap();
    for chunk in en_pcm.chunks(TARGET_CHUNK_BYTES) {
        session.push_pcm16le(chunk);
        tokio::time::sleep(Duration::from_millis(90)).await;
    }
    let out_smart = session.finish().await.expect("SMART live session failed");
    println!(
        "  OUTCOME (SMART): slot=K{} dur={}ms rms={:.1}dBFS recovered={} fallback={} lang={:?} text=\"{}\"",
        out_smart.api_key_slot,
        out_smart.duration_ms,
        out_smart.rms_dbfs,
        out_smart.session_recovered,
        out_smart.used_replay_fallback,
        out_smart.detected_language,
        out_smart.transcript
    );
    assert!(!out_smart.transcript.trim().is_empty(), "SMART transcript was empty!");
    assert!(out_smart.wav_path.exists(), "Local WAV file was not saved!");

    // Test 3: VERBATIM + Auto VAD
    println!("\n=== [3/7] Live streaming VERBATIM mode + Auto VAD (English) ===");
    let opts_verb = LiveSessionOptions {
        setup: SessionSetupOptions {
            mode: TranscriptionMode::Verbatim,
            vad_mode: VadMode::Auto,
            custom_vocabulary: vec!["Kotha".into(), "WhatsApp".into()],
            ..Default::default()
        },
        debug_drop_after_bytes: None,
        final_pass: false,
    };
    let session_v = LiveSession::start(pool_arc.clone(), None, vault.clone(), opts_verb, None).unwrap();
    for chunk in en_pcm.chunks(TARGET_CHUNK_BYTES) {
        session_v.push_pcm16le(chunk);
        tokio::time::sleep(Duration::from_millis(85)).await;
    }
    let out_verb = session_v.finish().await.expect("VERBATIM live session failed");
    println!("  OUTCOME (VERBATIM): slot=K{} text=\"{}\"", out_verb.api_key_slot, out_verb.transcript);
    assert!(!out_verb.transcript.trim().is_empty(), "VERBATIM transcript was empty!");

    // Test 4: Bangla speech streaming
    println!("\n=== [4/7] Live streaming Bangla speech (SMART + Manual VAD) ===");
    let opts_bn = LiveSessionOptions {
        setup: SessionSetupOptions {
            mode: TranscriptionMode::Smart,
            vad_mode: VadMode::Manual,
            ..Default::default()
        },
        debug_drop_after_bytes: None,
        final_pass: false,
    };
    let session_bn = LiveSession::start(pool_arc.clone(), None, vault.clone(), opts_bn, None).unwrap();
    for chunk in bn_pcm.chunks(TARGET_CHUNK_BYTES) {
        session_bn.push_pcm16le(chunk);
        tokio::time::sleep(Duration::from_millis(90)).await;
    }
    let out_bn = session_bn.finish().await.expect("Bangla live session failed");
    println!(
        "  OUTCOME (BANGLA): slot=K{} lang={:?} text=\"{}\"",
        out_bn.api_key_slot, out_bn.detected_language, out_bn.transcript
    );
    assert!(!out_bn.transcript.trim().is_empty(), "Bangla transcript was empty!");

    // Test 5: Invalid Key #1 automatic failover to Key #2
    println!("\n=== [5/7] 5-Key Automatic Failover (Bad Key #1 -> Healthy Key #2) ===");
    let mut failover_pool = ApiKeyPool::new();
    failover_pool.strategy = RotationStrategy::Priority;
    failover_pool
        .set_slot_key(1, "AQ.INVALID_KEY_SHOULD_FAILOVER_00000".into(), None, Some(true))
        .unwrap();
    for (slot, key) in &keys {
        if *slot >= 2 {
            failover_pool.set_slot_key(*slot, key.clone(), None, Some(true)).unwrap();
        }
    }
    let failover_arc = Arc::new(Mutex::new(failover_pool));
    let session_fo = LiveSession::start(
        failover_arc.clone(),
        None,
        vault.clone(),
        LiveSessionOptions::default(),
        None,
    )
    .unwrap();
    for chunk in en_pcm.chunks(TARGET_CHUNK_BYTES) {
        session_fo.push_pcm16le(chunk);
        tokio::time::sleep(Duration::from_millis(85)).await;
    }
    let out_fo = session_fo.finish().await.expect("Failover session failed");
    println!(
        "  OUTCOME (FAILOVER): slot=K{} text=\"{}\"",
        out_fo.api_key_slot, out_fo.transcript
    );
    assert!(out_fo.api_key_slot >= 2, "Expected failover off slot #1");
    assert!(!out_fo.transcript.trim().is_empty(), "Failover transcript was empty!");

    // Test 6: Mid-session WebSocket drop + automatic PCM replay recovery
    println!("\n=== [6/7] Mid-session Disconnect + Automatic PCM Replay Recovery ===");
    let (rec_tx, mut rec_rx) = mpsc::unbounded_channel();
    let rec_logger = tokio::spawn(async move {
        while let Some(ev) = rec_rx.recv().await {
            if let LiveSessionEvent::Recovering { reason, from_slot, to_slot } = ev {
                println!("  [recovery event] K{from_slot} -> K{to_slot}: {reason}");
            }
        }
    });
    let opts_drop = LiveSessionOptions {
        setup: SessionSetupOptions {
            mode: TranscriptionMode::Smart,
            vad_mode: VadMode::Manual,
            custom_vocabulary: vec!["Kotha".into(), "WhatsApp".into(), "Antigravity".into()],
            ..Default::default()
        },
        debug_drop_after_bytes: Some(25_600), // drop ~0.8s into speech
        final_pass: false,
    };
    let session_rec = LiveSession::start(pool_arc.clone(), None, vault.clone(), opts_drop, Some(rec_tx)).unwrap();
    for chunk in en_pcm.chunks(TARGET_CHUNK_BYTES) {
        session_rec.push_pcm16le(chunk);
        tokio::time::sleep(Duration::from_millis(90)).await;
    }
    let out_rec = session_rec.finish().await.expect("Mid-session recovery failed");
    println!(
        "  OUTCOME (RECOVERY): recovered={} slot=K{} text=\"{}\"",
        out_rec.session_recovered, out_rec.api_key_slot, out_rec.transcript
    );
    assert!(out_rec.session_recovered, "Expected session_recovered == true");
    assert!(!out_rec.transcript.trim().is_empty(), "Recovered transcript was empty!");

    // Test 7: Re-transcribing saved WAV from Audio Vault
    println!("\n=== [7/7] Re-transcribing saved WAV from Audio Vault ===");
    let replay = transcribe_saved_wav(
        pool_arc.clone(),
        None,
        &out_smart.wav_path,
        &SessionSetupOptions {
            custom_vocabulary: vec!["Kotha".into(), "WhatsApp".into(), "Antigravity".into()],
            ..Default::default()
        },
        None,
    )
    .await
    .expect("Vault WAV replay failed");
    println!(
        "  OUTCOME (VAULT REPLAY): slot=K{} latency={}ms text=\"{}\"",
        replay.api_key_slot, replay.latency_ms, replay.transcript
    );
    assert!(!replay.transcript.trim().is_empty(), "Vault replay transcript was empty!");

    drop(ev_logger);
    drop(rec_logger);
    let _ = std::fs::remove_dir_all(&temp_dir);
    println!("\nALL 7 LIVE GEMINI-TRANSCRIBE-LIVE-1 TESTS PASSED!");
}
