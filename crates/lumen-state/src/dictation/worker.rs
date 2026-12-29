//! The dictation worker: runs the recorder child, stops it gracefully, then transcribes the
//! temporary WAV with whisper-cli or the OpenAI-compatible endpoint. Everything blocking happens
//! on this thread; the UI receives [`DictationEvent`] values through a channel polled by `tick`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_common::proc::{self, CaptureLimits, WaitOutcome};

use crate::dictation::MAX_WAV_BYTES;
use crate::dictation::detect::RecorderPlan;
use crate::dictation::native::{self, Ended, Mic, MicOpener};
use crate::dictation::vad::EnergyVad;
use crate::dictation::wav::WavTail;
use lumen_i18n::{Arg, Language};

/// How often the recording loop feeds new PCM to the energy VAD.
const VAD_POLL_INTERVAL: Duration = Duration::from_millis(60);
/// Names the built-in capture in failure messages.
const BUILT_IN: &str = "microphone";
/// Wait between local partial transcription snapshots.
const PARTIAL_INTERVAL: Duration = Duration::from_millis(1_200);
/// New audio needed before a partial snapshot is taken (about 0.7 s of 16 kHz mono 16-bit).
const PARTIAL_MIN_BYTES: u64 = 44 + 700 * 16_000 / 1000 * 2;
/// Partial snapshots stop after this many seconds of recording; the final pass still runs.
const PARTIAL_MAX_SECONDS: u64 = 30;
/// Timeout for one partial whisper invocation.
const PARTIAL_TIMEOUT: Duration = Duration::from_secs(8);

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
    Partial(String),
    Done(String),
    Failed(String),
    Cancelled,
}

/// The UI's handles to a running pipeline.
pub(crate) struct DictationPipeline {
    pub tx: Sender<CaptureCmd>,
    pub rx: Receiver<DictationEvent>,
    /// Set when the result is no longer wanted: the local transcriber is stopped too.
    pub abort: Arc<AtomicBool>,
    /// Closes once the worker holds no recorder, microphone or clip any more.
    pub released: Receiver<()>,
}

/// How long quitting waits for the worker to stop its programs and remove the clip.
const RELEASE_WAIT: Duration = Duration::from_secs(5);

impl DictationPipeline {
    /// Cancel the run without waiting for it.
    pub(crate) fn cancel(&self) {
        self.abort.store(true, Ordering::Relaxed);
        let _ = self.tx.send(CaptureCmd::Cancel);
    }

    /// Cancel and wait until nothing of the run is left. A recorder runs in its own process group,
    /// so one still running when Lumen exits keeps the microphone open.
    pub(crate) fn cancel_and_wait(&self) {
        self.cancel();
        let _ = self.released.recv_timeout(RELEASE_WAIT);
    }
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
        keys: Vec<lumen_common::secrets::Secret>,
        model: String,
        language: String,
    },
}

/// Everything the worker needs for one dictation run.
pub(crate) struct PipelineSpec {
    /// The recorder program; with `microphone` set, only its fallback.
    pub recorder: Option<RecorderPlan>,
    /// The built-in capture.
    pub microphone: Option<MicOpener>,
    pub wav_path: PathBuf,
    pub log_path: PathBuf,
    pub max_seconds: u32,
    pub transcriber: TranscriberPlan,
    pub language: Language,
    /// Stop recording on its own after a silence once speech was heard.
    pub silence_auto_stop: bool,
    /// Expected names and terms (the Voice vocabulary setting) that bias the transcript.
    pub vocabulary: String,
    /// The UI's [`DictationPipeline::abort`].
    pub abort: Arc<AtomicBool>,
    /// Dropped when the worker no longer holds anything.
    pub release: Sender<()>,
}

impl std::fmt::Debug for PipelineSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineSpec")
            .field("recorder", &self.recorder)
            .field("built_in", &self.microphone.is_some())
            .field("wav", &self.wav_path)
            .field("transcriber", &self.transcriber)
            .finish_non_exhaustive()
    }
}

/// How the capture loop ended.
enum CaptureEnd {
    /// The UI asked to stop (or the deadline or the silence detector ended the clip).
    Stopped,
    /// The UI cancelled the recording; the clip is discarded.
    Cancelled,
}

