//! Opens files written by the released 2.4.0 code (see `fixtures/v2.4.0`) with this version.

use kotha_core::{ApiKeyPool, AppConfig, AudioVault, KeyHealth, TranscriptionMode};
use std::path::{Path, PathBuf};

const KEY: &str = "AIzaFixtureNotARealKey0000000000000001";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for file in std::fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        let target = to.join(file.file_name());
        if file.file_type().unwrap().is_dir() {
            copy_dir(&file.path(), &target);
        } else {
            std::fs::copy(file.path(), target).unwrap();
        }
    }
}

fn old_data() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v2.4.0"),
        &root,
    );
    (dir, root)
}

#[test]
fn settings_survive() {
    let (_dir, root) = old_data();
    let path = root.join("config.json");
    for _ in 0..2 {
        let cfg = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(cfg.push_to_talk_shortcut, "F8");
        assert_eq!(cfg.toggle_shortcut, "Right Ctrl+Right Alt");
        assert!(cfg.custom_vocabulary.iter().any(|w| w == "সাকিব"));
        assert_eq!(cfg.apply_snippets("my site"), "https://sakibulhasan.bd");
        assert_eq!(cfg.audio_vault_retention_days, 0);
        assert!(cfg.has_seen_onboarding);
        assert_eq!(cfg.transcription_mode, TranscriptionMode::Verbatim);
        assert!(cfg.final_pass_enabled);
        cfg.save_to_file(&path).unwrap();
    }
}

#[test]
fn keys_survive_and_are_encrypted_on_windows() {
    let (_dir, root) = old_data();
    let path = root.join("keys.json");
    let pool = ApiKeyPool::load_or_default(&path).unwrap();
    assert_eq!(pool.needs_sealing(), cfg!(windows));
    pool.save_to_file(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap().contains(KEY), !cfg!(windows));

    let again = ApiKeyPool::load_or_default(&path).unwrap();
    assert!(!again.needs_sealing());
    assert_eq!(again.slots[0].key, KEY);
    assert_eq!(again.slots[0].label, "Main");
    assert_eq!(again.slots[0].health, KeyHealth::Healthy);
    assert!(!again.slots[2].enabled);
    assert!(!again.slots[2].key.is_empty());
}

#[test]
fn recordings_survive() {
    let (_dir, root) = old_data();
    let vault = AudioVault::new(root.join("vault")).unwrap();
    assert_eq!(vault.recover_orphans().unwrap(), 0);
    let entries = vault.list_entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].transcript, "আজকে meeting আছে");
    assert!(vault.wav_path(&entries[0].wav_filename).exists());
    // Choosing another folder afterwards must not lose the old recordings.
    vault.set_custom_dir(Some(&root.join("new folder"))).unwrap();
    assert!(vault.wav_path(&entries[0].wav_filename).exists());
}
