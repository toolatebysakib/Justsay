use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig, StreamError};
use kotha_core::{compute_pcm_levels, TARGET_CHUNK_SAMPLES, TARGET_SAMPLE_RATE_HZ};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const LEVEL_BANDS: usize = 24;
const LEVEL_EMIT_INTERVAL_MS: u64 = 28; // ~35 fps
const LEVEL_WINDOW_SAMPLES: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevelsPayload {
    pub rms: f32,
    pub bands: Vec<f32>,
    pub bars: Vec<f32>,
}

pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok());

    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for dev in devices {
        if let Ok(name) = dev.name() {
            let is_default = default_name.as_deref() == Some(name.as_str());
            out.push(AudioDeviceInfo {
                id: name.clone(),
                name,
                is_default,
            });
        }
    }
    out
}

/// Downmix interleaved multi-channel f32 samples into mono f32 samples.
pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 0 || interleaved.is_empty() {
        return Vec::new();
    }
    if channels == 1 {
        return interleaved.to_vec();
    }
    let frames = interleaved.len() / channels;
    let mut mono = Vec::with_capacity(frames);
    let inv = 1.0f32 / channels as f32;
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum * inv);
    }
    mono
}

/// Streaming linear-interpolation resampler converting mono `f32` audio at `src_rate_hz`
/// into `i16` PCM samples at `dst_rate_hz` (16_000 Hz).
pub struct LinearResampler {
    src_rate_hz: u32,
    dst_rate_hz: u32,
    step: f64,
    pos: f64,
    pending: Vec<f32>,
}

