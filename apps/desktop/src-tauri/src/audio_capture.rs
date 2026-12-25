use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig, StreamError};
use kotha_core::{compute_pcm_levels, TARGET_CHUNK_SAMPLES, TARGET_SAMPLE_RATE_HZ};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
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

/// Turns the channels of the microphone into one.
///
/// Averaging is wrong for many real devices: a headset on the left channel of a stereo input loses
/// half its level, and two microphones with opposite polarity cancel each other out.
pub struct MonoMixer {
    channels: usize,
    /// Slowly fading energy of each channel, and of their average.
    energy: Vec<f64>,
    mix_energy: f64,
    /// `None` = average of all channels.
    single: Option<usize>,
}

impl MonoMixer {
    pub fn new(channels: usize) -> Self {
        let channels = channels.max(1);
        Self { channels, energy: vec![0.0; channels], mix_energy: 0.0, single: None }
    }

    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        if self.channels == 1 {
            return interleaved.to_vec();
        }
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return Vec::new();
        }
        let average = |frame: &[f32]| frame.iter().sum::<f32>() / frame.len() as f32;
        let mut now = vec![0.0f64; self.channels];
        let mut mix = 0.0f64;
        for frame in interleaved.chunks_exact(self.channels) {
            for (sum, &x) in now.iter_mut().zip(frame) {
                *sum += (x as f64).powi(2);
            }
            mix += (average(frame) as f64).powi(2);
        }
        // Older sound counts less: at 48 kHz half of its weight is gone after about 0.7 s.
        let keep = 0.5f64.powf(frames as f64 / 32_000.0);
        for (sum, x) in self.energy.iter_mut().zip(&now) {
            *sum = *sum * keep + x;
        }
        self.mix_energy = self.mix_energy * keep + mix;

        let (loudest, &max) = self
            .energy
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .expect("there is at least one channel");
        let mean = self.energy.iter().sum::<f64>() / self.channels as f64;
        let others = (mean * self.channels as f64 - max) / (self.channels - 1) as f64;
        // Below about -70 dBFS there is only noise to judge by.
        if max > frames as f64 * 1e-7 {
            let one_sided = max > others * 16.0;
            let cancelling = self.mix_energy < mean * 0.15;
            let even = max < others * 8.0 && self.mix_energy > mean * 0.3;
            if one_sided || cancelling {
                self.single.get_or_insert(loudest);
                if one_sided {
                    self.single = Some(loudest);
                }
            } else if even {
                self.single = None;
            }
        }
        interleaved
            .chunks_exact(self.channels)
            .map(|frame| match self.single {
                Some(channel) => frame[channel],
                None => average(frame),
            })
            .collect()
    }
}

/// Streaming sample rate converter from `f32` at `src_rate_hz` to `i16` at `dst_rate_hz`.
///
/// Speech contains sound above 8 kHz ("s", "sh", "ছ", "শ"). Those frequencies do not fit into
/// 16 kHz audio and have to be filtered out first. Without the filter they fold back into the
/// speech range as noise, which makes similar consonants hard to tell apart.
pub struct Resampler {
    /// Source and target rate without their common factor.
    up: usize,
    down: usize,
    half: usize,
    /// One filter per possible position between two source samples.
    filters: Vec<Vec<f32>>,
    phase: usize,
    pending: Vec<f32>,
}

