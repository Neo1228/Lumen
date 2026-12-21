//! Energy voice activity detection on 16 kHz mono 16-bit PCM, standard library only.
//!
//! Frames are 20 ms. A frame counts as speech when its RMS is above a floor and a multiple of
//! the tracked room noise; three speech frames mark the onset. Once speech was heard, a run of
//! quiet frames (dip-tolerant by design: the counter resets on any louder frame) of
//! [`SILENCE_STOP_MS`] asks the caller to stop recording. Silence before any speech never asks
//! to stop, so a silent microphone still records until the user releases or stops.

/// PCM rate in hertz the recorder plan writes.
pub(crate) const RATE_HZ: u32 = 16_000;
/// Analysis frame length in milliseconds.
const FRAME_MS: u32 = 20;
/// PCM values in one analysis frame.
const FRAME_LEN: usize = (RATE_HZ as usize * FRAME_MS as usize) / 1000;
/// How much silence after speech ends the clip.
pub(crate) const SILENCE_STOP_MS: u32 = 1_200;
/// Speech frames needed to accept an onset.
const ONSET_FRAMES: u32 = 3;
/// Lowest RMS (0..1 of full scale) that can start speech: about -36 dBFS.
const START_FLOOR_RMS: f32 = 0.015;
/// Per-frame result of feeding PCM values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VadReport {
    /// Speech was detected for the first time during this feed.
    pub(crate) speech_started: bool,
    /// Speech has been heard and enough silence followed to stop recording.
    pub(crate) stop: bool,
    /// Speech has been heard at all so far.
    pub(crate) speech: bool,
}

/// Adaptive energy VAD state.
#[derive(Clone, Debug)]
pub(crate) struct EnergyVad {
    pending: Vec<i16>,
    noise_floor: f32,
    onset_frames: u32,
    quiet_frames: u32,
    speech_seen: bool,
}

impl Default for EnergyVad {
    fn default() -> Self {
        Self {
            pending: Vec::new(),
            noise_floor: 0.0,
            onset_frames: 0,
            quiet_frames: 0,
            speech_seen: false,
        }
    }
}

impl EnergyVad {
    /// Whether speech has been detected in the clip so far.
    #[cfg(test)]
    pub(crate) fn speech_seen(&self) -> bool {
        self.speech_seen
    }

    /// Tracked room noise floor (RMS of full scale).
    #[cfg(test)]
    pub(crate) fn noise_floor(&self) -> f32 {
        self.noise_floor
    }

    /// Feed newly recorded PCM values; processes every complete 20 ms frame.
    pub(crate) fn feed(&mut self, pcm: &[i16]) -> VadReport {
        self.pending.extend_from_slice(pcm);
        let frames = self.pending.len() / FRAME_LEN;
        let mut processed = 0;
        let mut report = VadReport::default();
        for index in 0..frames {
            processed = index + 1;
            let frame = &self.pending[index * FRAME_LEN..(index + 1) * FRAME_LEN];
            let rms = frame_rms(frame);
            if !self.speech_seen {
                let onset_threshold = START_FLOOR_RMS.max(self.noise_floor * 4.0);
                if rms >= onset_threshold {
                    self.onset_frames += 1;
                    if self.onset_frames >= ONSET_FRAMES {
                        self.speech_seen = true;
                        self.quiet_frames = 0;
                        report.speech_started = true;
                    }
                } else {
                    self.onset_frames = 0;
                    self.noise_floor = self.noise_floor * 0.95 + rms * 0.05;
                }
            } else {
                let stop_threshold = (START_FLOOR_RMS * 0.5).max(self.noise_floor * 2.0);
                if rms < stop_threshold {
                    self.quiet_frames += 1;
                    self.noise_floor = self.noise_floor * 0.98 + rms * 0.02;
                    if self.quiet_frames.saturating_mul(FRAME_MS) >= SILENCE_STOP_MS {
                        report.stop = true;
                    }
                } else {
                    self.quiet_frames = 0;
                }
            }
            report.speech = self.speech_seen;
            if report.stop {
                break;
            }
        }
        let consumed = processed * FRAME_LEN;
        if consumed > 0 {
            self.pending.drain(..consumed);
        }
        report
    }
}

fn frame_rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    let mean = sum / frame.len() as f64;
    (mean.sqrt() / 32_768.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u32, amplitude: f32) -> Vec<i16> {
        let count = (RATE_HZ as usize * ms as usize) / 1000;
        (0..count)
            .map(|i| {
                let phase = i as f32 * 2.0 * std::f32::consts::PI * 440.0 / RATE_HZ as f32;
                (phase.sin() * amplitude * 32_767.0) as i16
            })
            .collect()
    }

    fn silence(ms: u32) -> Vec<i16> {
        vec![0; (RATE_HZ as usize * ms as usize) / 1000]
    }

    #[test]
    fn silence_alone_never_stops_the_clip() {
        let mut vad = EnergyVad::default();
        let report = vad.feed(&silence(4_000));
        assert!(!report.stop);
        assert!(!report.speech);
        assert!(!vad.speech_seen());
    }

    #[test]
    fn speech_then_pause_asks_to_stop_after_the_hold_window() {
        let mut vad = EnergyVad::default();
        let mut report = VadReport::default();
        for chunk in tone(800, 0.2).chunks(1_600) {
            let next = vad.feed(chunk);
            report.speech_started |= next.speech_started;
            report.stop |= next.stop;
        }
        assert!(report.speech_started, "tone counts as speech");
        assert!(!report.stop, "speech does not stop");
        let mut stopped = false;
        for chunk in silence(1_600).chunks(1_600) {
            stopped |= vad.feed(chunk).stop;
        }
        assert!(stopped, "1.2 s of silence after speech stops");
    }

    #[test]
    fn a_short_pause_between_phrases_does_not_stop() {
        let mut vad = EnergyVad::default();
        vad.feed(&tone(400, 0.2));
        assert!(!vad.feed(&silence(600)).stop);
        let again = vad.feed(&tone(400, 0.2));
        assert!(!again.stop);
        assert!(again.speech);
        assert!(!vad.feed(&silence(400)).stop);
    }

    #[test]
    fn room_noise_floor_does_not_trigger_onset_but_a_louder_voice_does() {
        let mut vad = EnergyVad::default();
        // Quiet room noise around amplitude 0.004 (~-48 dBFS).
        let noise = tone(1_600, 0.004);
        let report = vad.feed(&noise);
        assert!(!report.speech_started, "noise stays below the floor");
        assert!(vad.noise_floor() > 0.0);
        let report = vad.feed(&tone(300, 0.2));
        assert!(
            report.speech_started,
            "a voice over the floor starts speech"
        );
    }

    #[test]
    fn partial_frames_are_buffered_across_feeds() {
        let mut vad = EnergyVad::default();
        let pcm = tone(100, 0.2);
        let mut started = false;
        for chunk in pcm.chunks(77) {
            started |= vad.feed(chunk).speech_started;
        }
        assert!(started);
    }
}
