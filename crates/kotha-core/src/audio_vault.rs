use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::{KothaError, Result};
use crate::protocol::{TranscriptionMode, TARGET_CHANNELS, TARGET_SAMPLE_RATE_HZ};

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
}

impl AudioVault {
    pub fn new(root_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(root_dir.join("recordings"))?;
        Ok(Self { root_dir })
    }

    pub fn recordings_dir(&self) -> PathBuf {
        self.root_dir.join("recordings")
    }

    fn index_path(&self) -> PathBuf {
        self.root_dir.join("vault.json")
    }

    pub fn allocate_recording_path(&self, id: &str) -> (String, PathBuf) {
        let filename = format!("{id}.wav");
        let path = self.recordings_dir().join(&filename);
        (filename, path)
    }

    pub fn wav_path(&self, wav_filename: &str) -> PathBuf {
        self.recordings_dir().join(wav_filename)
    }

    pub fn list_entries(&self) -> Result<Vec<VaultEntry>> {
        let path = self.index_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(path)?;
        let mut idx: VaultIndex = serde_json::from_str(&raw)?;
        idx.entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(idx.entries)
    }

    fn save_entries(&self, entries: &[VaultEntry]) -> Result<()> {
        let idx = VaultIndex {
            entries: entries.to_vec(),
        };
        let raw = serde_json::to_string_pretty(&idx)?;
        std::fs::write(self.index_path(), raw)?;
        Ok(())
    }

    pub fn upsert_entry(&self, entry: VaultEntry) -> Result<()> {
        let mut entries = self.list_entries()?;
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

    pub fn delete_entry(&self, id: &str) -> Result<bool> {
        let mut entries = self.list_entries()?;
        let mut removed_wav = None;
        entries.retain(|e| {
            if e.id == id {
                removed_wav = Some(e.wav_filename.clone());
                false
            } else {
                true
            }
        });
        if let Some(wav) = removed_wav {
            let p = self.wav_path(&wav);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
            self.save_entries(&entries)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn prune_older_than_days(&self, retention_days: u32) -> Result<usize> {
        if retention_days == 0 {
            return Ok(0);
        }
        let cutoff = Utc::now() - Duration::days(retention_days as i64);
        let mut entries = self.list_entries()?;
        let before = entries.len();
        entries.retain(|e| {
            if e.created_at < cutoff {
                let p = self.wav_path(&e.wav_filename);
                if p.exists() {
                    let _ = std::fs::remove_file(p);
                }
                false
            } else {
                true
            }
        });
        let removed = before - entries.len();
        if removed > 0 {
            self.save_entries(&entries)?;
        }
        Ok(removed)
    }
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
}
