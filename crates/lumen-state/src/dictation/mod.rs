//! Voice dictation: in-process microphone capture (a recorder program such as ffmpeg or arecord
//! only as a fallback or an override), transcription through a local whisper-cli binary or an OpenAI-compatible
//! `/audio/transcriptions` endpoint, and insertion of the transcript where typing goes: the
//! composer, the focused terminal or another focused field.
//!
//! Capture and transcription run on a worker thread. The UI polls events through the tick
//! registry, shows a recording indicator with a small input level meter and offers stop/cancel.
//! Temporary WAV files live in the system temp directory under a unique name and are removed as
//! soon as the recording ends, on every path including cancel and failure.

mod models;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use lumen_dictation::{MAX_RECORD_SECONDS, cleanup, native, worker};
use lumen_i18n::{Arg, tr, tr_args};

use lumen_dictation::detect::{DictationBackends, Recorder, RecorderKind};
use lumen_dictation::detect::{detect_current, recorder_plan};
use lumen_dictation::worker::{CaptureCmd, DictationEvent, DictationPipeline, TranscriberPlan};

/// Interval between input level readings while recording.
const LEVEL_READ_INTERVAL: Duration = Duration::from_millis(60);
/// Shortest hold that produces a transcript; a shorter press cancels the clip.
pub(crate) const MIN_HOLD_DURATION: Duration = Duration::from_millis(300);
/// Delay before a release ends a hold; a press inside it (auto-repeat) cancels it.
pub(crate) const HOLD_RELEASE_GRACE: Duration = Duration::from_millis(60);

/// The microphone the built-in capture opens. Tests never touch the real one.
fn default_microphone() -> native::MicOpener {
    if cfg!(any(test, feature = "test-support")) {
        std::sync::Arc::new(|| Err("no microphone in tests".to_owned()))
    } else {
        std::sync::Arc::new(native::open_default)
    }
}

/// How transcription is performed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationEngine {
    /// Local whisper-cli when a binary and model are configured; otherwise the endpoint.
    #[default]
    Auto,
    /// Local whisper-cli only.
    Local,
    /// OpenAI-compatible `/audio/transcriptions` endpoint only.
    Endpoint,
}

impl DictationEngine {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Local, Self::Endpoint];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Local => "Local Whisper",
            Self::Endpoint => "Endpoint",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Local => "local",
            Self::Endpoint => "endpoint",
        }
    }
}

/// Spoken language sent to the transcriber.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationLanguage {
    #[default]
    Auto,
    En,
    Ko,
    Ja,
    Zh,
    Es,
    Fr,
    De,
}

impl DictationLanguage {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::En,
        Self::Ko,
        Self::Ja,
        Self::Zh,
        Self::Es,
        Self::Fr,
        Self::De,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Detect automatically",
            Self::En => "English",
            Self::Ko => "Korean",
            Self::Ja => "Japanese",
            Self::Zh => "Chinese",
            Self::Es => "Spanish",
            Self::Fr => "French",
            Self::De => "German",
        }
    }

    /// ISO-639-1 code sent to the endpoint or whisper-cli; `None` for automatic detection.
    pub const fn code(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::En => Some("en"),
            Self::Ko => Some("ko"),
            Self::Ja => Some("ja"),
            Self::Zh => Some("zh"),
            Self::Es => Some("es"),
            Self::Fr => Some("fr"),
            Self::De => Some("de"),
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::Ko => "ko",
            Self::Ja => "ja",
            Self::Zh => "zh",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::De => "de",
        }
    }
}

/// What the composer indicator shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DictationPhase {
    #[default]
    Idle,
    Recording,
    Transcribing,
}