impl LinearResampler {
    pub fn new(src_rate_hz: u32, dst_rate_hz: u32) -> Self {
        let src = src_rate_hz.max(1);
        let dst = dst_rate_hz.max(1);
        Self {
            src_rate_hz: src,
            dst_rate_hz: dst,
            step: src as f64 / dst as f64,
            pos: 0.0,
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, mono: &[f32]) -> Vec<i16> {
        if mono.is_empty() {
            return Vec::new();
        }
        if self.src_rate_hz == self.dst_rate_hz {
            return mono.iter().copied().map(f32_to_i16).collect();
        }

        self.pending.extend_from_slice(mono);
        let est = ((self.pending.len() as f64) / self.step).ceil() as usize + 1;
        let mut out = Vec::with_capacity(est);

        while self.pos + 1.0 < self.pending.len() as f64 {
            let idx = self.pos.floor() as usize;
            let frac = (self.pos - idx as f64) as f32;
            let s0 = self.pending[idx];
            let s1 = self.pending[idx + 1];
            let sample = s0 + (s1 - s0) * frac;
            out.push(f32_to_i16(sample));
            self.pos += self.step;
        }

        let consumed = (self.pos.floor() as usize).min(self.pending.len());
        if consumed > 0 {
            self.pending.drain(0..consumed);
            self.pos -= consumed as f64;
        }

        out
    }

    /// Emit any remaining final sample when capture ends cleanly.
    pub fn flush(&mut self) -> Vec<i16> {
        if self.src_rate_hz == self.dst_rate_hz {
            self.pending.clear();
            return Vec::new();
        }
        let mut out = Vec::new();
        if !self.pending.is_empty() && (self.pos.floor() as usize) < self.pending.len() {
            let idx = self.pos.floor() as usize;
            out.push(f32_to_i16(self.pending[idx]));
        }
        self.pending.clear();
        self.pos = 0.0;
        out
    }
}

#[inline]
fn f32_to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

struct CapturePipeline<F1, F2>
where
    F1: FnMut(&[u8]) + Send + 'static,
    F2: FnMut(AudioLevelsPayload) + Send + 'static,
{
    channels: usize,
    resampler: LinearResampler,
    pcm_accum: Vec<i16>,
    level_window: Vec<i16>,
    last_level_emit: Instant,
    on_pcm_chunk: F1,
    on_levels: F2,
}

impl<F1, F2> CapturePipeline<F1, F2>
where
    F1: FnMut(&[u8]) + Send + 'static,
    F2: FnMut(AudioLevelsPayload) + Send + 'static,
{
    fn new(sample_rate_hz: u32, channels: usize, on_pcm_chunk: F1, on_levels: F2) -> Self {
        Self {
            channels: channels.max(1),
            resampler: LinearResampler::new(sample_rate_hz, TARGET_SAMPLE_RATE_HZ),
            pcm_accum: Vec::with_capacity(TARGET_CHUNK_SAMPLES * 2),
            level_window: Vec::with_capacity(LEVEL_WINDOW_SAMPLES * 2),
            last_level_emit: Instant::now() - Duration::from_millis(LEVEL_EMIT_INTERVAL_MS),
            on_pcm_chunk,
            on_levels,
        }
    }

    fn process_interleaved_f32(&mut self, interleaved: &[f32]) {
        if interleaved.is_empty() {
            return;
        }
        let mono = downmix_to_mono(interleaved, self.channels);
        let resampled = self.resampler.push(&mono);
        self.push_resampled(&resampled);
    }

    fn push_resampled(&mut self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        self.pcm_accum.extend_from_slice(samples);

        // Emit exact 100ms chunks (1600 i16 samples = 3200 bytes PCM16LE)
        while self.pcm_accum.len() >= TARGET_CHUNK_SAMPLES {
            let chunk: Vec<i16> = self.pcm_accum.drain(0..TARGET_CHUNK_SAMPLES).collect();
            let bytes = i16_slice_to_le_bytes(&chunk);
            (self.on_pcm_chunk)(&bytes);
        }

        // Maintain recent sliding window for ~35fps level visualization
        self.level_window.extend_from_slice(samples);
        if self.level_window.len() > LEVEL_WINDOW_SAMPLES {
            let excess = self.level_window.len() - LEVEL_WINDOW_SAMPLES;
            self.level_window.drain(0..excess);
        }

        if self.last_level_emit.elapsed() >= Duration::from_millis(LEVEL_EMIT_INTERVAL_MS)
            && !self.level_window.is_empty()
        {
            self.last_level_emit = Instant::now();
            let (rms, bands) = compute_pcm_levels(&self.level_window, LEVEL_BANDS);
            let bars = bands.clone();
            (self.on_levels)(AudioLevelsPayload { rms, bands, bars });
        }
    }

    fn flush_remaining(&mut self) {
        let tail = self.resampler.flush();
        if !tail.is_empty() {
            self.pcm_accum.extend_from_slice(&tail);
        }
        while self.pcm_accum.len() >= TARGET_CHUNK_SAMPLES {
            let chunk: Vec<i16> = self.pcm_accum.drain(0..TARGET_CHUNK_SAMPLES).collect();
            let bytes = i16_slice_to_le_bytes(&chunk);
            (self.on_pcm_chunk)(&bytes);
        }
        if !self.pcm_accum.is_empty() {
            let chunk: Vec<i16> = self.pcm_accum.drain(..).collect();
            let bytes = i16_slice_to_le_bytes(&chunk);
            (self.on_pcm_chunk)(&bytes);
        }
    }
}

fn i16_slice_to_le_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub struct AudioCapture {
    stop_flag: Arc<AtomicBool>,
    stop_tx: Option<mpsc::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl AudioCapture {
    /// `on_device_lost` runs once if the microphone disappears while recording.
    pub fn start<F1, F2, F3>(
        preferred_device: Option<String>,
        on_pcm_chunk: F1,
        on_levels: F2,
        on_device_lost: F3,
    ) -> Result<Self, String>
    where
        F1: FnMut(&[u8]) + Send + 'static,
        F2: FnMut(AudioLevelsPayload) + Send + 'static,
        F3: FnOnce() + Send + 'static,
    {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_flag_worker = stop_flag.clone();

        let worker = std::thread::Builder::new()
            .name("kotha-mic-capture".into())
            .spawn(move || {
                let host = cpal::default_host();
                let device = match preferred_device
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(wanted) => host
                        .input_devices()
                        .ok()
                        .and_then(|mut devs| {
                            devs.find(|d| d.name().ok().as_deref() == Some(wanted))
                        })
                        .or_else(|| host.default_input_device()),
                    None => host.default_input_device(),
                };

                let Some(device) = device else {
                    let _ = ready_tx.send(Err(
                        "No microphone input device found on this system.".to_string(),
                    ));
                    return;
                };

                let supported = match device.default_input_config() {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!(
                            "Failed to read default microphone configuration: {e}"
                        )));
                        return;
                    }
                };

                let sample_format = supported.sample_format();
                let stream_config: StreamConfig = supported.into();
                let src_rate = stream_config.sample_rate.0;
                let channels = stream_config.channels as usize;

                let pipeline = Arc::new(std::sync::Mutex::new(CapturePipeline::new(
                    src_rate,
                    channels,
                    on_pcm_chunk,
                    on_levels,
                )));

                let mut on_device_lost = Some(on_device_lost);
                let err_fn = move |err| {
                    tracing::warn!("cpal input stream error: {err}");
                    if matches!(err, StreamError::DeviceNotAvailable) {
                        if let Some(notify) = on_device_lost.take() {
                            notify();
                        }
                    }
                };

                let stream_result = match sample_format {
                    SampleFormat::F32 => {
                        let p = pipeline.clone();
                        let sf = stop_flag_worker.clone();
                        device.build_input_stream(
                            &stream_config,
                            move |data: &[f32], _| {
                                if sf.load(Ordering::Relaxed) {
                                    return;
                                }
                                if let Ok(mut guard) = p.lock() {
                                    guard.process_interleaved_f32(data);
                                }
                            },
                            err_fn,
                            None,
                        )
                    }
                    SampleFormat::I16 => {
                        let p = pipeline.clone();
                        let sf = stop_flag_worker.clone();
                        device.build_input_stream(
                            &stream_config,
                            move |data: &[i16], _| {
                                if sf.load(Ordering::Relaxed) {
                                    return;
                                }
                                let floats: Vec<f32> =
                                    data.iter().map(|&s| s as f32 / 32768.0).collect();
                                if let Ok(mut guard) = p.lock() {
                                    guard.process_interleaved_f32(&floats);
                                }
                            },
                            err_fn,
                            None,
                        )
                    }
                    SampleFormat::U16 => {
                        let p = pipeline.clone();
                        let sf = stop_flag_worker.clone();
                        device.build_input_stream(
                            &stream_config,
                            move |data: &[u16], _| {
                                if sf.load(Ordering::Relaxed) {
                                    return;
                                }
                                let floats: Vec<f32> = data
                                    .iter()
                                    .map(|&s| (s as f32 - 32768.0) / 32768.0)
                                    .collect();
                                if let Ok(mut guard) = p.lock() {
                                    guard.process_interleaved_f32(&floats);
                                }
                            },
                            err_fn,
                            None,
                        )
                    }
                    SampleFormat::I32 => {
                        let p = pipeline.clone();
                        let sf = stop_flag_worker.clone();
                        device.build_input_stream(
                            &stream_config,
                            move |data: &[i32], _| {
                                if sf.load(Ordering::Relaxed) {
                                    return;
                                }
                                let floats: Vec<f32> = data
                                    .iter()
                                    .map(|&s| (s as f64 / i32::MAX as f64) as f32)
                                    .collect();
                                if let Ok(mut guard) = p.lock() {
                                    guard.process_interleaved_f32(&floats);
                                }
                            },
                            err_fn,
                            None,
                        )
                    }
                    SampleFormat::F64 => {
                        let p = pipeline.clone();
                        let sf = stop_flag_worker.clone();
                        device.build_input_stream(
                            &stream_config,
                            move |data: &[f64], _| {
                                if sf.load(Ordering::Relaxed) {
                                    return;
                                }
                                let floats: Vec<f32> = data.iter().map(|&s| s as f32).collect();
                                if let Ok(mut guard) = p.lock() {
                                    guard.process_interleaved_f32(&floats);
                                }
                            },
                            err_fn,
                            None,
                        )
                    }
                    other => {
                        let _ = ready_tx.send(Err(format!(
                            "Unsupported microphone sample format: {other}"
                        )));
                        return;
                    }
                };

                let stream = match stream_result {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!(
                            "Unable to open microphone input stream: {e}"
                        )));
                        return;
                    }
                };

                if let Err(e) = stream.play() {
                    let _ = ready_tx.send(Err(format!(
                        "Unable to start microphone playback stream: {e}"
                    )));
                    return;
                }

                let _ = ready_tx.send(Ok(()));

                // Keep stream alive on this dedicated thread until stopped
                let _ = stop_rx.recv();
                stop_flag_worker.store(true, Ordering::SeqCst);
                let _ = stream.pause();
                drop(stream);

                if let Ok(mut guard) = pipeline.lock() {
                    guard.flush_remaining();
                };
            })
            .map_err(|e| format!("Failed to spawn microphone thread: {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                stop_tx: Some(stop_tx),
                worker: Some(worker),
            }),
            Ok(Err(err)) => {
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = stop_tx.send(());
                // The audio driver is stuck, so waiting for the thread could freeze dictation for
                // good. It ends by itself once the driver answers.
                drop(worker);
                Err("The microphone did not start. Check it in Windows sound settings.".to_string())
            }
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kotha_core::TARGET_CHUNK_BYTES;
    use std::f32::consts::PI;

    #[test]
    fn downmix_stereo_and_quad_to_mono() {
        let stereo = [0.5f32, -0.5, 0.2, 0.6, -0.4, -0.8];
        let mono = downmix_to_mono(&stereo, 2);
        assert_eq!(mono.len(), 3);
        assert!((mono[0] - 0.0).abs() < 1e-6);
        assert!((mono[1] - 0.4).abs() < 1e-6);
        assert!((mono[2] - (-0.6)).abs() < 1e-6);

        let quad = [0.4f32, 0.4, 0.8, 0.8, 0.0, 0.0, 0.0, 0.0];
        let mono4 = downmix_to_mono(&quad, 4);
        assert_eq!(mono4.len(), 2);
        assert!((mono4[0] - 0.6).abs() < 1e-6);
        assert!((mono4[1] - 0.0).abs() < 1e-6);

        assert_eq!(downmix_to_mono(&[0.25, -0.75], 1), vec![0.25, -0.75]);
    }

    #[test]
    fn resampler_48khz_to_16khz_produces_exact_16khz_samples() {
        let mut resampler = LinearResampler::new(48_000, TARGET_SAMPLE_RATE_HZ);
        let freq = 440.0f32;
        let mut total_out = Vec::new();

        // Simulate 100 consecutive 10ms callbacks (480 samples per callback = 48,000 samples = 1.0s)
        for chunk_idx in 0..100 {
            let mut block = Vec::with_capacity(480);
            for j in 0..480 {
                let n = chunk_idx * 480 + j;
                let t = n as f32 / 48_000.0;
                block.push(0.5 * (2.0 * PI * freq * t).sin());
            }
            total_out.extend(resampler.push(&block));
        }

        assert_eq!(total_out.len(), 16_000);

        // Verify the resampled 440 Hz sine retains full amplitude and clean waveform shape
        let peak = total_out.iter().map(|s| s.abs()).max().unwrap_or(0);
        assert!(peak > 15_000 && peak <= 16_500, "unexpected peak: {peak}");
    }

    #[test]
    fn resampler_44100hz_to_16khz_maintains_streaming_phase() {
        let mut resampler = LinearResampler::new(44_100, TARGET_SAMPLE_RATE_HZ);
        let mut out = Vec::new();

        // Push 1 second of linear ramp in 441-sample blocks
        for b in 0..100 {
            let block: Vec<f32> = (0..441)
                .map(|j| ((b * 441 + j) as f32) / 44_100.0 * 0.8)
                .collect();
            out.extend(resampler.push(&block));
        }
        out.extend(resampler.flush());

        // 1 second at 16kHz -> ~16,000 samples
        assert!((out.len() as isize - 16_000).abs() <= 2, "len={}", out.len());
        // Ramp should be monotonically non-decreasing without callback boundary glitches
        for pair in out.windows(2) {
            assert!(
                pair[1] >= pair[0],
                "discontinuity in streaming resampler: {} -> {}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn pipeline_emits_3200_byte_100ms_chunks_and_24_band_levels() {
        let chunks = Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
        let levels = Arc::new(std::sync::Mutex::new(Vec::<AudioLevelsPayload>::new()));

        let chunks_cb = chunks.clone();
        let levels_cb = levels.clone();
        let mut pipe = CapturePipeline::new(
            48_000,
            2,
            move |bytes| {
                chunks_cb.lock().unwrap().push(bytes.to_vec());
            },
            move |lvl| {
                levels_cb.lock().unwrap().push(lvl);
            },
        );

        // 250ms of 48kHz stereo = 12,000 frames = 24,000 interleaved samples -> 4,000 mono 16kHz samples
        let mut interleaved = Vec::with_capacity(24_000);
        for i in 0..12_000 {
            let val = 0.3 * (2.0 * PI * 300.0 * (i as f32 / 48_000.0)).sin();
            interleaved.push(val);
            interleaved.push(val);
        }
        pipe.process_interleaved_f32(&interleaved);
        pipe.flush_remaining();

        let recorded = chunks.lock().unwrap();
        // 4,000 samples = 2 full 1600-sample (3200-byte) chunks + 1 trailing 800-sample (1600-byte) chunk
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0].len(), TARGET_CHUNK_BYTES);
        assert_eq!(recorded[1].len(), TARGET_CHUNK_BYTES);
        assert_eq!(recorded[2].len(), 1600);

        let emitted_lvls = levels.lock().unwrap();
        assert!(!emitted_lvls.is_empty());
        assert_eq!(emitted_lvls[0].bands.len(), 24);
        assert!(emitted_lvls[0].rms > 0.0);
    }
}