/// Poll the recorder, commands and the energy VAD until the recording ends.
fn capture_loop(
    spec: &PipelineSpec,
    child: &mut Child,
    cmd_rx: &Receiver<CaptureCmd>,
) -> Result<CaptureEnd, String> {
    let mut tail = WavTail::new(&spec.wav_path);
    let mut vad = EnergyVad::default();
    let mut vad_at = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(u64::from(spec.max_seconds) + 1);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(CaptureEnd::Stopped),
            Ok(None) => {}
            Err(err) => return Err(err.to_string()),
        }
        match cmd_rx.try_recv() {
            Ok(CaptureCmd::Stop) => return Ok(CaptureEnd::Stopped),
            Ok(CaptureCmd::Cancel) | Err(TryRecvError::Disconnected) => {
                return Ok(CaptureEnd::Cancelled);
            }
            Err(TryRecvError::Empty) => {}
        }
        if spec.silence_auto_stop && vad_at.elapsed() >= VAD_POLL_INTERVAL {
            vad_at = Instant::now();
            let pcm = tail.poll();
            if !pcm.is_empty() && tail.info().is_some_and(|info| info.is_vad_layout()) {
                let report = vad.feed(&pcm);
                if report.stop {
                    return Ok(CaptureEnd::Stopped);
                }
            }
        }
        if Instant::now() >= deadline {
            return Ok(CaptureEnd::Stopped);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the recording step left behind.
enum Recorded {
    /// A clip to check; `empty_reason` explains one that holds no audio.
    Clip {
        empty_reason: String,
    },
    Cancelled,
}

/// Record with the built-in capture, falling back to the recorder program when the device
/// cannot be opened.
fn record(spec: &PipelineSpec, cmd_rx: &Receiver<CaptureCmd>) -> Result<Recorded, String> {
    if let Some(open) = &spec.microphone {
        match open() {
            Ok(mic) => return record_built_in(spec, mic, cmd_rx),
            Err(detail) if spec.recorder.is_none() => {
                return Err(classify_recorder_failure(&detail, BUILT_IN));
            }
            Err(_) => {}
        }
    }
    let Some(plan) = &spec.recorder else {
        return Err(lumen_i18n::tr("state.dictation.no_recorder"));
    };
    record_with_program(spec, plan, cmd_rx)
}

fn record_built_in(
    spec: &PipelineSpec,
    mic: Mic,
    cmd_rx: &Receiver<CaptureCmd>,
) -> Result<Recorded, String> {
    let mut stop = || match cmd_rx.try_recv() {
        Ok(CaptureCmd::Stop) => Some(false),
        Ok(CaptureCmd::Cancel) | Err(TryRecvError::Disconnected) => Some(true),
        Err(TryRecvError::Empty) => None,
    };
    let ended = native::record(
        mic,
        &spec.wav_path,
        spec.max_seconds,
        spec.silence_auto_stop,
        &mut stop,
    )
    .map_err(|detail| classify_recorder_failure(&detail, BUILT_IN))?;
    match ended {
        Ended::Cancelled => Ok(Recorded::Cancelled),
        // A denied microphone delivers nothing but zeros.
        Ended::Stopped { muted: true } => {
            Err(classify_recorder_failure("not authorized", BUILT_IN))
        }
        Ended::Stopped { muted: false } => Ok(Recorded::Clip {
            empty_reason: classify_recorder_failure("no input device", BUILT_IN),
        }),
    }
}

fn record_with_program(
    spec: &PipelineSpec,
    plan: &RecorderPlan,
    cmd_rx: &Receiver<CaptureCmd>,
) -> Result<Recorded, String> {
    let mut child = spawn_recorder(spec, plan)?;
    match capture_loop(spec, &mut child, cmd_rx) {
        Ok(CaptureEnd::Cancelled) => {
            if matches!(child.try_wait(), Ok(None)) {
                proc::kill_tree(&mut child);
                let _ = child.wait();
            }
            Ok(Recorded::Cancelled)
        }
        Ok(CaptureEnd::Stopped) => {
            stop_recorder(&mut child);
            let program = plan
                .program
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            Ok(Recorded::Clip {
                empty_reason: classify_recorder_failure(&read_log(&spec.log_path), &program),
            })
        }
        Err(detail) => {
            proc::kill_tree(&mut child);
            let _ = child.wait();
            Err(lumen_i18n::tr_args(
                "state.dictation.recorder_failed",
                &[("detail", Arg::Str(&detail))],
            ))
        }
    }
}

/// Worker entry: record, stop, transcribe and clean up, sending events as phases change.
pub(crate) fn run(
    mut spec: PipelineSpec,
    cmd_rx: Receiver<CaptureCmd>,
    event_tx: Sender<DictationEvent>,
) {
    // Dropped on every way out of this function, after the clip is gone.
    let release = std::mem::replace(&mut spec.release, std::sync::mpsc::channel().0);
    lumen_i18n::set_current(spec.language);
    // The clip lands in the shared temporary folder, and recorders keep the mode of a file
    // that already exists.
    make_private(&[
        &spec.wav_path,
        &spec.log_path,
        &partial_path(&spec.wav_path),
    ]);
    let (mut partials, stop_partials) = match spawn_partials(&spec, event_tx.clone()) {
        Some((handle, flag)) => (Some(handle), Some(flag)),
        None => (None, None),
    };
    let recorded = record(&spec, &cmd_rx);
    stop_partial_thread(partials.take(), stop_partials);
    let empty_reason = match recorded {
        Ok(Recorded::Clip { empty_reason }) => empty_reason,
        Ok(Recorded::Cancelled) => {
            cleanup(&spec);
            let _ = event_tx.send(DictationEvent::Cancelled);
            return;
        }
        Err(message) => {
            cleanup(&spec);
            let _ = event_tx.send(DictationEvent::Failed(message));
            return;
        }
    };
    let size = fs::metadata(&spec.wav_path).map_or(0, |meta| meta.len());
    if size <= 44 {
        cleanup(&spec);
        let _ = event_tx.send(DictationEvent::Failed(empty_reason));
        return;
    }
    if size > MAX_WAV_BYTES {
        cleanup(&spec);
        let _ = event_tx.send(DictationEvent::Failed(lumen_i18n::tr_args(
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
        } => run_whisper(
            bin,
            model,
            &spec.wav_path,
            language,
            &spec.vocabulary,
            &spec.abort,
        ),
        TranscriberPlan::Endpoint {
            endpoint,
            keys,
            model,
            language,
        } => match fs::read(&spec.wav_path) {
            Ok(wav) => {
                // The upload cannot be interrupted, and quitting need not wait for it: nothing
                // is left on disk and no program runs.
                cleanup(&spec);
                drop(release);
                lumen_provider::transcribe_audio_with_prompt(
                    endpoint,
                    keys,
                    model,
                    &wav,
                    "dictation.wav",
                    language,
                    &spec.vocabulary,
                )
                .map_err(|problem| {
                    lumen_i18n::tr_args(
                        "state.dictation.endpoint_failed",
                        &[("problem", Arg::Str(&problem))],
                    )
                })
            }
            Err(err) => Err(lumen_i18n::tr_args(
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

/// Create empty scratch files only their owner can read.
fn make_private(paths: &[&Path]) {
    for path in paths {
        let _ = lumen_core::fsutil::write_private(path, b"");
    }
}

#[cfg(all(test, unix))]
mod private_scratch_tests {
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_recorder_overwriting_the_clip_keeps_it_private() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-state", "dictation-mode");
        let clip = dir.join("clip.wav");
        super::make_private(&[&clip]);
        std::fs::File::create(&clip).expect("recorder overwrite");
        let mode = std::fs::metadata(&clip).expect("clip").permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

fn spawn_recorder(spec: &PipelineSpec, plan: &RecorderPlan) -> Result<Child, String> {
    let stderr = fs::File::create(&spec.log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let mut command = proc::command(&plan.program);
    command
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    proc::spawn_group(&mut command).map_err(|err| {
        cleanup(spec);
        lumen_i18n::tr_args(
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
        let _ = proc::command("kill")
            .args(["-INT", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = proc::command("taskkill")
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
    let _ = fs::remove_file(partial_path(&spec.wav_path));
}

/// Where the local streaming pass writes its WAV snapshot.
fn partial_path(wav: &Path) -> PathBuf {
    wav.with_extension("partial.wav")
}

fn stop_partial_thread(handle: Option<JoinHandle<()>>, stop: Option<Arc<AtomicBool>>) {
    if let Some(stop) = stop {
        stop.store(true, Ordering::Relaxed);
    }
    if let Some(handle) = handle {
        let _ = handle.join();
    }
}

/// Local whisper has no stdin streaming interface: live partials re-run `whisper-cli` on a
/// snapshot of the growing WAV on a helper thread. Failures and timeouts are ignored so the
/// final transcription (or an endpoint run) still produces the transcript.
fn spawn_partials(
    spec: &PipelineSpec,
    event_tx: Sender<DictationEvent>,
) -> Option<(JoinHandle<()>, Arc<AtomicBool>)> {
    let TranscriberPlan::Local {
        bin,
        model,
        language,
    } = &spec.transcriber
    else {
        return None;
    };
    let bin = bin.clone();
    let model = model.clone();
    let language = language.clone();
    let vocabulary = spec.vocabulary.clone();
    let wav_path = spec.wav_path.clone();
    let snapshot = partial_path(&wav_path);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let handle = std::thread::Builder::new()
        .name("lumen-dictation-partial".to_owned())
        .spawn(move || {
            let started = Instant::now();
            let mut last_len = 0_u64;
            let mut last_text = String::new();
            while !flag.load(Ordering::Relaxed) {
                let wait_until = Instant::now() + PARTIAL_INTERVAL;
                while Instant::now() < wait_until {
                    if flag.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                if started.elapsed() > Duration::from_secs(PARTIAL_MAX_SECONDS) {
                    return;
                }
                let Ok(len) = fs::metadata(&wav_path).map(|meta| meta.len()) else {
                    continue;
                };
                if len <= last_len || len < PARTIAL_MIN_BYTES {
                    continue;
                }
                let Ok(bytes) = fs::read(&wav_path) else {
                    continue;
                };
                let usable = bytes.len() - (bytes.len() % 2);
                if fs::write(&snapshot, &bytes[..usable]).is_err() {
                    continue;
                }
                last_len = len;
                let Ok(text) = run_whisper_until(
                    &bin,
                    &model,
                    &snapshot,
                    &language,
                    &vocabulary,
                    Some(&flag),
                    PARTIAL_TIMEOUT,
                ) else {
                    continue;
                };
                if !text.is_empty() && text != last_text {
                    last_text = text.clone();
                    if event_tx.send(DictationEvent::Partial(text)).is_err() {
                        return;
                    }
                }
            }
        })
        .ok()?;
    Some((handle, stop))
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
            return lumen_i18n::tr("state.dictation.permission_macos");
        }
        #[cfg(target_os = "windows")]
        {
            return lumen_i18n::tr("state.dictation.permission_windows");
        }
        #[cfg(target_os = "linux")]
        {
            return lumen_i18n::tr("state.dictation.permission_linux");
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            return lumen_i18n::tr("state.dictation.permission_other");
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
        return lumen_i18n::tr("state.dictation.no_microphone");
    }
    let detail = first_line(stderr);
    if detail.is_empty() {
        lumen_i18n::tr_args(
            "state.dictation.recorder_produced_nothing",
            &[("program", Arg::Str(program))],
        )
    } else {
        lumen_i18n::tr_args(
            "state.dictation.recorder_failed",
            &[("detail", Arg::Str(&detail))],
        )
    }
}

/// whisper-cli's `--prompt` argument pair for a vocabulary, or nothing when it is blank.
fn whisper_prompt_args(vocabulary: &str) -> Vec<String> {
    let vocabulary = vocabulary.trim();
    if vocabulary.is_empty() {
        return Vec::new();
    }
    vec!["--prompt".to_owned(), vocabulary.to_owned()]
}

fn run_whisper(
    bin: &Path,
    model: &Path,
    wav: &Path,
    language: &str,
    vocabulary: &str,
    abort: &AtomicBool,
) -> Result<String, String> {
    run_whisper_until(
        bin,
        model,
        wav,
        language,
        vocabulary,
        Some(abort),
        Duration::from_secs(180),
    )
}

fn run_whisper_until(
    bin: &Path,
    model: &Path,
    wav: &Path,
    language: &str,
    vocabulary: &str,
    stop: Option<&AtomicBool>,
    timeout: Duration,
) -> Result<String, String> {
    let model_text = model.to_string_lossy().into_owned();
    let wav_text = wav.to_string_lossy().into_owned();
    let mut command = proc::command(bin);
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
        .args(whisper_prompt_args(vocabulary))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_group(&mut command).map_err(|err| {
        lumen_i18n::tr_args(
            "state.dictation.local_start_failed",
            &[("detail", Arg::Str(&err.to_string()))],
        )
    })?;
    let deadline = Instant::now() + timeout;
    let captured = proc::capture_until(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: 1024 * 1024,
            grace: Duration::from_millis(250),
            timeout_grace: Duration::from_millis(120),
        },
        &mut || Instant::now() >= deadline || stop.is_some_and(|flag| flag.load(Ordering::Relaxed)),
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
            Err(lumen_i18n::tr_args(
                "state.dictation.local_failed",
                &[("detail", Arg::Str(&detail))],
            ))
        }
        WaitOutcome::TimedOut => Err(lumen_i18n::tr("state.dictation.local_timeout")),
        WaitOutcome::Failed(err) => Err(lumen_i18n::tr_args(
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