/// Live state of the dictation pipeline, owned by `State`.
pub(crate) struct DictationState {
    pub(crate) phase: DictationPhase,
    started: Option<Instant>,
    level: f32,
    level_at: Option<Instant>,
    /// Current recording was started by the hold shortcut and ends on its release.
    hold_active: bool,
    /// When the hold key was released; the grace delay lets auto-repeat cancel it.
    hold_released_at: Option<Instant>,
    /// Test override for the minimum hold duration (`None` uses [`MIN_HOLD_DURATION`]).
    pub(crate) min_hold_override: Option<Duration>,
    /// Latest partial transcript from the local streaming pass, while recording.
    partial: Option<String>,
    pub(crate) backends: DictationBackends,
    /// Fixed backend list for deterministic scenes and tests; `None` probes the machine.
    pub(crate) fixed_backends: Option<DictationBackends>,
    /// Test override for the built-in microphone; `None` opens the system's default one.
    pub(crate) microphone: Option<native::MicOpener>,
    /// Test override for provider keys; `None` reads the provider registry.
    pub(crate) key_override: Option<Vec<lumen_common::secrets::Secret>>,
    /// Speech model download in flight (Voice settings pane).
    model_job: Option<models::ModelJob>,
    /// Test override for the model download base URL.
    pub(crate) model_base_override: Option<String>,
    pipeline: Option<DictationPipeline>,
    temp_path: Option<PathBuf>,
    session_id: Option<String>,
}

