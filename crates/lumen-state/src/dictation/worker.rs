//! The dictation worker: runs the recorder child, stops it gracefully, then transcribes the
//! temporary WAV with whisper-cli or the OpenAI-compatible endpoint. Everything blocking happens
//! on this thread; the UI receives [`DictationEvent`] values through a channel polled by `tick`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use lumen_common::proc::{self, CaptureLimits, WaitOutcome};

use crate::dictation::MAX_WAV_BYTES;
use crate::dictation::detect::RecorderPlan;
use crate::i18n::{self, Arg, Language};

/// Commands the UI sends to a running pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureCmd {
    /// Finish the recording and transcribe it.
    Stop,
    /// Abort capture, discard the clip and stop.
    Cancel,
}

/// Events the worker sends back to the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DictationEvent {
    Transcribing,
    Done(String),
    Failed(String),
    Cancelled,
}

/// The UI's handles to a running pipeline.
pub(crate) struct DictationPipeline {
    pub tx: Sender<CaptureCmd>,
    pub rx: Receiver<DictationEvent>,
}

impl std::fmt::Debug for DictationPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DictationPipeline").finish_non_exhaustive()
    }
}

/// Where the clip goes after capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TranscriberPlan {
    Local {
        bin: PathBuf,
        model: PathBuf,
        language: String,
    },
    Endpoint {
        endpoint: String,
        keys: Vec<String>,
        model: String,
        language: String,
    },
}

/// Everything the worker needs for one dictation run.
pub(crate) struct PipelineSpec {
    pub recorder: RecorderPlan,
    pub wav_path: PathBuf,
    pub log_path: PathBuf,
    pub max_seconds: u32,
    pub transcriber: TranscriberPlan,
    pub language: Language,
}

impl std::fmt::Debug for PipelineSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineSpec")
            .field("program", &self.recorder.program)
            .field("args", &self.recorder.args)
            .field("wav", &self.wav_path)
            .field("transcriber", &self.transcriber)
            .finish_non_exhaustive()
    }
}

