//! Microphone capture. The stream lives on its own thread (a `cpal::Stream`
//! cannot move between threads) and is open only while a dictation records.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use flowlocal_engine::SAMPLE_RATE;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

/// Set to a WAV file to dictate from it instead of the microphone (used to
/// walk the app without speaking).
pub const INPUT_WAV_ENV: &str = "FLOWLOCAL_INPUT_WAV";

enum Msg {
    Configure { always_on: bool, device: Option<String> },
    Start { device: Option<String>, always_on: bool, reply: Sender<Result<(), String>> },
    Stop { reply: Sender<Vec<f32>> },
    /// The 16 kHz samples captured so far, from index `from` on.
    Peek { from: usize, reply: Sender<Vec<f32>> },
}

pub struct Recorder {
    tx: Mutex<Sender<Msg>>,
    level: Arc<AtomicU32>,
}

struct Live {
    _stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    device: Option<String>,
    capturing: Arc<AtomicBool>,
}

impl Recorder {
    pub fn spawn() -> Recorder {
        let (tx, rx) = channel::<Msg>();
        let level = Arc::new(AtomicU32::new(0));
        let shared_level = level.clone();
        std::thread::Builder::new()
            .name("flowlocal-audio".into())
            .spawn(move || {
                let mut live: Option<Live> = None;
                let mut always_on_mode = false;
                let mut from_file: Option<PathBuf> = None;
                for msg in rx {
                    match msg {
                        Msg::Configure { always_on, device } => {
                            always_on_mode = always_on;
                            if input_wav().is_some() {
                                continue;
                            }
                            let is_capturing = live.as_ref().is_some_and(|l| l.capturing.load(Ordering::Relaxed));
                            if !always_on {
                                if !is_capturing {
                                    live = None;
                                }
                                continue;
                            }
                            let same_device = live.as_ref().is_some_and(|l| l.device == device);
                            if !same_device && !is_capturing {
                                live = open(device.as_deref(), device.clone(), shared_level.clone(), false).ok();
                            }
                        }
                        Msg::Start { device, always_on, reply } => {
                            always_on_mode = always_on;
                            if let Some(path) = input_wav() {
                                live = None;
                                let samples = read_wav(&path).unwrap_or_default();
                                let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt();
                                from_file = Some(path);
                                shared_level.store((rms * 8.0).min(1.0).to_bits(), Ordering::Relaxed);
                                let _ = reply.send(Ok(()));
                                continue;
                            }
                            if let Some(existing) = live.as_ref() {
                                if existing.device == device {
                                    existing.buffer.lock().unwrap_or_else(|e| e.into_inner()).clear();
                                    existing.capturing.store(true, Ordering::Relaxed);
                                    let _ = reply.send(Ok(()));
                                    continue;
                                }
                            }
                            live = None;
                            let result = open(device.as_deref(), device.clone(), shared_level.clone(), true);
                            let _ = reply.send(match result {
                                Ok(l) => {
                                    live = Some(l);
                                    Ok(())
                                }
                                Err(e) => Err(e),
                            });
                        }
                        Msg::Peek { from, reply } => {
                            let fresh = match &live {
                                Some(l) => resample_from(&l.buffer.lock().unwrap_or_else(|e| e.into_inner()), l.rate, from),
                                None => Vec::new(),
                            };
                            let _ = reply.send(fresh);
                        }
                        Msg::Stop { reply } => {
                            shared_level.store(0, Ordering::Relaxed);
                            let samples = if let Some(path) = from_file.take() {
                                read_wav(&path).unwrap_or_default()
                            } else if always_on_mode {
                                if let Some(l) = live.as_ref() {
                                    l.capturing.store(false, Ordering::Relaxed);
                                    let captured = std::mem::take(&mut *l.buffer.lock().unwrap_or_else(|e| e.into_inner()));
                                    resample(&captured, l.rate)
                                } else {
                                    Vec::new()
                                }
                            } else if let Some(l) = live.take() {
                                let Live { _stream, buffer, rate, .. } = l;
                                drop(_stream);
                                let captured = std::mem::take(&mut *buffer.lock().unwrap_or_else(|e| e.into_inner()));
                                resample(&captured, rate)
                            } else {
                                Vec::new()
                            };
                            let _ = reply.send(samples);
                        }
                    }
                }
            })
            .expect("audio thread");
        Recorder { tx: Mutex::new(tx), level }
    }