impl std::fmt::Debug for DictationState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DictationState")
            .field("phase", &self.phase)
            .field("level", &self.level)
            .field("backends", &self.backends)
            .field("pipeline", &self.pipeline.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for DictationState {
    fn default() -> Self {
        Self {
            phase: DictationPhase::Idle,
            started: None,
            level: 0.0,
            level_at: None,
            hold_active: false,
            hold_released_at: None,
            min_hold_override: None,
            partial: None,
            backends: DictationBackends::default(),
            fixed_backends: None,
            key_override: None,
            microphone: None,
            model_job: None,
            model_base_override: None,
            pipeline: None,
            temp_path: None,
            session_id: None,
        }
    }
}

impl Drop for DictationState {
    fn drop(&mut self) {
        if let Some(pipeline) = self.pipeline.take() {
            pipeline.cancel_and_wait();
        }
    }
}

impl DictationState {
    /// True while capture or transcription work is in flight.
    pub(crate) fn is_pending(&self) -> bool {
        self.model_job.is_some() || self.pipeline.is_some()
    }
}

impl State {
    // ---- public view accessors ---------------------------------------------------------------

    /// Current dictation phase (idle, recording or transcribing).
    pub fn dictation_phase(&self) -> DictationPhase {
        self.composer.dictation.phase
    }

    /// Seconds since the current recording or transcription started (0 when idle).
    pub fn dictation_elapsed_secs(&self) -> u64 {
        self.composer
            .dictation
            .started
            .map_or(0, |started| started.elapsed().as_secs())
    }

    /// Smoothed input level in `0.0..=1.0` while recording.
    pub fn dictation_level(&self) -> f32 {
        self.composer.dictation.level
    }

    /// Latest partial transcript while recording, when the engine streams one.
    pub fn dictation_partial(&self) -> Option<&str> {
        self.composer.dictation.partial.as_deref()
    }

    /// Last detected recorder, local whisper and endpoint backends.
    pub fn dictation_backends(&self) -> &DictationBackends {
        &self.composer.dictation.backends
    }

    // ---- settings actions --------------------------------------------------------------------

    /// Probe the machine for audio recorders and transcription tools and store the result.
    pub fn refresh_dictation_backends(&mut self) {
        if let Some(fixed) = &self.composer.dictation.fixed_backends {
            self.composer.dictation.backends = fixed.clone();
            return;
        }
        let path_var = lumen_common::proc::login_env::var_os("PATH").unwrap_or_default();
        let mut backends = detect_current(&path_var);
        let prefs = &self.app.settings_ui.prefs;
        backends.whisper_model = if prefs.dictation_whisper_model.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(prefs.dictation_whisper_model.trim()))
        };
        backends.whisper_model_exists = backends
            .whisper_model
            .as_ref()
            .is_some_and(|path| path.is_file());
        match self
            .models
            .providers
            .transcription_target(&self.models.provider, &prefs.dictation_endpoint)
        {
            Ok(target) => {
                let keys = self
                    .composer
                    .dictation
                    .key_override
                    .clone()
                    .unwrap_or(target.keys);
                backends.endpoint = Some(target.endpoint);
                backends.endpoint_keys = keys.len();
                backends.endpoint_problem = None;
            }
            Err(problem) => {
                backends.endpoint = None;
                backends.endpoint_keys = 0;
                backends.endpoint_problem = Some(problem);
            }
        }
        backends.probed = true;
        self.composer.dictation.backends = backends;
    }

    pub fn set_dictation_engine(&mut self, engine: DictationEngine) {
        self.app.settings_ui.prefs.dictation_engine = engine;
        self.save_prefs();
        self.status = StatusMessage::info(tr_args(
            "state.dictation.engine_set",
            &[("engine", Arg::Str(engine.label()))],
        ));
    }

    pub fn set_dictation_language(&mut self, language: DictationLanguage) {
        self.app.settings_ui.prefs.dictation_language = language;
        self.save_prefs();
        self.status = StatusMessage::info(tr_args(
            "state.dictation.language_set",
            &[("language", Arg::Str(language.label()))],
        ));
    }

    /// Stop recording on its own after a pause once speech was heard.
    pub fn set_dictation_silence_stop(&mut self, on: bool) {
        self.app.settings_ui.prefs.dictation_silence_stop = on;
        self.save_prefs();
        let id = if on {
            "state.dictation.silence_stop_on"
        } else {
            "state.dictation.silence_stop_off"
        };
        self.status = StatusMessage::info(tr(id));
    }

    pub fn set_dictation_endpoint(&mut self, endpoint: &str) {
        self.app.settings_ui.prefs.dictation_endpoint = endpoint.trim().to_owned();
        self.save_prefs();
        self.refresh_dictation_backends();
        self.status = StatusMessage::info(tr("state.dictation.endpoint_saved"));
    }

    pub fn set_dictation_model(&mut self, model: &str) {
        self.app.settings_ui.prefs.dictation_model = model.trim().to_owned();
        self.save_prefs();
        self.status = StatusMessage::info(tr("state.dictation.model_saved"));
    }

    /// Deterministic backend fixture for headless scenes (no machine probing).
    pub(crate) fn scene_dictation_fixture(&mut self) {
        let backends = DictationBackends {
            probed: true,
            recorders: vec![
                Recorder {
                    kind: RecorderKind::Ffmpeg,
                    program: PathBuf::from("ffmpeg"),
                },
                Recorder {
                    kind: RecorderKind::Sox,
                    program: PathBuf::from("sox"),
                },
            ],
            whisper: Some(PathBuf::from("whisper-cli")),
            whisper_model: Some(PathBuf::from("/models/ggml-base.bin")),
            whisper_model_exists: true,
            endpoint: Some("https://apis.opengateway.ai/v1/audio/transcriptions".to_owned()),
            endpoint_keys: 1,
            endpoint_problem: None,
        };
        self.composer.dictation.backends = backends.clone();
        self.composer.dictation.fixed_backends = Some(backends);
    }

    /// Deterministic recording state for the composer scene: live indicator, elapsed clock and
    /// a fixed input level, without starting a recorder.
    pub(crate) fn scene_dictation_recording(&mut self) {
        self.composer.dictation.phase = DictationPhase::Recording;
        // Started an hour from now: `elapsed()` saturates at zero, so the readout stays "0:00"
        // however late the snapshot is taken.
        self.composer.dictation.started = Some(
            Instant::now()
                .checked_add(Duration::from_secs(3600))
                .unwrap_or_else(Instant::now),
        );
        self.composer.dictation.level = 0.58;
        self.composer.dictation.session_id =
            self.active_session().map(|session| session.id.clone());
        self.announce_recording();
    }

    pub fn set_dictation_whisper_model(&mut self, path: &str) {
        self.app.settings_ui.prefs.dictation_whisper_model = path.trim().to_owned();
        self.save_prefs();
        self.refresh_dictation_backends();
        self.status = StatusMessage::info(tr("state.dictation.whisper_model_saved"));
    }

    // ---- start / stop / cancel ---------------------------------------------------------------

    /// A hold key press or release from the window host. Returns `true` for the hold variants;
    /// every other key takes the normal path.
    pub(crate) fn dictation_hold_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        match key {
            lumen_input::KeyInput::HoldPressed(chord) => {
                if self.keys_recording() {
                    self.record_hold_chord(*chord);
                    return true;
                }
                if self.modal_open() || self.palette.picker != crate::types::PickerKind::None {
                    return true;
                }
                if self.app.keys.map.matches_hold(*chord) {
                    self.hold_dictation_pressed();
                }
                true
            }
            lumen_input::KeyInput::HoldReleased => {
                if !self.keys_recording() {
                    self.hold_dictation_released();
                }
                true
            }
            _ => false,
        }
    }

    /// The hold shortcut went down: start when idle; a repeated press cancels a pending release.
    pub(crate) fn hold_dictation_pressed(&mut self) {
        match self.composer.dictation.phase {
            DictationPhase::Idle => {
                self.start_dictation();
                if self.composer.dictation.phase == DictationPhase::Recording {
                    self.composer.dictation.hold_active = true;
                    self.composer.dictation.hold_released_at = None;
                }
            }
            DictationPhase::Recording => {
                if self.composer.dictation.hold_active {
                    self.composer.dictation.hold_released_at = None;
                }
            }
            DictationPhase::Transcribing => {}
        }
    }

    /// The hold shortcut went up: end the recording after the release grace.
    pub(crate) fn hold_dictation_released(&mut self) {
        if self.composer.dictation.phase == DictationPhase::Recording
            && self.composer.dictation.hold_active
            && self.composer.dictation.hold_released_at.is_none()
        {
            self.composer.dictation.hold_released_at = Some(Instant::now());
        }
    }

    fn finish_hold_release(&mut self, released_at: Instant) {
        if self.composer.dictation.phase != DictationPhase::Recording {
            self.composer.dictation.hold_active = false;
            return;
        }
        let min_hold = self
            .composer
            .dictation
            .min_hold_override
            .unwrap_or(MIN_HOLD_DURATION);
        let held = self
            .composer
            .dictation
            .started
            .map_or(Duration::MAX, |started| {
                released_at.saturating_duration_since(started)
            });
        self.composer.dictation.hold_active = false;
        if held < min_hold {
            self.cancel_dictation();
            self.status = StatusMessage::info(tr("state.dictation.hold_too_short"));
        } else {
            self.stop_dictation();
        }
    }

    /// Mic button and shortcut entry: start when idle, stop when recording, cancel while
    /// transcribing.
    pub fn toggle_dictation(&mut self) {
        match self.composer.dictation.phase {
            DictationPhase::Idle => self.start_dictation(),
            DictationPhase::Recording => self.stop_dictation(),
            DictationPhase::Transcribing => self.cancel_dictation(),
        }
    }

    /// Start recording into a temporary WAV and transcribe when stopped.
    pub fn start_dictation(&mut self) {
        if self.composer.dictation.phase != DictationPhase::Idle {
            return;
        }
        self.refresh_dictation_backends();
        let recorders = &self.composer.dictation.backends.recorders;
        let Some(first) = recorders.first().map(|recorder| recorder.kind) else {
            self.status = StatusMessage::error(tr("state.dictation.no_recorder"));
            return;
        };
        // The built-in capture keeps the first recorder program as its fallback.
        let external = recorders
            .iter()
            .find(|recorder| recorder.kind != RecorderKind::Native)
            .cloned();
        let microphone = (first == RecorderKind::Native).then(|| {
            self.composer
                .dictation
                .microphone
                .clone()
                .unwrap_or_else(default_microphone)
        });
        let language = self.app.settings_ui.prefs.dictation_language;
        let (wav_path, log_path) = unique_temp_paths();
        let planned =
            external.map(|recorder| recorder_plan(&recorder, &wav_path, MAX_RECORD_SECONDS));
        let recorder = match planned {
            Some(Ok(plan)) => Some(plan),
            Some(Err(message)) if microphone.is_none() => {
                self.status = StatusMessage::error(message);
                return;
            }
            _ => None,
        };
        let transcriber = match self.resolve_transcriber(language) {
            Ok(plan) => plan,
            Err(message) => {
                self.status = StatusMessage::error(message);
                return;
            }
        };
        // Unbounded: Stop and Cancel presses.
        let (tx, cmd_rx) = std::sync::mpsc::channel();
        // Unbounded: a few states, and one partial text per finished transcription.
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        // Unbounded: closes once.
        let (release, released) = std::sync::mpsc::channel();
        let abort = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let spec = worker::PipelineSpec {
            abort: std::sync::Arc::clone(&abort),
            release,
            recorder,
            microphone,
            wav_path: wav_path.clone(),
            log_path,
            max_seconds: MAX_RECORD_SECONDS,
            transcriber,
            language: self.lang(),
            silence_auto_stop: self.app.settings_ui.prefs.dictation_silence_stop,
            vocabulary: vocabulary_prompt(&self.app.settings_ui.prefs.voice_vocabulary),
        };
        let spawned = std::thread::Builder::new()
            .name("lumen-dictation".to_owned())
            .spawn(move || worker::run(spec, cmd_rx, event_tx));
        if let Err(err) = spawned {
            self.status = StatusMessage::error(tr_args(
                "state.dictation.thread_failed",
                &[("err", Arg::Str(&err.to_string()))],
            ));
            return;
        }
        let now = Instant::now();
        self.composer.dictation.phase = DictationPhase::Recording;
        self.composer.dictation.started = Some(now);
        self.composer.dictation.level = 0.0;
        self.composer.dictation.level_at = Some(now);
        self.composer.dictation.hold_active = false;
        self.composer.dictation.hold_released_at = None;
        self.composer.dictation.partial = None;
        self.composer.dictation.temp_path = Some(wav_path);
        self.composer.dictation.session_id =
            self.active_session().map(|session| session.id.clone());
        self.composer.dictation.pipeline = Some(DictationPipeline {
            tx,
            rx: event_rx,
            abort,
            released,
        });
        // The transcript goes where typing goes now; only with nothing else holding the keys is
        // that the composer.
        if !self.terminal_input_active() && !self.editor_has_keys() {
            self.focus_composer_for_dictation();
        }
        self.announce_recording();
    }

    /// The status line of a recording, with the chord that stops it.
    fn announce_recording(&mut self) {
        let keys = self.shortcut_label("chat.dictation");
        let hint = if keys.is_empty() {
            tr("state.dictation.recording_hint_unbound")
        } else {
            tr_args(
                "state.dictation.recording_hint",
                &[("shortcut", Arg::Str(&keys))],
            )
        };
        self.status = StatusMessage::info(hint);
    }

    fn focus_composer_for_dictation(&mut self) {
        self.set_focus(crate::types::FocusArea::Chat);
        self.set_focused_group(lumen_core::dock::PRIMARY_GROUP);
    }

    /// The composer's microphone button: what is said goes into the composer, whatever had the
    /// keys before.
    pub fn toggle_composer_dictation(&mut self) {
        if self.composer.dictation.phase == DictationPhase::Idle {
            self.focus_composer_for_dictation();
        }
        self.toggle_dictation();
    }

    /// Stop recording and hand the clip to the transcriber.
    pub fn stop_dictation(&mut self) {
        if self.composer.dictation.phase != DictationPhase::Recording {
            return;
        }
        if let Some(pipeline) = &self.composer.dictation.pipeline {
            let _ = pipeline.tx.send(CaptureCmd::Stop);
        }
        self.composer.dictation.phase = DictationPhase::Transcribing;
        self.composer.dictation.started = Some(Instant::now());
        self.composer.dictation.level = 0.0;
        self.composer.dictation.hold_active = false;
        self.composer.dictation.hold_released_at = None;
        self.composer.dictation.temp_path = None;
        self.status = StatusMessage::info(tr("state.dictation.transcribing"));
    }

    /// Abandon the recording or transcription; the draft is left untouched.
    pub fn cancel_dictation(&mut self) {
        if self.composer.dictation.phase == DictationPhase::Idle
            && self.composer.dictation.pipeline.is_none()
        {
            return;
        }
        if let Some(pipeline) = self.composer.dictation.pipeline.take() {
            pipeline.cancel();
        }
        self.composer.dictation.phase = DictationPhase::Idle;
        self.composer.dictation.started = None;
        self.composer.dictation.level = 0.0;
        self.composer.dictation.level_at = None;
        self.composer.dictation.hold_active = false;
        self.composer.dictation.hold_released_at = None;
        self.composer.dictation.partial = None;
        self.composer.dictation.temp_path = None;
        self.composer.dictation.session_id = None;
        self.status = StatusMessage::info(tr("state.dictation.cancelled"));
    }

    fn resolve_transcriber(&self, language: DictationLanguage) -> Result<TranscriberPlan, String> {
        let prefs = &self.app.settings_ui.prefs;
        let language_code = language.code().unwrap_or("auto");
        let engine = prefs.dictation_engine;
        let local_problem =
            match local_plan(&self.composer.dictation.backends, prefs, language_code) {
                Some(plan) => {
                    if engine == DictationEngine::Auto || engine == DictationEngine::Local {
                        return Ok(plan);
                    }
                    Some(tr("state.dictation.local_unavailable"))
                }
                None => Some(local_issue(&self.composer.dictation.backends, prefs)),
            };
        let endpoint_plan = self.resolve_endpoint_transcriber(language_code);
        match engine {
            DictationEngine::Local => {
                Err(local_problem.unwrap_or_else(|| tr("state.dictation.local_unavailable")))
            }
            DictationEngine::Endpoint => endpoint_plan,
            DictationEngine::Auto => match endpoint_plan {
                Ok(plan) => Ok(plan),
                Err(endpoint_problem) => match local_problem {
                    Some(local_problem) => Err(format!("{local_problem}\n{endpoint_problem}")),
                    None => Err(endpoint_problem),
                },
            },
        }
    }

    fn resolve_endpoint_transcriber(&self, language: &str) -> Result<TranscriberPlan, String> {
        let prefs = &self.app.settings_ui.prefs;
        let target = self
            .models
            .providers
            .transcription_target(&self.models.provider, &prefs.dictation_endpoint)
            .map_err(|problem| {
                tr_args(
                    "state.dictation.endpoint_problem",
                    &[("problem", Arg::Str(&problem))],
                )
            })?;
        let keys = self
            .composer
            .dictation
            .key_override
            .clone()
            .unwrap_or(target.keys);
        if keys.iter().all(|key| key.expose().trim().is_empty()) {
            return Err(tr("state.dictation.endpoint_no_key"));
        }
        let model = if prefs.dictation_model.trim().is_empty() {
            "whisper-1".to_owned()
        } else {
            prefs.dictation_model.trim().to_owned()
        };
        Ok(TranscriberPlan::Endpoint {
            endpoint: target.endpoint,
            keys,
            model,
            language: language.to_owned(),
        })
    }

    // ---- tick polling ------------------------------------------------------------------------

    /// Apply worker events, update the input level and insert finished transcripts.
    pub(super) fn poll_dictation(&mut self) -> bool {
        let mut changed = self.poll_voice_model_job();
        if let Some(released_at) = self.composer.dictation.hold_released_at
            && released_at.elapsed() >= HOLD_RELEASE_GRACE
        {
            self.composer.dictation.hold_released_at = None;
            self.finish_hold_release(released_at);
            changed = true;
        }
        let mut events = Vec::new();
        if let Some(pipeline) = &self.composer.dictation.pipeline {
            while let Ok(event) = pipeline.rx.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            changed |= self.apply_dictation_event(event);
        }
        if self.composer.dictation.phase == DictationPhase::Recording {
            let due = self
                .composer
                .dictation
                .level_at
                .is_none_or(|at| at.elapsed() >= LEVEL_READ_INTERVAL);
            if due && let Some(path) = &self.composer.dictation.temp_path {
                let level = read_level(path);
                let next = (self.composer.dictation.level * 0.55 + level * 0.45).clamp(0.0, 1.0);
                self.composer.dictation.level_at = Some(Instant::now());
                if (next - self.composer.dictation.level).abs() > 0.01 {
                    self.composer.dictation.level = next;
                    changed = true;
                }
            }
        }
        changed
    }

    fn apply_dictation_event(&mut self, event: DictationEvent) -> bool {
        match event {
            DictationEvent::Transcribing => {
                self.composer.dictation.phase = DictationPhase::Transcribing;
                self.composer.dictation.level = 0.0;
                self.composer.dictation.temp_path = None;
                true
            }
            DictationEvent::Partial(text) => {
                if self.composer.dictation.phase == DictationPhase::Recording {
                    let text = text.trim();
                    if !text.is_empty() && self.composer.dictation.partial.as_deref() != Some(text)
                    {
                        self.composer.dictation.partial = Some(text.to_owned());
                        return true;
                    }
                }
                false
            }
            DictationEvent::Done(text) => {
                self.clear_dictation_after_job();
                let text = text.trim();
                if text.is_empty() {
                    self.status = StatusMessage::info(tr("state.dictation.no_speech"));
                    return true;
                }
                let cleaned;
                let text = if self.pane_prefs().remove_fillers {
                    cleaned = cleanup::remove_fillers(text);
                    if cleaned.is_empty() {
                        self.status = StatusMessage::info(tr("state.dictation.no_speech"));
                        return true;
                    }
                    cleaned.as_str()
                } else {
                    text
                };
                if !self.insert_dictation(text) {
                    self.status = StatusMessage::info(tr("state.dictation.discarded"));
                    return true;
                }
                self.status = StatusMessage::info(tr_args(
                    "a11y_i18n.plural.state.dictation.done",
                    &[("chars", Arg::Usize(text.chars().count()))],
                ));
                true
            }
            DictationEvent::Failed(message) => {
                self.clear_dictation_after_job();
                self.status = StatusMessage::error(message);
                true
            }
            DictationEvent::Cancelled => {
                self.clear_dictation_after_job();
                true
            }
        }
    }

    /// Put the transcript where typing goes: the focused terminal (as a paste, never run), or
    /// whatever field has the keys. False when the composer it was meant for now belongs to
    /// another chat.
    fn insert_dictation(&mut self, text: &str) -> bool {
        if self.terminal_input_active() {
            self.terminal_request_paste(text);
            return true;
        }
        let current = self.active_session().map(|session| session.id.clone());
        if !self.editor_has_keys()
            && self.composer.dictation.session_id.is_some()
            && self.composer.dictation.session_id != current
        {
            return false;
        }
        self.handle_key(lumen_input::KeyInput::Text(text.to_owned()));
        true
    }

    fn clear_dictation_after_job(&mut self) {
        self.composer.dictation.pipeline = None;
        self.composer.dictation.phase = DictationPhase::Idle;
        self.composer.dictation.started = None;
        self.composer.dictation.level = 0.0;
        self.composer.dictation.level_at = None;
        self.composer.dictation.hold_active = false;
        self.composer.dictation.hold_released_at = None;
        self.composer.dictation.partial = None;
        self.composer.dictation.temp_path = None;
        self.composer.dictation.session_id = None;
    }
}

