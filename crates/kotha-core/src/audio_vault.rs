use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use crate::error::{KothaError, Result};
use crate::protocol::{TranscriptionMode, TARGET_CHANNELS, TARGET_SAMPLE_RATE_HZ};
use crate::storage;

const WAV_HEADER_BYTES: u64 = 44;
/// Recordings shorter than this are treated as accidental key taps, not speech.
pub const MIN_KEPT_RECORDING_MS: u64 = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEntry {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub wav_filename: String,
    pub duration_ms: u64,
    pub rms_dbfs: f32,
    pub transcript: String,
    pub detected_language: Option<String>,
    pub mode: TranscriptionMode,
    pub target_app: Option<String>,
    #[serde(default)]
    pub target_app_icon: Option<String>,
    pub insertion_status: String,
    pub api_key_slot: Option<usize>,
    pub session_recovered: bool,
    pub word_count: usize,
    /// The language of the Translate key, so that a second try translates as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_to: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct VaultIndex {
    entries: Vec<VaultEntry>,
}

/// Streaming 16-bit PCM mono WAV writer that preserves valid RIFF headers
/// incrementally so audio is never lost even on sudden termination.
pub struct WavStreamWriter {
    writer: BufWriter<File>,
    path: PathBuf,
    data_bytes: u32,
    sample_rate_hz: u32,
    channels: u16,
    sum_sq: f64,
    sample_count: u64,
    finalized: bool,
}

impl WavStreamWriter {
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        let header = build_wav_header(TARGET_SAMPLE_RATE_HZ, TARGET_CHANNELS, 0);
        writer.write_all(&header)?;
        writer.flush()?;

        Ok(Self {
            writer,
            path: path.to_path_buf(),
            data_bytes: 0,
            sample_rate_hz: TARGET_SAMPLE_RATE_HZ,
            channels: TARGET_CHANNELS,
            sum_sq: 0.0,
            sample_count: 0,
            finalized: false,
        })
    }

    pub fn write_pcm16le(&mut self, bytes: &[u8]) -> Result<()> {
        if self.finalized {
            return Ok(());
        }
        // Ensure even number of bytes for 16-bit samples
        let valid_len = bytes.len() - (bytes.len() % 2);
        let slice = &bytes[..valid_len];
        self.writer.write_all(slice)?;
        self.data_bytes = self.data_bytes.saturating_add(slice.len() as u32);

        for chunk in slice.chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f64 / 32768.0;
            self.sum_sq += s * s;
            self.sample_count += 1;
        }
        Ok(())
    }

    pub fn duration_ms(&self) -> u64 {
        let bytes_per_sec = self.sample_rate_hz as u64 * self.channels as u64 * 2;
        if bytes_per_sec == 0 {
            return 0;
        }
        (self.data_bytes as u64 * 1000) / bytes_per_sec
    }

    pub fn rms_dbfs(&self) -> f32 {
        if self.sample_count == 0 {
            return -96.0;
        }
        let rms = (self.sum_sq / self.sample_count as f64).sqrt();
        if rms <= 1e-6 {
            -96.0
        } else {
            (20.0 * rms.log10()) as f32
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn flush_header(&mut self) -> Result<()> {
        self.writer.flush()?;
        let inner = self.writer.get_mut();
        let header = build_wav_header(self.sample_rate_hz, self.channels, self.data_bytes);
        inner.seek(SeekFrom::Start(0))?;
        inner.write_all(&header)?;
        inner.flush()?;
        inner.seek(SeekFrom::End(0))?;
        Ok(())
    }

    pub fn finalize(mut self) -> Result<(u64, f32)> {
        let duration_ms = self.duration_ms();
        let rms = self.rms_dbfs();
        self.flush_header()?;
        self.finalized = true;
        Ok((duration_ms, rms))
    }
}

impl Drop for WavStreamWriter {
    fn drop(&mut self) {
        if !self.finalized {
            let _ = self.flush_header();
            self.finalized = true;
        }
    }
}

pub fn build_wav_header(sample_rate_hz: u32, channels: u16, data_bytes: u32) -> [u8; 44] {
    let byte_rate = sample_rate_hz * channels as u32 * 2;
    let block_align = channels * 2;
    let riff_size = 36u32.saturating_add(data_bytes);

    let mut hdr = [0u8; 44];
    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&riff_size.to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    hdr[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM format = 1
    hdr[22..24].copy_from_slice(&channels.to_le_bytes());
    hdr[24..28].copy_from_slice(&sample_rate_hz.to_le_bytes());
    hdr[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    hdr[32..34].copy_from_slice(&block_align.to_le_bytes());
    hdr[34..36].copy_from_slice(&16u16.to_le_bytes()); // 16-bit
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    hdr
}

/// Read raw 16-bit mono PCM bytes from a WAV file (parses chunks robustly).
pub fn read_wav_pcm16(path: &Path) -> Result<(u32, Vec<u8>)> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(KothaError::AudioVault(format!(
            "Invalid WAV header in {}",
            path.display()
        )));
    }
    let mut pos = 12usize;
    let mut sample_rate = TARGET_SAMPLE_RATE_HZ;
    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_len = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(chunk_len).min(bytes.len());
        if chunk_id == b"fmt " && chunk_len >= 16 && data_start + 16 <= bytes.len() {
            sample_rate = u32::from_le_bytes([
                bytes[data_start + 4],
                bytes[data_start + 5],
                bytes[data_start + 6],
                bytes[data_start + 7],
            ]);
        } else if chunk_id == b"data" {
            return Ok((sample_rate, bytes[data_start..data_end].to_vec()));
        }
        // Chunks are word-aligned (padded to even byte count)
        let padded = chunk_len + (chunk_len % 2);
        pos = data_start.saturating_add(padded);
    }
    Err(KothaError::AudioVault(format!(
        "No 'data' chunk found in {}",
        path.display()
    )))
}

