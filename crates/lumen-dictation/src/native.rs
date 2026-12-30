//! In-process microphone capture (CoreAudio, WASAPI, ALSA), so dictation needs no recorder
//! program. It writes the same growing 16 kHz mono 16-bit WAV the external recorders write, so
//! the level meter, silence stop and live partial transcripts work unchanged.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::vad::{self, EnergyVad};

/// How long the loop waits for audio before it looks at its commands again.
const AUDIO_WAIT: Duration = Duration::from_millis(5);

/// An open microphone: mono blocks at `rate` Hz until it is dropped.
pub struct Mic {
    pub rate: u32,
    pub audio: Receiver<Vec<f32>>,
    /// Problems the device reports while recording.
    pub errors: Receiver<String>,
    /// What keeps the device recording.
    pub stream: Option<Box<dyn std::any::Any>>,
}

impl std::fmt::Debug for Mic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mic")
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

/// Opens a microphone on the capture thread.
pub type MicOpener = Arc<dyn Fn() -> Result<Mic, String> + Send + Sync>;

/// How a recording ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The user, the time limit or the silence detector ended it. `muted` means every sample
    /// was exactly zero, which is what a system that denies the microphone delivers.
    Stopped {
        muted: bool,
    },
    Cancelled,
}

/// The system's default microphone.
pub fn open_default() -> Result<Mic, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or_else(|| "no input device".to_owned())?;
    let supported = device
        .default_input_config()
        .map_err(|err| err.to_string())?;
    let (tx, audio) = mpsc::channel();
    let (error_tx, errors) = mpsc::channel();
    let config = supported.config();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => input_stream::<f32>(&device, config, tx, error_tx),
        cpal::SampleFormat::I16 => input_stream::<i16>(&device, config, tx, error_tx),
        cpal::SampleFormat::U16 => input_stream::<u16>(&device, config, tx, error_tx),
        cpal::SampleFormat::I32 => input_stream::<i32>(&device, config, tx, error_tx),
        cpal::SampleFormat::I8 => input_stream::<i8>(&device, config, tx, error_tx),
        cpal::SampleFormat::U8 => input_stream::<u8>(&device, config, tx, error_tx),
        other => return Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|err| err.to_string())?;
    Ok(Mic {
        rate: supported.sample_rate(),
        audio,
        errors,
        stream: Some(Box::new(stream)),
    })
}

fn input_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    tx: Sender<Vec<f32>>,
    errors: Sender<String>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let _ = tx.send(mono(data, channels));
            },
            move |err| {
                let _ = errors.send(err.to_string());
            },
            None,
        )
        .map_err(|err| err.to_string())
}

/// Average interleaved frames down to one channel.
fn mono<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    data.chunks_exact(channels)
        .map(|frame| {
            let sum: f32 = frame
                .iter()
                .map(|&sample| <f32 as cpal::Sample>::from_sample(sample))
                .sum();
            sum / channels as f32
        })
        .collect()
}

/// Resample to the transcription rate: each output sample is the mean of the input it covers.
struct Resampler {
    /// Input samples per output sample.
    step: f64,
    pending: Vec<f32>,
    at: f64,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            step: f64::from(rate.max(1)) / f64::from(vad::RATE_HZ),
            pending: Vec::new(),
            at: 0.0,
        }
    }

    fn push(&mut self, input: &[f32]) -> Vec<i16> {
        self.pending.extend_from_slice(input);
        let mut out = Vec::new();
        while self.at + self.step <= self.pending.len() as f64 {
            let start = self.at as usize;
            let end = ((self.at + self.step) as usize)
                .max(start + 1)
                .min(self.pending.len());
            let window = self.pending.get(start..end).unwrap_or_default();
            let mean = window.iter().sum::<f32>() / window.len().max(1) as f32;
            out.push((mean.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16);
            self.at += self.step;
        }
        let used = (self.at as usize).min(self.pending.len());
        self.pending.drain(..used);
        self.at -= used as f64;
        out
    }
}

/// A WAV file that is complete after every append.
struct Wav {
    file: File,
    data: u32,
}

impl Wav {
    fn create(path: &Path) -> std::io::Result<Self> {
        let mut file = File::create(path)?;
        let rate = vad::RATE_HZ;
        let mut header = Vec::with_capacity(44);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&36_u32.to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16_u32.to_le_bytes());
        header.extend_from_slice(&1_u16.to_le_bytes());
        header.extend_from_slice(&1_u16.to_le_bytes());
        header.extend_from_slice(&rate.to_le_bytes());
        header.extend_from_slice(&(rate * 2).to_le_bytes());
        header.extend_from_slice(&2_u16.to_le_bytes());
        header.extend_from_slice(&16_u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&0_u32.to_le_bytes());
        file.write_all(&header)?;
        Ok(Self { file, data: 0 })
    }

    fn append(&mut self, samples: &[i16]) -> std::io::Result<()> {
        if samples.is_empty() {
            return Ok(());
        }
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.file.seek(SeekFrom::End(0))?;
        self.file.write_all(&bytes)?;
        self.data = self.data.saturating_add(bytes.len() as u32);
        self.file.seek(SeekFrom::Start(4))?;
        self.file
            .write_all(&self.data.saturating_add(36).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&self.data.to_le_bytes())
    }
}