/// Worker entry: record, stop, transcribe and clean up, sending events as phases change.
pub(crate) fn run(
    spec: PipelineSpec,
    cmd_rx: Receiver<CaptureCmd>,
    event_tx: Sender<DictationEvent>,
) {
    i18n::set_current(spec.language);
    let mut child = match spawn_recorder(&spec) {
        Ok(child) => child,
        Err(message) => {
            cleanup(&spec);
            let _ = event_tx.send(DictationEvent::Failed(message));
            return;
        }
    };
    let mut cancelled = false;
    let mut stop = false;
    let deadline = Instant::now() + Duration::from_secs(u64::from(spec.max_seconds) + 1);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(err) => {
                proc::kill_tree(&mut child);
                let _ = child.wait();
                cleanup(&spec);
                let _ = event_tx.send(DictationEvent::Failed(i18n::tr_args(
                    "state.dictation.recorder_failed",
                    &[("detail", Arg::Str(&err.to_string()))],
                )));
                return;
            }
        }
        match cmd_rx.try_recv() {
            Ok(CaptureCmd::Stop) => {
                stop = true;
                break;
            }
            Ok(CaptureCmd::Cancel) | Err(TryRecvError::Disconnected) => {
                cancelled = true;
                break;
            }
            Err(TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            stop = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if cancelled {
        if matches!(child.try_wait(), Ok(None)) {
            proc::kill_tree(&mut child);
            let _ = child.wait();
        }
        cleanup(&spec);
        let _ = event_tx.send(DictationEvent::Cancelled);
        return;
    }
    if stop {
        stop_recorder(&mut child);
    }
    let stderr = read_log(&spec.log_path);
    let size = fs::metadata(&spec.wav_path).map_or(0, |meta| meta.len());
    if size <= 44 {
        let program = spec.program_hint();
        let message = classify_recorder_failure(&stderr, &program);
        cleanup(&spec);
        let _ = event_tx.send(DictationEvent::Failed(message));
        return;
    }
    if size > MAX_WAV_BYTES {
        cleanup(&spec);
        let _ = event_tx.send(DictationEvent::Failed(i18n::tr_args(
            "state.dictation.too_long",
            &[("limit", Arg::Usize(MAX_WAV_BYTES as usize))],
        )));
        return;
    }
    let _ = event_tx.send(DictationEvent::Transcribing);
    let result = match &spec.transcriber {
        TranscriberPlan::Local {
            bin,
            model,
            language,
        } => run_whisper(bin, model, &spec.wav_path, language),
        TranscriberPlan::Endpoint {
            endpoint,
            keys,
            model,
            language,
        } => match fs::read(&spec.wav_path) {
            Ok(wav) => {
                let _ = fs::remove_file(&spec.wav_path);
                lumen_provider::transcribe_audio(
                    endpoint,
                    keys,
                    model,
                    &wav,
                    "dictation.wav",
                    language,
                )
                .map_err(|problem| {
                    i18n::tr_args(
                        "state.dictation.endpoint_failed",
                        &[("problem", Arg::Str(&problem))],
                    )
                })
            }
            Err(err) => Err(i18n::tr_args(
                "state.dictation.read_failed",
                &[("detail", Arg::Str(&err.to_string()))],
            )),
        },
    };
    cleanup(&spec);
    match result {
        Ok(text) => {
            let _ = event_tx.send(DictationEvent::Done(text));
        }
        Err(message) => {
            let _ = event_tx.send(DictationEvent::Failed(message));
        }
    }
}

impl PipelineSpec {
    fn program_hint(&self) -> String {
        self.recorder
            .program
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }
}

fn spawn_recorder(spec: &PipelineSpec) -> Result<Child, String> {
    let stderr = fs::File::create(&spec.log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let mut command = Command::new(&spec.recorder.program);
    command
        .args(&spec.recorder.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    proc::spawn_group(&mut command).map_err(|err| {
        cleanup(spec);
        i18n::tr_args(
            "state.dictation.recorder_start_failed",
            &[("detail", Arg::Str(&err.to_string()))],
        )
    })
}

fn stop_recorder(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let pid = child.id();
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-INT", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let outcome = proc::wait_until(child, &mut || Instant::now() >= deadline);
    if matches!(outcome, WaitOutcome::TimedOut | WaitOutcome::Failed(_)) {
        proc::kill_tree(child);
        let _ = child.wait();
    }
}

fn read_log(path: &Path) -> String {
    let Ok(file) = fs::File::open(path) else {
        return String::new();
    };
    let (bytes, _) = proc::read_bounded(file, 8192);
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn cleanup(spec: &PipelineSpec) {
    let _ = fs::remove_file(&spec.wav_path);
    let _ = fs::remove_file(&spec.log_path);
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(200).collect())
        .unwrap_or_default()
}

/// Turn recorder stderr into a message with permission or device guidance when it matches.
pub(crate) fn classify_recorder_failure(stderr: &str, program: &str) -> String {
    let lower = stderr.to_ascii_lowercase();
    let permission = [
        "not authorized",
        "operation not permitted",
        "permission denied",
        "access is denied",
        "failed to create av capture input device",
        "cannot use built-in microphone",
        "cannot use the built-in microphone",
        "microphone access",
        "tcc",
        "privacy",
        "error opening input device",
        "could not open audio device",
    ];
    if permission.iter().any(|needle| lower.contains(needle)) {
        #[cfg(target_os = "macos")]
        {
            return i18n::tr("state.dictation.permission_macos");
        }
        #[cfg(target_os = "windows")]
        {
            return i18n::tr("state.dictation.permission_windows");
        }
        #[cfg(target_os = "linux")]
        {
            return i18n::tr("state.dictation.permission_linux");
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            return i18n::tr("state.dictation.permission_other");
        }
    }
    let missing = [
        "no such device",
        "device not found",
        "no input device",
        "no audio device",
        "could not find audio device",
        "unable to find audio device",
        "unknown input format",
        "devices not found",
        "list_devices",
    ];
    if missing.iter().any(|needle| lower.contains(needle)) {
        return i18n::tr("state.dictation.no_microphone");
    }
    let detail = first_line(stderr);
    if detail.is_empty() {
        i18n::tr_args(
            "state.dictation.recorder_produced_nothing",
            &[("program", Arg::Str(program))],
        )
    } else {
        i18n::tr_args(
            "state.dictation.recorder_failed",
            &[("detail", Arg::Str(&detail))],
        )
    }
}

fn run_whisper(bin: &Path, model: &Path, wav: &Path, language: &str) -> Result<String, String> {
    let model_text = model.to_string_lossy().into_owned();
    let wav_text = wav.to_string_lossy().into_owned();
    let mut command = Command::new(bin);
    command
        .args([
            "-m",
            model_text.as_str(),
            "-f",
            wav_text.as_str(),
            "-l",
            language,
            "-nt",
            "-np",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_group(&mut command).map_err(|err| {
        i18n::tr_args(
            "state.dictation.local_start_failed",
            &[("detail", Arg::Str(&err.to_string()))],
        )
    })?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: Duration::from_secs(180),
            max_bytes: 1024 * 1024,
            grace: Duration::from_millis(250),
            timeout_grace: Duration::from_millis(120),
        },
    );
    let stderr = String::from_utf8_lossy(&captured.stderr).trim().to_owned();
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => {
            let stdout = String::from_utf8_lossy(&captured.stdout);
            let text = stdout
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            Ok(text)
        }
        WaitOutcome::Exited(status) => {
            let detail = first_line(&stderr);
            let detail = if detail.is_empty() {
                format!("exit status {status}")
            } else {
                format!("{status}: {detail}")
            };
            Err(i18n::tr_args(
                "state.dictation.local_failed",
                &[("detail", Arg::Str(&detail))],
            ))
        }
        WaitOutcome::TimedOut => Err(i18n::tr("state.dictation.local_timeout")),
        WaitOutcome::Failed(err) => Err(i18n::tr_args(
            "state.dictation.local_failed",
            &[("detail", Arg::Str(&err.to_string()))],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_errors_map_to_guidance() {
        let message = classify_recorder_failure(
            "Failed to create AV capture input device: Cannot use Built-in Microphone",
            "ffmpeg",
        );
        let lower = message.to_ascii_lowercase();
        assert!(
            lower.contains("permission")
                || lower.contains("microphone")
                || lower.contains("privacy"),
            "{message}"
        );
    }

    #[test]
    fn missing_device_and_generic_errors_are_classified() {
        let missing = classify_recorder_failure("Could not find audio device", "arecord");
        assert!(!missing.is_empty());
        let generic = classify_recorder_failure("some recorder failure line\nsecond", "ffmpeg");
        assert!(generic.contains("some recorder failure line"), "{generic}");
        assert!(!generic.contains("second"), "{generic}");
    }
}