pub fn compute_pcm16_rms_dbfs(pcm16le: &[u8]) -> f32 {
    let mut sum_sq = 0.0f64;
    let mut count = 0u64;
    for chunk in pcm16le.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f64 / 32768.0;
        sum_sq += s * s;
        count += 1;
    }
    if count == 0 {
        return -96.0;
    }
    let rms = (sum_sq / count as f64).sqrt();
    if rms <= 1e-6 {
        -96.0
    } else {
        (20.0 * rms.log10()) as f32
    }
}

/// Compute `bands` normalized (0.0..=1.0) amplitude bars using a Hann-windowed
/// Goertzel voice-frequency spectrum (120 Hz–4,800 Hz) mirrored symmetrically
/// from center outward with a -52 dBFS noise gate for fluid Wispr-style waves.
pub fn compute_pcm_levels(samples: &[i16], bands: usize) -> (f32, Vec<f32>) {
    if samples.is_empty() || bands == 0 {
        return (0.0, vec![0.0; bands]);
    }

    let window_len = samples.len().min(512);
    let tail = &samples[samples.len() - window_len..];

    let mut total_sq = 0.0f64;
    for &s in tail {
        let v = s as f64 / 32768.0;
        total_sq += v * v;
    }
    let rms_linear = (total_sq / tail.len() as f64).sqrt();
    let rms_dbfs = if rms_linear <= 1e-6 {
        -96.0
    } else {
        20.0 * rms_linear.log10()
    };
    let total_rms = (rms_linear * 4.5).clamp(0.0, 1.0) as f32;

    if rms_dbfs < -52.0 {
        return (0.0, vec![0.0; bands]);
    }

    // Apply Hann window once to reduce spectral leakage
    let mut windowed = Vec::with_capacity(window_len);
    let denom = (window_len.saturating_sub(1)).max(1) as f64;
    for (n, &s) in tail.iter().enumerate() {
        let hann = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * n as f64 / denom).cos());
        windowed.push((s as f64 / 32768.0) * hann);
    }

    // 12 log-spaced vocal bands across 120 Hz .. 4,800 Hz @ 16 kHz sample rate
    const FREQ_BINS_HZ: [f64; 12] = [
        120.0, 175.0, 250.0, 355.0, 500.0, 710.0, 1000.0, 1420.0, 2000.0, 2800.0, 3700.0, 4800.0,
    ];
    let mut bin_levels = [0.0f32; 12];
    let n_f = window_len as f64;

    for (idx, &freq_hz) in FREQ_BINS_HZ.iter().enumerate() {
        let omega = 2.0 * std::f64::consts::PI * freq_hz / TARGET_SAMPLE_RATE_HZ as f64;
        let coeff = 2.0 * omega.cos();
        let mut q1 = 0.0f64;
        let mut q2 = 0.0f64;
        for &x in &windowed {
            let q0 = coeff * q1 - q2 + x;
            q2 = q1;
            q1 = q0;
        }
        let power = (q1 * q1 + q2 * q2 - q1 * q2 * coeff).max(0.0);
        // Normalized amplitude relative to Hann-windowed full scale (0.5 * N / 2)
        let amp = (2.0 * power.sqrt()) / n_f.max(1.0);
        // Log compression + perceptual boost tuned for natural voice levels
        let db = if amp <= 1e-6 { -96.0 } else { 20.0 * amp.log10() };
        let norm = ((db + 56.0) / 42.0).clamp(0.0, 1.0);
        bin_levels[idx] = (norm.powf(0.85) * 0.88 + (total_rms as f64 * 0.18)).clamp(0.0, 1.0) as f32;
    }

    // Mirror spectral energy symmetrically from center outward across `bands` bars
    let mut bars = Vec::with_capacity(bands);
    let half = ((bands as f32 - 1.0) / 2.0).max(1.0);
    for i in 0..bands {
        let center_dist = (i as f32 - half).abs() / half; // 0.0 center .. 1.0 edge
        let bin_pos = center_dist * (FREQ_BINS_HZ.len() as f32 - 1.0);
        let lo = (bin_pos.floor() as usize).min(FREQ_BINS_HZ.len() - 1);
        let hi = (lo + 1).min(FREQ_BINS_HZ.len() - 1);
        let frac = bin_pos - lo as f32;
        let spectral = bin_levels[lo] * (1.0 - frac) + bin_levels[hi] * frac;
        let envelope = 0.62 + 0.38 * (1.0 - center_dist * 0.75);
        bars.push((spectral * envelope).clamp(0.0, 1.0));
    }

    (total_rms, bars)
}