/// Record `mic` into `path` until `stop` (`Some(true)` cancels), the time limit, or (with
/// `silence_stop`) a pause after speech.
pub fn record(
    mic: Mic,
    path: &Path,
    max_seconds: u32,
    silence_stop: bool,
    stop: &mut dyn FnMut() -> Option<bool>,
) -> Result<Ended, String> {
    let io = |err: std::io::Error| err.to_string();
    let mut wav = Wav::create(path).map_err(io)?;
    let mut resampler = Resampler::new(mic.rate);
    let mut vad = EnergyVad::default();
    let mut left = u64::from(max_seconds) * u64::from(vad::RATE_HZ);
    let mut heard_signal = false;
    let deadline = Instant::now() + Duration::from_secs(u64::from(max_seconds) + 1);
    let mut finished = false;
    while !finished {
        match stop() {
            Some(true) => return Ok(Ended::Cancelled),
            // Take what the device already delivered, then end.
            Some(false) => finished = true,
            None => {}
        }
        let mut blocks = Vec::new();
        match mic
            .audio
            .recv_timeout(if finished { Duration::ZERO } else { AUDIO_WAIT })
        {
            Ok(block) => blocks.push(block),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => finished = true,
        }
        while let Ok(block) = mic.audio.try_recv() {
            blocks.push(block);
        }
        for block in blocks {
            let mut samples = resampler.push(&block);
            samples.truncate(usize::try_from(left).unwrap_or(usize::MAX));
            left -= samples.len() as u64;
            heard_signal |= samples.iter().any(|&sample| sample != 0);
            wav.append(&samples).map_err(io)?;
            if silence_stop && vad.feed(&samples).stop {
                finished = true;
            }
        }
        if let Ok(problem) = mic.errors.try_recv()
            && wav.data == 0
        {
            return Err(problem);
        }
        finished |= left == 0 || Instant::now() >= deadline;
    }
    drop(mic.stream);
    Ok(Ended::Stopped {
        muted: !heard_signal && wav.data > 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::parse_header;

    fn mic(rate: u32, blocks: Vec<Vec<f32>>) -> Mic {
        let (tx, audio) = mpsc::channel();
        let (_, errors) = mpsc::channel();
        for block in blocks {
            let _ = tx.send(block);
        }
        Mic {
            rate,
            audio,
            errors,
            stream: None,
        }
    }

    #[test]
    fn records_a_16khz_mono_wav_from_a_48khz_device() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dictation", "native");
        let path = dir.join("clip.wav");
        // A second of audio in ten blocks, then the device goes away.
        let blocks = vec![vec![0.5_f32; 4_800]; 10];
        let ended = record(mic(48_000, blocks), &path, 120, false, &mut || None);
        assert_eq!(ended, Ok(Ended::Stopped { muted: false }));
        let bytes = std::fs::read(&path).unwrap_or_default();
        let info = parse_header(&bytes).expect("a wav header");
        assert!(info.is_vad_layout());
        assert_eq!(bytes.len(), 44 + 2 * 16_000);
        assert_eq!(
            bytes.get(40..44),
            Some((2 * 16_000_u32).to_le_bytes().as_slice())
        );
        assert_eq!(bytes.get(44..46), Some(16_383_i16.to_le_bytes().as_slice()));
    }

    #[test]
    fn a_silent_device_is_reported_as_muted_and_cancel_discards() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dictation", "muted");
        let path = dir.join("clip.wav");
        let ended = record(
            mic(16_000, vec![vec![0.0; 1_600]]),
            &path,
            120,
            false,
            &mut || Some(false),
        );
        assert_eq!(ended, Ok(Ended::Stopped { muted: true }));
        let ended = record(mic(16_000, Vec::new()), &path, 120, false, &mut || {
            Some(true)
        });
        assert_eq!(ended, Ok(Ended::Cancelled));
    }

    #[test]
    fn the_time_limit_bounds_the_clip() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dictation", "bound");
        let path = dir.join("clip.wav");
        let ended = record(
            mic(16_000, vec![vec![0.1; 40_000]]),
            &path,
            1,
            false,
            &mut || None,
        );
        assert_eq!(ended, Ok(Ended::Stopped { muted: false }));
        assert_eq!(
            std::fs::metadata(&path).map_or(0, |meta| meta.len()),
            44 + 2 * 16_000
        );
    }
}