impl Resampler {
    pub fn new(src_rate_hz: u32, dst_rate_hz: u32) -> Self {
        let (src, dst) = (src_rate_hz.max(1) as usize, dst_rate_hz.max(1) as usize);
        let gcd = |mut a: usize, mut b: usize| {
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let common = gcd(src, dst);
        let (up, down) = (dst / common, src / common);
        // Passes everything up to 90 % of the highest possible frequency.
        let cutoff = (dst as f64 / src as f64).min(1.0) * 0.95;
        let half = (24.0 / cutoff).ceil() as usize;
        let filters = if up == down {
            Vec::new()
        } else {
            (0..up).map(|phase| Self::filter(phase as f64 / up as f64, cutoff, half)).collect()
        };
        Self { up, down, half, filters, phase: 0, pending: vec![0.0; half - 1] }
    }

    /// Windowed sinc for a sample `offset` (0 to 1) after source sample number `half - 1`.
    fn filter(offset: f64, cutoff: f64, half: usize) -> Vec<f32> {
        use std::f64::consts::PI;
        let taps: Vec<f64> = (0..2 * half)
            .map(|k| {
                let x = k as f64 - (half - 1) as f64 - offset;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * cutoff * x).sin() / (PI * cutoff * x) };
                let w = x / half as f64;
                let window = 0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos();
                sinc * if w.abs() <= 1.0 { window } else { 0.0 }
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter().map(|t| (t / sum) as f32).collect()
    }

    pub fn push(&mut self, mono: &[f32]) -> Vec<i16> {
        if self.up == self.down {
            return mono.iter().copied().map(f32_to_i16).collect();
        }
        self.pending.extend_from_slice(mono);
        let mut out = Vec::with_capacity(mono.len() * self.up / self.down + 1);
        let mut start = 0usize;
        while start + 2 * self.half <= self.pending.len() {
            let sum: f32 = self.pending[start..start + 2 * self.half]
                .iter()
                .zip(&self.filters[self.phase])
                .map(|(x, h)| x * h)
                .sum();
            out.push(f32_to_i16(sum));
            self.phase += self.down;
            start += self.phase / self.up;
            self.phase %= self.up;
        }
        self.pending.drain(..start.min(self.pending.len()));
        out
    }

    /// The last samples, which were still waiting for sound after them.
    pub fn flush(&mut self) -> Vec<i16> {
        let out = if self.up == self.down { Vec::new() } else { self.push(&vec![0.0; self.half]) };
        self.phase = 0;
        self.pending = vec![0.0; self.half - 1];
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
    mixer: MonoMixer,
    resampler: Resampler,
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
            mixer: MonoMixer::new(channels),
            resampler: Resampler::new(sample_rate_hz, TARGET_SAMPLE_RATE_HZ),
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
        let mono = self.mixer.push(interleaved);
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

/// Notices a microphone that delivers no sound at all, so the user hears about it while still
/// speaking. Once anything was heard it stays quiet: some noise filters send pure silence between
/// sentences.
#[derive(Default)]
pub struct SilenceWatch {
    silent_samples: usize,
    heard: bool,
    warned: bool,
}

impl SilenceWatch {
    const WARN_AFTER_SAMPLES: usize = TARGET_SAMPLE_RATE_HZ as usize * 5 / 2;

    /// `Some(true)` when the warning should appear and `Some(false)` when it should go away again.
    pub fn feed(&mut self, pcm16le: &[u8]) -> Option<bool> {
        if self.heard {
            return None;
        }
        if level_dbfs(pcm16le) >= SILENT_MICROPHONE_DBFS {
            self.heard = true;
            return self.warned.then_some(false);
        }
        self.silent_samples += pcm16le.len() / 2;
        if !self.warned && self.silent_samples >= Self::WARN_AFTER_SAMPLES {
            self.warned = true;
            return Some(true);
        }
        None
    }
}

/// Below this level the recording holds no sound at all, not even room noise: the microphone is
/// muted, or Windows does not let the app use it.
pub const SILENT_MICROPHONE_DBFS: f32 = -80.0;

pub fn level_dbfs(pcm16le: &[u8]) -> f32 {
    let count = (pcm16le.len() / 2).max(1) as f64;
    let sum: f64 = pcm16le
        .chunks_exact(2)
        .map(|b| (i16::from_le_bytes([b[0], b[1]]) as f64 / 32_768.0).powi(2))
        .sum();
    (10.0 * (sum / count).max(1e-12).log10()) as f32
}

/// The microphone that is really in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedMicrophone {
    pub name: String,
    /// The chosen microphone is missing or does not work, so the default one took over.
    pub replaced: bool,
}

pub struct AudioCapture {
    stop_flag: Arc<AtomicBool>,
    stop_tx: Option<mpsc::Sender<Duration>>,
    worker: Option<JoinHandle<()>>,
    used: UsedMicrophone,
}

/// The chosen microphone first, then the default one of the system.
fn candidates(preferred: Option<&str>) -> Vec<(cpal::Device, bool)> {
    let host = cpal::default_host();
    let default = host.default_input_device();
    let Some(wanted) = preferred.map(str::trim).filter(|s| !s.is_empty()) else {
        return default.map(|d| (d, false)).into_iter().collect();
    };
    // Listing all devices can take a good part of a second, and the first words are lost meanwhile.
    if let Some(device) = default.as_ref().filter(|d| d.name().ok().as_deref() == Some(wanted)) {
        return vec![(device.clone(), false)];
    }
    let chosen = host
        .input_devices()
        .ok()
        .and_then(|mut all| all.find(|d| d.name().ok().as_deref() == Some(wanted)));
    chosen
        .map(|d| (d, false))
        .into_iter()
        .chain(default.map(|d| (d, true)))
        .collect()
}

fn build_stream<T, F1, F2, E>(
    device: &cpal::Device,
    config: &StreamConfig,
    pipeline: Arc<Mutex<CapturePipeline<F1, F2>>>,
    stop_flag: Arc<AtomicBool>,
    on_error: E,
    to_f32: fn(T) -> f32,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + Send + 'static,
    F1: FnMut(&[u8]) + Send + 'static,
    F2: FnMut(AudioLevelsPayload) + Send + 'static,
    E: FnMut(StreamError) + Send + 'static,
{
    let mut floats = Vec::new();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            if stop_flag.load(Ordering::Relaxed) {
                return;
            }
            floats.clear();
            floats.extend(data.iter().map(|&s| to_f32(s)));
            if let Ok(mut guard) = pipeline.lock() {
                guard.process_interleaved_f32(&floats);
            }
        },
        on_error,
        None,
    )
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
        let (ready_tx, ready_rx) = mpsc::channel::<Result<UsedMicrophone, String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<Duration>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_flag_worker = stop_flag.clone();

        let worker = std::thread::Builder::new()
            .name("kotha-mic-capture".into())
            .spawn(move || {
                // Shared, because a second microphone may have to take over from the first.
                let on_pcm_chunk = Arc::new(Mutex::new(on_pcm_chunk));
                let on_levels = Arc::new(Mutex::new(on_levels));
                let on_device_lost = Arc::new(Mutex::new(Some(on_device_lost)));

                let open = |device: &cpal::Device| {
                    let supported = device.default_input_config().map_err(|e| {
                        tracing::warn!("Failed to read default microphone configuration: {e}");
                        "Microphone is not available".to_string()
                    })?;
                    let format = supported.sample_format();
                    let config: StreamConfig = supported.into();
                    let (chunk, levels) = (on_pcm_chunk.clone(), on_levels.clone());
                    let pipeline = Arc::new(Mutex::new(CapturePipeline::new(
                        config.sample_rate.0,
                        config.channels as usize,
                        move |pcm: &[u8]| {
                            if let Ok(mut f) = chunk.lock() {
                                f(pcm);
                            }
                        },
                        move |payload: AudioLevelsPayload| {
                            if let Ok(mut f) = levels.lock() {
                                f(payload);
                            }
                        },
                    )));
                    let lost = on_device_lost.clone();
                    let on_error = move |err: StreamError| {
                        tracing::warn!("cpal input stream error: {err}");
                        if matches!(err, StreamError::DeviceNotAvailable) {
                            if let Some(notify) = lost.lock().ok().and_then(|mut f| f.take()) {
                                notify();
                            }
                        }
                    };
                    let (p, f) = (pipeline.clone(), stop_flag_worker.clone());
                    let stream = match format {
                        SampleFormat::F32 => build_stream(device, &config, p, f, on_error, |s: f32| s),
                        SampleFormat::I16 => {
                            build_stream(device, &config, p, f, on_error, |s: i16| s as f32 / 32_768.0)
                        }
                        SampleFormat::U16 => build_stream(device, &config, p, f, on_error, |s: u16| {
                            (s as f32 - 32_768.0) / 32_768.0
                        }),
                        SampleFormat::I32 => build_stream(device, &config, p, f, on_error, |s: i32| {
                            (s as f64 / i32::MAX as f64) as f32
                        }),
                        SampleFormat::F64 => build_stream(device, &config, p, f, on_error, |s: f64| s as f32),
                        other => return Err(format!("Unsupported microphone sample format: {other}")),
                    }
                    .map_err(|e| {
                        tracing::warn!("Unable to open microphone input stream: {e}");
                        "Microphone is blocked or in use".to_string()
                    })?;
                    stream.play().map_err(|e| {
                        tracing::warn!("Unable to start the microphone stream: {e}");
                        "Microphone is blocked or in use".to_string()
                    })?;
                    Ok((stream, pipeline))
                };

                let mut problem = "No microphone found".to_string();
                let mut opened = None;
                for (device, replaced) in candidates(preferred_device.as_deref()) {
                    match open(&device) {
                        Ok(parts) => {
                            let name = device.name().unwrap_or_default();
                            opened = Some((parts, UsedMicrophone { name, replaced }));
                            break;
                        }
                        Err(e) => problem = e,
                    }
                }
                let Some(((stream, pipeline), used)) = opened else {
                    let _ = ready_tx.send(Err(problem));
                    return;
                };
                let _ = ready_tx.send(Ok(used));

                // Keep stream alive on this dedicated thread until stopped
                // Dropping the sender means the same as asking to stop at once.
                let tail = stop_rx.recv().unwrap_or_default();
                std::thread::sleep(tail);
                stop_flag_worker.store(true, Ordering::SeqCst);
                let _ = stream.pause();
                drop(stream);

                if let Ok(mut guard) = pipeline.lock() {
                    guard.flush_remaining();
                };
            })
            .map_err(|e| format!("Failed to spawn microphone thread: {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(used)) => Ok(Self {
                stop_flag,
                stop_tx: Some(stop_tx),
                worker: Some(worker),
                used,
            }),
            Ok(Err(err)) => {
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = stop_tx.send(Duration::ZERO);
                // The audio driver is stuck, so waiting for the thread could freeze dictation for
                // good. It ends by itself once the driver answers.
                drop(worker);
                Err("The microphone did not start".to_string())
            }
        }
    }

    pub fn used(&self) -> &UsedMicrophone {
        &self.used
    }

    /// Stops at once.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.stop_after(Duration::ZERO);
    }

    /// Records for `tail` longer and then stops. Most people let go of the key while the last
    /// syllable is still on its way.
    pub fn stop_after(&mut self, tail: Duration) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(tail);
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

    fn sine(freq: f32, rate: u32, seconds: f32, level: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|n| level * (2.0 * PI * freq * n as f32 / rate as f32).sin())
            .collect()
    }

    fn stereo(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter().zip(right).flat_map(|(&l, &r)| [l, r]).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn a_dead_microphone_is_noticed_and_a_pause_is_not() {
        let chunk = |level: i16| (0..1600).flat_map(|_| level.to_le_bytes()).collect::<Vec<u8>>();
        let mut watch = SilenceWatch::default();
        let told: Vec<_> = (0..40).filter_map(|_| watch.feed(&chunk(0))).collect();
        assert_eq!(told, vec![true], "one warning, not one per chunk");
        assert_eq!(watch.feed(&chunk(200)), Some(false), "gone as soon as there is sound");
        assert!((0..40).all(|_| watch.feed(&chunk(0)).is_none()));

        let mut watch = SilenceWatch::default();
        assert!(watch.feed(&chunk(200)).is_none());
        assert!((0..40).all(|_| watch.feed(&chunk(0)).is_none()), "a filtered pause");
        assert!((level_dbfs(&chunk(i16::MIN)) - 0.0).abs() < 0.01);
        assert!(level_dbfs(&[]) < SILENT_MICROPHONE_DBFS);
    }

    #[test]
    fn channels_are_averaged_unless_that_would_lose_the_voice() {
        let voice = sine(300.0, 48_000, 0.5, 0.4);
        let silence = vec![0.0; voice.len()];
        let inverted: Vec<f32> = voice.iter().map(|x| -x).collect();
        for (name, input) in [
            ("both", stereo(&voice, &voice)),
            ("left only", stereo(&voice, &silence)),
            ("right only", stereo(&silence, &voice)),
            ("opposite", stereo(&voice, &inverted)),
        ] {
            let mut mixer = MonoMixer::new(2);
            let out: Vec<f32> = input.chunks(960).flat_map(|b| mixer.push(b)).collect();
            assert_eq!(out.len(), voice.len());
            assert!((rms(&out) - rms(&voice)).abs() < 0.01, "{name}: {}", rms(&out));
        }
        assert_eq!(MonoMixer::new(1).push(&[0.25, -0.75]), vec![0.25, -0.75]);
        assert_eq!(MonoMixer::new(4).push(&[0.4, 0.4, 0.8, 0.8]), vec![0.6]);
        assert!(MonoMixer::new(2).push(&[]).is_empty());
    }

    fn resample(input: &[f32], rate: u32, block: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(rate, TARGET_SAMPLE_RATE_HZ);
        let mut out: Vec<i16> = input.chunks(block).flat_map(|b| resampler.push(b)).collect();
        out.extend(resampler.flush());
        out.iter().map(|&s| s as f32 / 32_767.0).collect()
    }

    #[test]
    fn speech_frequencies_pass_and_higher_ones_do_not_fold_back() {
        for rate in [44_100, 48_000, 96_000] {
            for freq in [100.0, 1_000.0, 4_000.0, 6_500.0] {
                let out = resample(&sine(freq, rate, 1.0, 0.5), rate, 480);
                let level = rms(&out[1000..15_000]) / (0.5 / 2f32.sqrt());
                assert!((level - 1.0).abs() < 0.02, "{freq} Hz at {rate}: {level}");
            }
            // The old converter let these through at up to -4 dB.
            for freq in [9_000.0, 10_000.0, 12_000.0, 15_000.0] {
                let out = resample(&sine(freq, rate, 1.0, 0.5), rate, 480);
                let level = rms(&out[1000..15_000]) / (0.5 / 2f32.sqrt());
                assert!(level < 0.002, "{freq} Hz at {rate}: {level}");
            }
        }
    }

    #[test]
    fn length_and_timing_stay_exact_for_any_block_size() {
        for rate in [8_000, 16_000, 22_050, 44_100, 48_000] {
            let input = sine(440.0, rate, 1.0, 0.5);
            let whole = resample(&input, rate, input.len());
            assert!((whole.len() as i64 - 16_000).abs() <= 1, "{rate}: {}", whole.len());
            assert_eq!(whole, resample(&input, rate, 37), "{rate}");
            // No delay: the output is the same sine at the same time.
            for n in (2_000..14_000).step_by(97) {
                let want = 0.5 * (2.0 * PI * 440.0 * n as f32 / 16_000.0).sin();
                assert!((whole[n] - want).abs() < 0.01, "{rate} at {n}");
            }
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