#[derive(Debug, Clone)]
pub struct AudioVault {
    root_dir: PathBuf,
    /// Folder chosen in Settings for new recordings; `None` uses `<root>/recordings`.
    custom_dir: Arc<RwLock<Option<PathBuf>>>,
    /// Serializes every read-modify-write of `vault.json`. Without it, a dictation that
    /// finishes while another entry is being re-transcribed can erase one of the two.
    index_lock: Arc<Mutex<()>>,
}

impl AudioVault {
    pub fn new(root_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(root_dir.join("recordings"))?;
        Ok(Self {
            root_dir,
            custom_dir: Arc::new(RwLock::new(None)),
            index_lock: Arc::new(Mutex::new(())),
        })
    }

    fn default_recordings_dir(&self) -> PathBuf {
        self.root_dir.join("recordings")
    }

    /// Chooses where new recordings are written. Older recordings stay where they are and
    /// remain playable. Returns an error, and changes nothing, if the folder is not writable.
    pub fn set_custom_dir(&self, dir: Option<&Path>) -> Result<()> {
        if let Some(dir) = dir {
            if !dir.is_absolute() {
                return Err(KothaError::AudioVault(
                    "Use a full folder path, for example D:\\Recordings".into(),
                ));
            }
            std::fs::create_dir_all(dir)?;
            let probe = dir.join(format!(".justsay-{}.tmp", uuid::Uuid::new_v4()));
            std::fs::write(&probe, b"")?;
            let _ = std::fs::remove_file(&probe);
        }
        let mut current = self.custom_dir.write().unwrap_or_else(|e| e.into_inner());
        *current = dir.map(Path::to_path_buf);
        Ok(())
    }

