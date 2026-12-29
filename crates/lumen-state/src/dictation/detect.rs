//! What can record: the built-in capture, external recorders (a fallback and an override) and
//! whisper-cli, with the per-platform recorder command lines that write a 16 kHz mono 16-bit
//! WAV clip of bounded length.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// External recorder implementations understood by the capture worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecorderKind {
    /// In-process capture; no program.
    Native,
    Ffmpeg,
    Sox,
    Arecord,
    Parecord,
}

impl RecorderKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Native if cfg!(target_os = "macos") => "CoreAudio",
            Self::Native if cfg!(windows) => "WASAPI",
            Self::Native => "ALSA",
            Self::Ffmpeg => "ffmpeg",
            Self::Sox => "sox",
            Self::Arecord => "arecord",
            Self::Parecord => "parecord",
        }
    }

    pub fn from_program_name(name: &str) -> Option<Self> {
        let stem = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .trim_end_matches(".exe")
            .to_ascii_lowercase();
        match stem.as_str() {
            "built-in" => Some(Self::Native),
            "ffmpeg" => Some(Self::Ffmpeg),
            "sox" | "rec" => Some(Self::Sox),
            "arecord" => Some(Self::Arecord),
            "parecord" | "parec" => Some(Self::Parecord),
            _ => None,
        }
    }
}

/// One detected recorder executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorder {
    pub kind: RecorderKind,
    pub program: PathBuf,
}

impl Recorder {
    pub fn label(&self) -> &'static str {
        self.kind.label()
    }
}

/// What the machine offers for dictation right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DictationBackends {
    pub probed: bool,
    pub recorders: Vec<Recorder>,
    pub whisper: Option<PathBuf>,
    pub whisper_model: Option<PathBuf>,
    pub whisper_model_exists: bool,
    pub endpoint: Option<String>,
    pub endpoint_keys: usize,
    pub endpoint_problem: Option<String>,
}

impl DictationBackends {
    /// Recorder labels in detection order, for the settings status card.
    pub fn recorder_names(&self) -> Vec<&'static str> {
        self.recorders.iter().map(Recorder::label).collect()
    }
}

/// Command line for one recorder writing `wav` with a `max_seconds` upper bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecorderPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Detect everything on the current machine.
pub(crate) fn detect_current(path_var: &OsStr) -> DictationBackends {
    let recorder_override = lumen_common::proc::login_env::var("LUMEN_DICTATION_RECORDER").ok();
    let whisper_override = lumen_common::proc::login_env::var("LUMEN_WHISPER_BIN").ok();
    let mut backends = detect_in(
        path_var,
        recorder_override.as_deref(),
        whisper_override.as_deref(),
    );
    // Without an override the built-in capture comes first; recorder programs stand behind it.
    if recorder_override.is_none_or(|raw| raw.trim().is_empty()) {
        backends.recorders.insert(
            0,
            Recorder {
                kind: RecorderKind::Native,
                program: PathBuf::new(),
            },
        );
    }
    backends
}

/// Detect recorders and whisper-cli under an explicit PATH, with optional program overrides.
#[cfg(test)]
fn detect_tools(path_var: &OsStr) -> DictationBackends {
    detect_in(path_var, None, None)
}

fn detect_in(
    path_var: &OsStr,
    recorder_override: Option<&str>,
    whisper_override: Option<&str>,
) -> DictationBackends {
    let mut backends = DictationBackends {
        probed: true,
        ..DictationBackends::default()
    };
    if let Some(raw) = recorder_override
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
    {
        if let Some(recorder) = resolve_recorder_override(raw, path_var) {
            backends.recorders.push(recorder);
        }
        if !backends.recorders.is_empty() {
            backends.whisper = detect_whisper(path_var, whisper_override);
            return backends;
        }
    }
    for name in recorder_candidates() {
        if let Some(program) = find_program(name, path_var)
            && let Some(kind) = RecorderKind::from_program_name(name)
        {
            backends.recorders.push(Recorder { kind, program });
        }
    }
    backends.whisper = detect_whisper(path_var, whisper_override);
    backends
}