    pub fn configure(&self, always_on: bool, device: Option<String>) {
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Configure { always_on, device });
    }

    pub fn start(&self, device: Option<String>, always_on: bool) -> Result<(), String> {
        let (reply, rx) = channel();
        self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Start { device, always_on, reply }).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }

    /// Stops the microphone and returns what it captured, at 16 kHz mono.
    pub fn stop(&self) -> Vec<f32> {
        let (reply, rx) = channel();
        if self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Stop { reply }).is_err() {
            return Vec::new();
        }
        rx.recv().unwrap_or_default()
    }

    /// While recording, the 16 kHz samples after the first `from`: the same
    /// values `stop` will return at those positions.
    pub fn peek(&self, from: usize) -> Vec<f32> {
        let (reply, rx) = channel();
        if self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Peek { from, reply }).is_err() {
            return Vec::new();
        }
        rx.recv().unwrap_or_default()
    }

    /// Loudness of the last captured block, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

fn input_wav() -> Option<PathBuf> {
    std::env::var_os(INPUT_WAV_ENV).map(PathBuf::from).filter(|p| p.exists())
}

pub fn input_is_file() -> bool {
    input_wav().is_some()
}

pub struct Devices {
    pub names: Vec<String>,
    pub default: Option<String>,
}

/// Name of the system's default input, read without touching any device:
/// listing them all can wake a phone that offers itself as a microphone.
pub fn default_device_name() -> Option<String> {
    cpal::default_host().default_input_device().and_then(|d| d.name().ok())
}

/// Every input device. Only for the microphone picker and the start of a
/// recording from a chosen device.
pub fn devices() -> Devices {
    let host = cpal::default_host();
    let names = host
        .input_devices()
        .map(|list| list.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    Devices { names, default: host.default_input_device().and_then(|d| d.name().ok()) }
}

pub fn is_digital_silence(samples: &[f32]) -> bool {
    !samples.is_empty() && samples.iter().all(|s| s.abs() < 1e-6)
}

fn open(device_name: Option<&str>, saved_device: Option<String>, level: Arc<AtomicU32>, initial_capturing: bool) -> Result<Live, String> {
    let host = cpal::default_host();
    let chosen = device_name.and_then(|name| {
        host.input_devices().ok()?.find(|d| d.name().map(|n| n == name).unwrap_or(false))
    });
    let device = chosen.or_else(|| host.default_input_device()).ok_or("no input device")?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let channels = config.channels() as usize;
    let rate = config.sample_rate().0;
    let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
    let sink = buffer.clone();
    let capturing = Arc::new(AtomicBool::new(initial_capturing));
    let cap_flag = capturing.clone();
    let push = move |mono: &mut dyn Iterator<Item = f32>| {
        if !cap_flag.load(Ordering::Relaxed) {
            return;
        }
        let mut buf = sink.lock().unwrap_or_else(|e| e.into_inner());
        let start = buf.len();
        buf.extend(mono);
        let block = &buf[start..];
        if !block.is_empty() {
            let rms = (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt();
            level.store((rms * 9.0).min(1.0).to_bits(), Ordering::Relaxed);
        }
    };
    let on_error = |e| eprintln!("flowlocal: audio stream error: {e}");
    let stream_config: cpal::StreamConfig = config.clone().into();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                push(&mut data.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32))
            },
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                push(&mut data.chunks(channels).map(|f| f.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / channels as f32))
            },
            on_error,
            None,
        ),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Live { _stream: stream, buffer, rate, device: saved_device, capturing })
}