    pub fn recordings_dir(&self) -> PathBuf {
        self.custom_dir
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| self.default_recordings_dir())
    }

    fn index_path(&self) -> PathBuf {
        self.root_dir.join("vault.json")
    }

    fn lock_index(&self) -> MutexGuard<'_, ()> {
        self.index_lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn allocate_recording_path(&self, id: &str) -> (String, PathBuf) {
        let filename = format!("{id}.wav");
        let dir = self.recordings_dir();
        // A removed USB drive or deleted folder must not stop dictation.
        let dir = if std::fs::create_dir_all(&dir).is_ok() {
            dir
        } else {
            self.default_recordings_dir()
        };
        let path = dir.join(&filename);
        (self.stored_name(&path, filename), path)
    }

    /// What `VaultEntry::wav_filename` holds: a bare name inside the default folder, or a full
    /// path elsewhere, so recordings stay reachable when the chosen folder changes again.
    fn stored_name(&self, path: &Path, filename: String) -> String {
        if path.parent() == Some(self.default_recordings_dir().as_path()) {
            filename
        } else {
            path.to_string_lossy().into_owned()
        }
    }

    pub fn wav_path(&self, wav_filename: &str) -> PathBuf {
        // Joining a full path replaces the folder, so both stored forms work here.
        self.default_recordings_dir().join(wav_filename)
    }

    pub fn list_entries(&self) -> Result<Vec<VaultEntry>> {
        let _guard = self.lock_index();
        self.read_index()
    }

    fn read_index(&self) -> Result<Vec<VaultEntry>> {
        let path = self.index_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = storage::read_text(&path)?;
        let mut idx: VaultIndex = match serde_json::from_str(&raw) {
            Ok(idx) => idx,
            Err(e) => {
                // One bad entry must not hide the transcripts of all the others.
                if let Some(entries) = readable_entries(&raw) {
                    tracing::warn!("Some Audio Vault entries are unreadable ({e})");
                    storage::backup_damaged(&path)
                        .ok_or_else(|| KothaError::AudioVault("Could not back up the index".into()))?;
                    self.save_entries(&entries)?;
                    return Ok(entries);
                }
                // The WAV files are intact, and `recover_orphans` lists them again.
                tracing::warn!("Audio Vault index is unreadable ({e})");
                storage::set_aside_corrupt(&path);
                return Ok(Vec::new());
            }
        };
        idx.entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(idx.entries)
    }

    fn save_entries(&self, entries: &[VaultEntry]) -> Result<()> {
        let idx = VaultIndex {
            entries: entries.to_vec(),
        };
        let raw = serde_json::to_string_pretty(&idx)?;
        storage::write_atomic(&self.index_path(), raw.as_bytes())
    }

    pub fn upsert_entry(&self, entry: VaultEntry) -> Result<()> {
        let _guard = self.lock_index();
        let mut entries = self.read_index()?;
        if let Some(existing) = entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            entries.insert(0, entry);
        }
        self.save_entries(&entries)
    }

    pub fn get_entry(&self, id: &str) -> Result<Option<VaultEntry>> {
        let entries = self.list_entries()?;
        Ok(entries.into_iter().find(|e| e.id == id))
    }

    /// Removes the audio file first. If it cannot be removed the entry stays listed, so the
    /// app never claims a recording is gone while the audio is still on disk.
    fn remove_audio(&self, wav_filename: &str) -> Result<()> {
        match std::fs::remove_file(self.wav_path(wav_filename)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_entry(&self, id: &str) -> Result<bool> {
        let _guard = self.lock_index();
        let mut entries = self.read_index()?;
        let Some(pos) = entries.iter().position(|e| e.id == id) else {
            return Ok(false);
        };
        self.remove_audio(&entries[pos].wav_filename)?;
        entries.remove(pos);
        self.save_entries(&entries)?;
        Ok(true)
    }

    pub fn prune_older_than_days(&self, retention_days: u32) -> Result<usize> {
        if retention_days == 0 {
            return Ok(0);
        }
        let _guard = self.lock_index();
        let cutoff = Utc::now() - Duration::days(retention_days as i64);
        let mut entries = self.read_index()?;
        let before = entries.len();
        entries.retain(|e| e.created_at >= cutoff || self.remove_audio(&e.wav_filename).is_err());
        let removed = before - entries.len();
        if removed > 0 {
            self.save_entries(&entries)?;
        }
        Ok(removed)
    }

    /// Lists recordings that were written to disk but never reached the index because the app
    /// crashed, the PC lost power, or the index was damaged. Call once at startup, before any
    /// dictation starts. Only files named the way Justsay names them (a UUID) are considered.
    pub fn recover_orphans(&self) -> Result<usize> {
        let _guard = self.lock_index();
        let mut entries = self.read_index()?;
        let known: std::collections::HashSet<String> =
            entries.iter().map(|e| e.id.clone()).collect();

        let mut dirs = vec![self.default_recordings_dir()];
        let current = self.recordings_dir();
        if current != dirs[0] {
            dirs.push(current);
        }

        let mut recovered = 0;
        for dir in dirs {
            let Ok(files) = std::fs::read_dir(&dir) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let name = file.file_name().to_string_lossy().to_string();
                let Some(id) = name.strip_suffix(".wav") else {
                    continue;
                };
                if uuid::Uuid::parse_str(id).is_err() || known.contains(id) {
                    continue;
                }
                match recover_wav(&path) {
                    Ok(Some((created_at, duration_ms, rms_dbfs))) => {
                        entries.push(VaultEntry {
                            id: id.to_string(),
                            created_at,
                            wav_filename: self.stored_name(&path, name.clone()),
                            duration_ms,
                            rms_dbfs,
                            transcript: String::new(),
                            detected_language: None,
                            mode: TranscriptionMode::Smart,
                            target_app: None,
                            target_app_icon: None,
                            insertion_status: "Recovered".into(),
                            api_key_slot: None,
                            session_recovered: true,
                            word_count: 0,
                            translate_to: None,
                        });
                        recovered += 1;
                    }
                    Ok(None) => {
                        let _ = std::fs::remove_file(&path);
                    }
                    Err(e) => tracing::warn!("Could not recover {}: {e}", path.display()),
                }
            }
        }
        if recovered > 0 {
            entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            self.save_entries(&entries)?;
        }
        Ok(recovered)
    }
}