fn resolve_recorder_override(raw: &str, path_var: &OsStr) -> Option<Recorder> {
    let path = Path::new(raw);
    if RecorderKind::from_program_name(raw) == Some(RecorderKind::Native) {
        return Some(Recorder {
            kind: RecorderKind::Native,
            program: PathBuf::new(),
        });
    }
    let program = if path.components().count() > 1 {
        is_executable(path).then(|| path.to_path_buf())
    } else {
        find_program(raw, path_var)
    }?;
    let kind = RecorderKind::from_program_name(raw).or_else(|| {
        program
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(RecorderKind::from_program_name)
    })?;
    Some(Recorder { kind, program })
}

fn detect_whisper(path_var: &OsStr, override_bin: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = override_bin.map(str::trim).filter(|raw| !raw.is_empty()) {
        let path = Path::new(raw);
        if path.components().count() > 1 {
            if is_executable(path) {
                return Some(path.to_path_buf());
            }
        } else if let Some(found) = find_program(raw, path_var) {
            return Some(found);
        }
    }
    for name in ["whisper-cli", "whisper-cpp", "whisper"] {
        if let Some(program) = find_program(name, path_var) {
            return Some(program);
        }
    }
    None
}

const fn recorder_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "macos")]
    {
        &["ffmpeg", "sox"]
    }
    #[cfg(target_os = "linux")]
    {
        &["parecord", "arecord", "ffmpeg", "sox"]
    }
    #[cfg(target_os = "windows")]
    {
        &["ffmpeg", "sox"]
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        &["ffmpeg", "sox"]
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Find an executable named `program` in `path_var` without invoking a shell.
fn find_program(program: &str, path_var: &OsStr) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let direct = Path::new(program);
    if direct.components().count() > 1 {
        return is_executable(direct).then(|| direct.to_path_buf());
    }
    lumen_core::proc::find_on_path(program, path_var)
        .filter(|path| lumen_common::host::allows(path))
}

/// Build the recorder command line for `recorder` writing `wav` with `max_seconds` bound.
pub(crate) fn recorder_plan(
    recorder: &Recorder,
    wav: &Path,
    max_seconds: u32,
) -> Result<RecorderPlan, String> {
    let wav_text = wav.to_string_lossy().into_owned();
    let secs = max_seconds.to_string();
    let args = match recorder.kind {
        // The built-in capture runs no program.
        RecorderKind::Native => return Err(String::new()),
        RecorderKind::Ffmpeg => ffmpeg_args(recorder, &wav_text, &secs)?,
        RecorderKind::Sox => sox_args(&wav_text, &secs),
        RecorderKind::Arecord => vec![
            "-q".to_owned(),
            "-f".to_owned(),
            "S16_LE".to_owned(),
            "-r".to_owned(),
            "16000".to_owned(),
            "-c".to_owned(),
            "1".to_owned(),
            "-d".to_owned(),
            secs,
            "-t".to_owned(),
            "wav".to_owned(),
            wav_text,
        ],
        RecorderKind::Parecord => vec![
            "--file-format=wav".to_owned(),
            "--format=s16le".to_owned(),
            "--rate=16000".to_owned(),
            "--channels=1".to_owned(),
            wav_text,
        ],
    };
    Ok(RecorderPlan {
        program: recorder.program.clone(),
        args,
    })
}

fn common_wav_tail(wav: &str, secs: &str) -> Vec<String> {
    vec![
        "-t".to_owned(),
        secs.to_owned(),
        "-ac".to_owned(),
        "1".to_owned(),
        "-ar".to_owned(),
        "16000".to_owned(),
        "-c:a".to_owned(),
        "pcm_s16le".to_owned(),
        "-y".to_owned(),
        wav.to_owned(),
    ]
}

fn sox_args(wav: &str, secs: &str) -> Vec<String> {
    #[cfg(target_os = "windows")]
    let input = vec!["-t".to_owned(), "waveaudio".to_owned()];
    #[cfg(not(target_os = "windows"))]
    let input = vec!["-d".to_owned()];
    let mut args = vec!["-q".to_owned()];
    args.extend(input);
    args.extend([
        "-c".to_owned(),
        "1".to_owned(),
        "-r".to_owned(),
        "16000".to_owned(),
        "-b".to_owned(),
        "16".to_owned(),
        wav.to_owned(),
        "trim".to_owned(),
        "0".to_owned(),
        secs.to_owned(),
    ]);
    args
}