/// Mono samples at `from` Hz to 16 kHz, averaging each output sample's span
/// of input (a box filter: enough to keep speech clean when downsampling).
pub fn resample(samples: &[f32], from: u32) -> Vec<f32> {
    resample_from(samples, from, 0)
}

/// The output of `resample` from index `first` on, computed without the part
/// before it: every output sample depends only on its own span of input.
pub fn resample_from(samples: &[f32], from: u32, first: usize) -> Vec<f32> {
    if from == SAMPLE_RATE || samples.is_empty() {
        return samples.get(first..).unwrap_or_default().to_vec();
    }
    let ratio = from as f64 / SAMPLE_RATE as f64;
    let out_len = (samples.len() as f64 / ratio).floor() as usize;
    (first.min(out_len)..out_len)
        .map(|i| {
            let start = (i as f64 * ratio) as usize;
            let end = (((i + 1) as f64 * ratio) as usize).clamp(start + 1, samples.len());
            samples[start..end].iter().sum::<f32>() / (end - start) as f32
        })
        .collect()
}

pub fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().filter_map(Result::ok).map(|s| s as f32 / scale).collect()
        }
    };
    let mono: Vec<f32> = interleaved.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
    Ok(resample(&mono, spec.sample_rate))
}

/// Writes 16 kHz mono samples as a 16-bit WAV.
pub fn write_wav(path: &Path, samples: &[f32]) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 1, sample_rate: SAMPLE_RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for s in samples {
        writer.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())
}

/// The app's own three cues, synthesized once into `dir`.
pub fn ensure_sounds(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // (file, start Hz, end Hz, milliseconds)
    for (name, from, to, ms) in [("start", 587.0, 880.0, 110), ("stop", 880.0, 587.0, 110), ("paste", 1175.0, 1175.0, 70)] {
        let path = dir.join(format!("{name}.wav"));
        if path.exists() {
            continue;
        }
        let n = SAMPLE_RATE as usize * ms / 1000;
        let mut phase = 0.0f32;
        let samples: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let hz = from + (to - from) * t;
                phase += std::f32::consts::TAU * hz / SAMPLE_RATE as f32;
                let envelope = (t * 12.0).min(1.0) * (1.0 - t).powf(1.5);
                phase.sin() * envelope * 0.22
            })
            .collect();
        write_wav(&path, &samples).map_err(std::io::Error::other)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_to_16k() {
        let one_second: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        assert_eq!(resample(&one_second, 48_000).len(), 16_000);
        assert_eq!(resample(&one_second[..44_100], 44_100).len(), 16_000);
        assert_eq!(resample(&one_second[..16_000], 16_000), one_second[..16_000]);
        // a constant signal stays constant: averaging adds no gain
        assert!(resample(&[0.5; 4_800], 48_000).iter().all(|s| (s - 0.5).abs() < 1e-6));
        assert!(resample(&[], 48_000).is_empty());
    }

    #[test]
    fn pieces_read_while_recording_equal_the_final_audio() {
        let raw: Vec<f32> = (0..144_017).map(|i| (i as f32 * 0.013).sin()).collect();
        for rate in [44_100, 48_000, 16_000] {
            let whole = resample(&raw, rate);
            // the buffer grows; each peek starts where the last one ended
            let mut pieces = Vec::new();
            for captured in [10_000, 37_123, 90_001, raw.len()] {
                pieces.extend(resample_from(&raw[..captured], rate, pieces.len()));
            }
            assert_eq!(pieces, whole, "{rate} Hz");
        }
    }

    #[test]
    fn wav_round_trip() {
        let dir = std::env::temp_dir().join(format!("flowlocal-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.wav");
        let samples: Vec<f32> = (0..1_600).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        write_wav(&path, &samples).unwrap();
        let back = read_wav(&path).unwrap();
        assert_eq!(back.len(), samples.len());
        assert!(back.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 1e-3));
        std::fs::remove_file(&path).unwrap();
    }
}