fn readable_entries(raw: &str) -> Option<Vec<VaultEntry>> {
    let index: serde_json::Value = serde_json::from_str(raw).ok()?;
    let mut entries: Vec<VaultEntry> = index
        .get("entries")?
        .as_array()?
        .iter()
        .filter_map(|e| serde_json::from_value(e.clone()).ok())
        .collect();
    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Some(entries)
}

/// Repairs the length fields of a recording whose header was not finalized, then measures it.
/// Returns `None` when the file holds no usable audio.
fn recover_wav(path: &Path) -> Result<Option<(DateTime<Utc>, u64, f32)>> {
    let meta = std::fs::metadata(path)?;
    let data_bytes = meta.len().saturating_sub(WAV_HEADER_BYTES) & !1;
    let bytes_per_sec = TARGET_SAMPLE_RATE_HZ as u64 * TARGET_CHANNELS as u64 * 2;
    let duration_ms = data_bytes * 1000 / bytes_per_sec;
    if duration_ms < MIN_KEPT_RECORDING_MS {
        return Ok(None);
    }
    let created_at = meta.modified().map(DateTime::<Utc>::from)?;
    {
        let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
        let len = data_bytes.min(u32::MAX as u64) as u32;
        file.write_all(&build_wav_header(TARGET_SAMPLE_RATE_HZ, TARGET_CHANNELS, len))?;
        file.flush()?;
    }
    let (_, pcm) = read_wav_pcm16(path)?;
    Ok(Some((created_at, duration_ms, compute_pcm16_rms_dbfs(&pcm))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn wav_writer_and_reader_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.wav");
        let mut writer = WavStreamWriter::create(&path).unwrap();

        // 1600 samples of a simple square-ish signal (~100ms at 16kHz)
        let mut pcm = Vec::with_capacity(3200);
        for i in 0..1600 {
            let val: i16 = if i % 40 < 20 { 8000 } else { -8000 };
            pcm.extend_from_slice(&val.to_le_bytes());
        }
        writer.write_pcm16le(&pcm).unwrap();
        let (dur_ms, rms) = writer.finalize().unwrap();
        assert_eq!(dur_ms, 100);
        assert!(rms > -20.0 && rms < 0.0);

        let (rate, read_back) = read_wav_pcm16(&path).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(read_back, pcm);
    }

    #[test]
    fn vault_upsert_list_delete() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        let (wav_name, wav_path) = vault.allocate_recording_path("rec-1");
        let mut w = WavStreamWriter::create(&wav_path).unwrap();
        w.write_pcm16le(&vec![0u8; 3200]).unwrap();
        w.finalize().unwrap();

        let entry = VaultEntry {
            id: "rec-1".into(),
            created_at: Utc::now(),
            wav_filename: wav_name,
            duration_ms: 100,
            rms_dbfs: -96.0,
            transcript: "হ্যালো কথা".into(),
            detected_language: Some("bn".into()),
            mode: TranscriptionMode::Smart,
            target_app: Some("WhatsApp".into()),
            target_app_icon: None,
            insertion_status: "Inserted".into(),
            api_key_slot: Some(1),
            session_recovered: false,
            word_count: 2,
            translate_to: None,
        };
        vault.upsert_entry(entry).unwrap();
        let items = vault.list_entries().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].transcript, "হ্যালো কথা");

        assert!(vault.delete_entry("rec-1").unwrap());
        assert!(!wav_path.exists());
        assert!(vault.list_entries().unwrap().is_empty());
    }

    #[test]
    fn compute_pcm_levels_shapes_voice_spectrum_and_gates_silence() {
        let silence = vec![0i16; 1600];
        let (silent_rms, silent_levels) = compute_pcm_levels(&silence, 24);
        assert_eq!(silent_rms, 0.0);
        assert_eq!(silent_levels.len(), 24);
        assert!(silent_levels.iter().all(|&v| v == 0.0));

        // 440 Hz tone at 16 kHz, 1600 samples -> should produce symmetric spectrum energy
        let mut tone = Vec::with_capacity(1600);
        for i in 0..1600 {
            let s = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16_000.0).sin() * 12000.0)
                as i16;
            tone.push(s);
        }
        let (tone_rms, levels) = compute_pcm_levels(&tone, 24);
        assert!(tone_rms > 0.25 && tone_rms <= 1.0);
        assert_eq!(levels.len(), 24);
        assert!(levels.iter().any(|&v| v > 0.25));
        assert!(levels.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }

    fn write_recording(vault: &AudioVault, id: &str, ms: usize) -> (String, PathBuf) {
        let (name, path) = vault.allocate_recording_path(id);
        let mut w = WavStreamWriter::create(&path).unwrap();
        w.write_pcm16le(&vec![7u8; ms * 32]).unwrap();
        w.finalize().unwrap();
        (name, path)
    }

    fn entry(id: &str, wav: &str) -> VaultEntry {
        VaultEntry {
            id: id.into(),
            created_at: Utc::now(),
            wav_filename: wav.into(),
            duration_ms: 100,
            rms_dbfs: -20.0,
            transcript: "hello".into(),
            detected_language: None,
            mode: TranscriptionMode::Smart,
            target_app: None,
            target_app_icon: None,
            insertion_status: "Inserted".into(),
            api_key_slot: Some(1),
            session_recovered: false,
            word_count: 1,
            translate_to: None,
        }
    }

    #[test]
    fn concurrent_saves_keep_every_recording() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        std::thread::scope(|scope| {
            for t in 0..8 {
                let vault = vault.clone();
                scope.spawn(move || {
                    for i in 0..10 {
                        vault.upsert_entry(entry(&format!("{t}-{i}"), "x.wav")).unwrap();
                    }
                });
            }
        });
        assert_eq!(vault.list_entries().unwrap().len(), 80);
    }

    #[test]
    fn recordings_left_by_a_crash_are_listed_again_with_full_length() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let (_, path) = write_recording(&vault, &id, 1000);
        // Simulate a crash: the header still says the file is empty.
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[..44].copy_from_slice(&build_wav_header(TARGET_SAMPLE_RATE_HZ, 1, 0));
        std::fs::write(&path, bytes).unwrap();

        let tap = uuid::Uuid::new_v4().to_string();
        let (_, tap_path) = write_recording(&vault, &tap, 50);
        let foreign = vault.recordings_dir().join("my song.wav");
        std::fs::write(&foreign, b"not ours").unwrap();

        assert_eq!(vault.recover_orphans().unwrap(), 1);
        let entries = vault.list_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, id);
        assert_eq!(entries[0].duration_ms, 1000);
        assert_eq!(read_wav_pcm16(&path).unwrap().1.len(), 32_000);
        assert!(!tap_path.exists(), "an accidental tap is not worth listing");
        assert!(foreign.exists(), "files Justsay did not create are left alone");
        assert_eq!(vault.recover_orphans().unwrap(), 0);
    }

    #[test]
    fn damaged_index_is_set_aside_and_rebuilt_from_audio() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        write_recording(&vault, &id, 500);
        std::fs::write(dir.path().join("vault.json"), "{\"entries\": [").unwrap();
        assert!(vault.list_entries().unwrap().is_empty());
        assert_eq!(vault.recover_orphans().unwrap(), 1);
    }

    #[test]
    fn one_bad_entry_does_not_hide_the_other_transcripts() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        vault.upsert_entry(entry("good", "good.wav")).unwrap();
        let index = dir.path().join("vault.json");
        let raw = std::fs::read_to_string(&index).unwrap();
        std::fs::write(&index, raw.replacen('[', "[{\"id\":\"half\"},", 1)).unwrap();
        for _ in 0..2 {
            let entries = vault.list_entries().unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].transcript, "hello");
        }
        let copies = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains("corrupt"))
            .count();
        assert_eq!(copies, 1);
    }

    #[test]
    fn custom_folder_receives_new_recordings_and_old_ones_stay_reachable() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().join("vault")).unwrap();
        let (old_name, old_path) = write_recording(&vault, "old", 300);

        let custom = dir.path().join("picked");
        vault.set_custom_dir(Some(&custom)).unwrap();
        let (new_name, new_path) = write_recording(&vault, "new", 300);
        assert!(new_path.starts_with(&custom));
        vault.set_custom_dir(Some(&dir.path().join("second"))).unwrap();
        assert_eq!(vault.wav_path(&old_name), old_path);
        assert_eq!(vault.wav_path(&new_name), new_path);
        vault.set_custom_dir(Some(&custom)).unwrap();

        assert!(vault.set_custom_dir(Some(Path::new("relative"))).is_err());
        assert_eq!(vault.recordings_dir(), custom);
    }

    #[test]
    fn pruning_removes_only_expired_recordings() {
        let dir = tempdir().unwrap();
        let vault = AudioVault::new(dir.path().to_path_buf()).unwrap();
        let (old_name, old_path) = write_recording(&vault, "old", 300);
        let (new_name, new_path) = write_recording(&vault, "new", 300);
        let mut old = entry("old", &old_name);
        old.created_at = Utc::now() - Duration::days(31);
        vault.upsert_entry(old).unwrap();
        vault.upsert_entry(entry("new", &new_name)).unwrap();
        assert_eq!(vault.prune_older_than_days(30).unwrap(), 1);
        assert!(!old_path.exists());
        assert!(new_path.exists());
    }
}