#[cfg(target_os = "macos")]
fn ffmpeg_args(_recorder: &Recorder, wav: &str, secs: &str) -> Result<Vec<String>, String> {
    let mut args = vec![
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-f".to_owned(),
        "avfoundation".to_owned(),
        "-i".to_owned(),
        ":default".to_owned(),
    ];
    args.extend(common_wav_tail(wav, secs));
    Ok(args)
}

#[cfg(target_os = "linux")]
fn ffmpeg_args(_recorder: &Recorder, wav: &str, secs: &str) -> Result<Vec<String>, String> {
    let mut args = vec![
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-f".to_owned(),
        "pulse".to_owned(),
        "-i".to_owned(),
        "default".to_owned(),
    ];
    args.extend(common_wav_tail(wav, secs));
    Ok(args)
}

#[cfg(target_os = "windows")]
fn ffmpeg_args(recorder: &Recorder, wav: &str, secs: &str) -> Result<Vec<String>, String> {
    let device = windows_audio_device(&recorder.program)?;
    Ok(dshow_args(&device, wav, secs))
}

/// The `DirectShow` capture command for one named microphone.
#[cfg(any(target_os = "windows", test))]
fn dshow_args(device: &str, wav: &str, secs: &str) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-f".to_owned(),
        "dshow".to_owned(),
        "-i".to_owned(),
        format!("audio={device}"),
    ];
    args.extend(common_wav_tail(wav, secs));
    args
}