fn local_issue(backends: &DictationBackends, prefs: &crate::settings::Prefs) -> String {
    let model = prefs.dictation_whisper_model.trim();
    if backends.whisper.is_none() {
        tr("state.dictation.local_no_binary")
    } else if model.is_empty() {
        tr("state.dictation.local_no_model")
    } else {
        tr_args(
            "state.dictation.local_model_missing",
            &[("path", Arg::Str(model))],
        )
    }
}

/// The Voice vocabulary setting (terms split by commas or new lines) as one prompt line such as
/// `Lumen, Kubernetes, Hyun-woo`, or an empty string when no term is set. Capped so a long list
/// stays inside the transcriber's prompt window.
pub(crate) fn vocabulary_prompt(raw: &str) -> String {
    let terms: Vec<&str> = raw
        .split([',', '\n', ';'])
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .collect();
    let joined = terms.join(", ");
    joined.chars().take(400).collect()
}

fn local_plan(
    backends: &DictationBackends,
    prefs: &crate::settings::Prefs,
    language: &str,
) -> Option<TranscriberPlan> {
    let bin = backends.whisper.clone()?;
    let model = prefs.dictation_whisper_model.trim();
    if model.is_empty() || !std::path::Path::new(model).is_file() {
        return None;
    }
    Some(TranscriberPlan::Local {
        bin,
        model: PathBuf::from(model),
        language: language.to_owned(),
    })
}

fn unique_temp_paths() -> (PathBuf, PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let dir = std::env::temp_dir();
    let stem = format!("lumen-dictation-{}-{seq}-{nanos}", std::process::id());
    (
        dir.join(format!("{stem}.wav")),
        dir.join(format!("{stem}.log")),
    )
}

/// Peak level of the newest PCM frames in a growing WAV file, in `0.0..=1.0`.
fn read_level(path: &std::path::Path) -> f32 {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return 0.0;
    };
    let Ok(meta) = file.metadata() else {
        return 0.0;
    };
    let len = meta.len();
    if len <= 44 {
        return 0.0;
    }
    let tail = 4096_u64.min(len - 44);
    let start = len - tail - (tail % 2);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return 0.0;
    }
    let mut buf = vec![0u8; tail as usize];
    let Ok(n) = file.read(&mut buf) else {
        return 0.0;
    };
    buf.truncate(n - (n % 2));
    let mut peak = 0_i32;
    for pair in buf.as_chunks::<2>().0 {
        let value = i32::from(i16::from_le_bytes([pair[0], pair[1]]));
        peak = peak.max(value.abs());
    }
    (peak as f32 / 32768.0).clamp(0.0, 1.0)
}