#[cfg(target_os = "windows")]
fn windows_audio_device(ffmpeg: &Path) -> Result<String, String> {
    use std::process::Stdio;
    use std::time::Duration;
    let mut command = lumen_common::proc::command(lumen_common::host::program(ffmpeg));
    command
        .args([
            "-hide_banner",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = lumen_common::proc::spawn_group(&mut command).map_err(|err| {
        lumen_i18n::tr_with(
            "korean.msg.could_not_list_directshow_devices",
            &[("err", &err)],
        )
    })?;
    let captured = lumen_common::proc::capture(
        &mut child,
        lumen_common::proc::CaptureLimits {
            timeout: Duration::from_secs(4),
            max_bytes: 64 * 1024,
            grace: Duration::from_millis(200),
            timeout_grace: Duration::from_millis(100),
        },
    );
    let mut text = String::from_utf8_lossy(&captured.stderr).into_owned();
    text.push_str(&String::from_utf8_lossy(&captured.stdout));
    parse_dshow_audio_device(&text)
        .ok_or_else(|| lumen_i18n::tr("korean.msg.no_directshow_microphone_was_found_conne"))
}

/// Extract the first audio device name from `ffmpeg -list_devices true` output.
#[cfg(any(target_os = "windows", test))]
fn parse_dshow_audio_device(output: &str) -> Option<String> {
    let mut in_audio = false;
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("directshow audio devices") {
            in_audio = true;
            continue;
        }
        if lower.contains("directshow video devices") {
            in_audio = false;
            continue;
        }
        // ffmpeg 5 and later prints no section headings and tags each device instead.
        if !in_audio && !lower.trim_end().ends_with("(audio)") {
            continue;
        }
        let Some(name) = line.split('"').nth(1) else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() {
            return Some(name.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_audio_device_name_from_dshow_list() {
        let output = r#"
[dshow @ 0x1] "Integrated Camera" (video)
[dshow @ 0x1]   Alternative name "@device_pnp_\\?\usb#vid_1"
[dshow @ 0x1] DirectShow audio devices
[dshow @ 0x1]  "Microphone (USB Audio)" (audio)
[dshow @ 0x1]     Alternative name "@device_cm_{33D9A762}"
[dshow @ 0x1] "Line In (Realtek)" (audio)
"#;
        assert_eq!(
            parse_dshow_audio_device(output).as_deref(),
            Some("Microphone (USB Audio)")
        );
        assert_eq!(parse_dshow_audio_device("no devices"), None);
    }

    #[test]
    fn parses_tagged_dshow_list_without_section_headings() {
        let output = r#"
[dshow @ 0x1] "Integrated Camera" (video)
[dshow @ 0x1]   Alternative name "@device_pnp_usb"
[dshow @ 0x1] "Microphone (Realtek Audio)" (audio)
"#;
        assert_eq!(
            parse_dshow_audio_device(output).as_deref(),
            Some("Microphone (Realtek Audio)")
        );
    }

    #[test]
    fn detects_recorders_from_path_in_platform_order() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dict", "detect");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("bin dir");
        for name in ["ffmpeg", "sox", "arecord", "parecord", "whisper-cli"] {
            let path = bin.join(name);
            std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("write script");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut perms = std::fs::metadata(&path).expect("meta").permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&path, perms).expect("chmod");
            }
        }
        let backends = detect_tools(bin.as_os_str());
        assert!(backends.probed);
        let names: Vec<&str> = backends.recorder_names();
        #[cfg(target_os = "linux")]
        assert_eq!(names, vec!["parecord", "arecord", "ffmpeg", "sox"]);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        assert_eq!(names, vec!["ffmpeg", "sox"]);
        assert!(backends.whisper.is_some());
    }

    #[test]
    fn recorder_plans_carry_wav_and_bound() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dict", "plan");
        let wav = dir.join("clip.wav");
        let ffmpeg = Recorder {
            kind: RecorderKind::Ffmpeg,
            program: PathBuf::from("/usr/bin/ffmpeg"),
        };
        // Windows asks the program for a microphone before it can build the command, so a
        // missing ffmpeg is an error there; `dshow_args` below covers the command itself.
        #[cfg(target_os = "windows")]
        assert!(recorder_plan(&ffmpeg, &wav, 120).is_err());
        #[cfg(not(target_os = "windows"))]
        {
            let plan = recorder_plan(&ffmpeg, &wav, 120).expect("ffmpeg plan");
            assert_eq!(
                plan.args.last().map(String::as_str),
                Some(wav.to_string_lossy().as_ref())
            );
            assert!(plan.args.contains(&"120".to_owned()));
        }
        let args = dshow_args("Mic (USB)", &wav.to_string_lossy(), "120");
        assert_eq!(
            args.last().map(String::as_str),
            Some(wav.to_string_lossy().as_ref())
        );
        assert!(args.contains(&"audio=Mic (USB)".to_owned()));
        assert!(args.windows(2).any(|pair| pair == ["-t", "120"]));
        let sox = Recorder {
            kind: RecorderKind::Sox,
            program: PathBuf::from("/usr/bin/sox"),
        };
        let plan = recorder_plan(&sox, &wav, 30).expect("sox plan");
        assert!(plan.args.contains(&"trim".to_owned()));
        assert!(plan.args.contains(&"30".to_owned()));
        let arecord = Recorder {
            kind: RecorderKind::Arecord,
            program: PathBuf::from("/usr/bin/arecord"),
        };
        let plan = recorder_plan(&arecord, &wav, 10).expect("arecord plan");
        assert!(plan.args.windows(2).any(|pair| pair == ["-d", "10"]));
        let parecord = Recorder {
            kind: RecorderKind::Parecord,
            program: PathBuf::from("/usr/bin/parecord"),
        };
        let plan = recorder_plan(&parecord, &wav, 10).expect("parecord plan");
        assert!(plan.args.contains(&"--file-format=wav".to_owned()));
    }

    #[test]
    fn kinds_map_from_program_names() {
        assert_eq!(
            RecorderKind::from_program_name("/opt/homebrew/bin/ffmpeg"),
            Some(RecorderKind::Ffmpeg)
        );
        assert_eq!(
            RecorderKind::from_program_name("sox.exe"),
            Some(RecorderKind::Sox)
        );
        assert_eq!(
            RecorderKind::from_program_name("rec"),
            Some(RecorderKind::Sox)
        );
        assert_eq!(
            RecorderKind::from_program_name("arecord"),
            Some(RecorderKind::Arecord)
        );
        assert_eq!(
            RecorderKind::from_program_name("parecord"),
            Some(RecorderKind::Parecord)
        );
        assert_eq!(RecorderKind::from_program_name("cat"), None);
    }
}
