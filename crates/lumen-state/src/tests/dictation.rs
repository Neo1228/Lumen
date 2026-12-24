//! Dictation pipeline tests with fake recorder and transcriber scripts (Unix only).

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use super::support::*;
use crate::dictation::native;
use crate::tabs::TERMINAL_TAB;
use crate::*;
use std::sync::Arc;

fn write_script(path: &Path, body: &str) {
    fs::write(path, body).expect("write script");
    let mut perms = fs::metadata(path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod");
}

fn recorder_script(dir: &Path, sidecar: &Path) -> PathBuf {
    let path = dir.join("fake-rec");
    let body = format!(
        "#!/bin/sh\ntrap 'exit 0' INT TERM\nout=\"\"\nfor a in \"$@\"; do out=\"$a\"; done\nprintf 'RIFF' > \"$out\"\ndd if=/dev/zero bs=1 count=4096 >> \"$out\" 2>/dev/null\nprintf '%s' \"$out\" > '{}'\nwhile :; do sleep 0.02; done\n",
        sidecar.display()
    );
    write_script(&path, &body);
    path
}

fn whisper_script(dir: &Path, args_log: &Path, text: &str) -> PathBuf {
    let path = dir.join("fake-whisper");
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '%s\\n' '{}'\n",
        args_log.display(),
        text
    );
    write_script(&path, &body);
    path
}

fn fixed_backends(
    recorder: PathBuf,
    whisper: Option<PathBuf>,
    model: Option<&Path>,
) -> DictationBackends {
    DictationBackends {
        probed: true,
        recorders: vec![Recorder {
            kind: RecorderKind::Ffmpeg,
            program: recorder,
        }],
        whisper,
        whisper_model: model.map(Path::to_path_buf),
        whisper_model_exists: model.is_some_and(Path::is_file),
        endpoint: None,
        endpoint_keys: 0,
        endpoint_problem: None,
    }
}

fn wav_path_from_sidecar(sidecar: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(sidecar).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn configure_local(state: &mut State, dir: &Path, sidecar: &Path, args_log: &Path, text: &str) {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let recorder = recorder_script(&bin, sidecar);
    let whisper = whisper_script(&bin, args_log, text);
    let model = dir.join("ggml-base.bin");
    fs::write(&model, b"fake model").expect("model file");
    state.dictation.fixed_backends = Some(fixed_backends(recorder, Some(whisper), Some(&model)));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.settings_ui.prefs.dictation_whisper_model = model.to_string_lossy().into_owned();
    state.settings_ui.prefs.dictation_language = DictationLanguage::Ko;
}

#[test]
fn local_recording_transcribes_and_inserts_at_the_caret() {
    let (mut state, dir) = fresh_state("dictation-local");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "hello from whisper");
    state.set_voice_vocabulary("Lumen, Kubernetes\nHyun-woo");
    state.draft = "hello world".into();
    state.cursor = 5;

    state.toggle_dictation();
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path written");
    assert!(wav.is_file(), "recorder created the clip");
    wait_for(&mut state, |s| s.dictation_level() >= 0.0);

    state.stop_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle
            && s.composer().draft.contains("hello from whisper")
    });
    assert_eq!(state.composer().draft, "hellohello from whisper world");
    assert_eq!(state.composer().cursor, 5 + "hello from whisper".len());
    let args = read_lines(&args_log);
    assert!(args.windows(2).any(|pair| pair == ["-l", "ko"]), "{args:?}");
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--prompt", "Lumen, Kubernetes, Hyun-woo"]),
        "the Voice vocabulary reaches whisper: {args:?}"
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["-f", &wav.to_string_lossy()]),
        "{args:?}"
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["-m", &dir.join("ggml-base.bin").to_string_lossy()]),
        "{args:?}"
    );
    assert!(!wav.exists(), "temporary wav removed after transcription");
    assert!(state.status.contains("Dictated"), "{}", state.status);
}

fn spawn_endpoint_server(
    response_body: &'static str,
) -> (String, mpsc::Receiver<Vec<u8>>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        // Block until the worker connects: a loaded machine may take longer than any fixed
        // deadline to start the recorder and upload the clip. Wait for it, do not expire.
        let (mut stream, _) = match listener.accept() {
            Ok(accepted) => accepted,
            Err(_) => return,
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut content_length: Option<usize> = None;
        loop {
            let n = match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            buf.extend_from_slice(&chunk[..n]);
            let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            if content_length.is_none() {
                let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
                for line in head.lines() {
                    if let Some(value) = line.strip_prefix("content-length:") {
                        content_length = value.trim().parse::<usize>().ok();
                    }
                }
            }
            if let Some(len) = content_length
                && buf.len() >= head_end + 4 + len
            {
                break;
            }
        }
        let _ = tx.send(buf);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            response_body.len()
        );
        let _ = stream.write_all(response.as_bytes());
    });
    (format!("http://{addr}/v1/audio/transcriptions"), rx, handle)
}

#[test]
fn endpoint_engine_uploads_the_clip_with_the_provider_key() {
    let (mut state, dir) = fresh_state("dictation-endpoint");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let sidecar = dir.join("wav.path");
    let recorder = recorder_script(&bin, &sidecar);
    state.dictation.fixed_backends = Some(fixed_backends(recorder, None, None));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Endpoint;
    state.settings_ui.prefs.dictation_language = DictationLanguage::En;
    state.settings_ui.prefs.dictation_model = "whisper-1".into();
    state.dictation.key_override = Some(vec!["sk-state".into()]);
    let (endpoint, requests, server) = spawn_endpoint_server("{\"text\":\"from endpoint\"}");
    state.settings_ui.prefs.dictation_endpoint = endpoint;

    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path written");
    state.stop_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.composer().draft.contains("from endpoint")
    });
    assert_eq!(state.composer().draft, "from endpoint");
    assert!(!wav.exists(), "temporary wav removed");
    let request = requests
        .recv_timeout(Duration::from_secs(5))
        .expect("endpoint request");
    let text = String::from_utf8_lossy(&request);
    let lower = text.to_ascii_lowercase();
    assert!(lower.contains("authorization: bearer sk-state"), "{lower}");
    assert!(text.contains("name=\"model\"\r\n\r\nwhisper-1"), "{text}");
    assert!(text.contains("name=\"language\"\r\n\r\nen"), "{text}");
    assert!(text.contains("RIFF"), "audio bytes uploaded");
    server.join().expect("server");
}

#[test]
fn quitting_while_recording_leaves_no_recorder_or_clip() {
    let (mut state, dir) = fresh_state("dictation-quit");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let sidecar = dir.join("wav.path");
    let pid_file = dir.join("recorder.pid");
    let recorder = recorder_script(&bin, &sidecar);
    let script = fs::read_to_string(&recorder).expect("script").replacen(
        "#!/bin/sh\n",
        &format!("#!/bin/sh\necho $$ > '{}'\n", pid_file.display()),
        1,
    );
    write_script(&recorder, &script);
    state.dictation.fixed_backends = Some(fixed_backends(recorder, None, None));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Endpoint;
    state.settings_ui.prefs.dictation_endpoint = "http://127.0.0.1:9/v1/audio".into();
    state.dictation.key_override = Some(vec!["sk-state".into()]);
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path written");
    let pid = fs::read_to_string(&pid_file).expect("pid");

    drop(state);

    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    assert!(!alive, "the recorder survived quitting");
    assert!(!wav.exists(), "the clip survived quitting");
}

fn hold_chord(text: &str) -> lumen_input::HoldChord {
    dictation::hold_key::parse(text).expect("hold chord parses")
}

fn recorder_script_with_wav(dir: &Path, sidecar: &Path, wav: &[u8]) -> PathBuf {
    let source = dir.join("clip.wav");
    fs::write(&source, wav).expect("wav fixture");
    let path = dir.join("fake-rec-wav");
    let body = format!(
        "#!/bin/sh\ntrap 'exit 0' INT TERM\nout=\"\"\nfor a in \"$@\"; do out=\"$a\"; done\ncat '{}' > \"$out\"\nprintf '%s' \"$out\" > '{}'\nwhile :; do sleep 0.02; done\n",
        source.display(),
        sidecar.display()
    );
    write_script(&path, &body);
    path
}

#[test]
fn hold_release_before_minimum_cancels_the_clip() {
    let (mut state, dir) = fresh_state("dictation-hold-short");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "never inserted");
    state.draft = "keep".into();
    state.dictation.min_hold_override = Some(Duration::from_secs(60));
    let chord = hold_chord("Ctrl+Space");
    state.handle_key(lumen_input::KeyInput::HoldPressed(chord));
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    state.handle_key(lumen_input::KeyInput::HoldReleased);
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.status.contains("Hold the shortcut longer")
    });
    assert_eq!(state.draft, "keep");
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path");
    wait_for(&mut state, |_| !wav.exists());
}

#[test]
fn silence_after_speech_auto_stops_when_enabled() {
    let (mut state, dir) = fresh_state("dictation-auto-stop");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let mut pcm = Vec::new();
    let tone_count = 16_000 * 600 / 1000;
    pcm.extend((0..tone_count).map(|i| {
        let phase = i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 16_000.0;
        (phase.sin() * 0.25 * 32_767.0) as i16
    }));
    pcm.extend(std::iter::repeat_n(0_i16, 16_000 * 1_600 / 1000));
    let wav = dictation::wav::encode_pcm16_wav(16_000, 1, &pcm);
    let sidecar = dir.join("wav.path");
    let recorder = recorder_script_with_wav(&bin, &sidecar, &wav);
    let whisper = whisper_script(&bin, &dir.join("whisper.args"), "auto stopped");
    let model = dir.join("ggml-base.bin");
    fs::write(&model, b"fake model").expect("model file");
    state.dictation.fixed_backends = Some(fixed_backends(recorder, Some(whisper), Some(&model)));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.settings_ui.prefs.dictation_whisper_model = model.to_string_lossy().into_owned();
    assert!(!state.settings_ui.prefs.dictation_silence_stop);
    state.set_dictation_silence_stop(true);
    assert!(state.settings_ui.prefs.dictation_silence_stop);

    state.toggle_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.composer().draft.contains("auto stopped")
    });
    assert_eq!(state.composer().draft, "auto stopped");
}

/// The built-in capture: no recorder program, the clip still reaches the transcriber.
#[test]
fn built_in_capture_needs_no_recorder_program() {
    let (mut state, dir) = fresh_state("dictation-built-in");
    let args_log = dir.join("whisper.args");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let whisper = whisper_script(&bin, &args_log, "from the built in mic");
    let model = dir.join("ggml-base.bin");
    fs::write(&model, b"fake model").expect("model file");
    let mut backends = fixed_backends(PathBuf::new(), Some(whisper), Some(&model));
    backends.recorders = vec![Recorder {
        kind: RecorderKind::Native,
        program: PathBuf::new(),
    }];
    state.dictation.fixed_backends = Some(backends);
    state.dictation.microphone = Some(spoken_microphone());
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.settings_ui.prefs.dictation_whisper_model = model.to_string_lossy().into_owned();
    state.toggle_composer_dictation();
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    wait_for(&mut state, |s| s.dictation_level() > 0.0);
    state.stop_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && !s.composer().draft.is_empty()
    });
    assert_eq!(state.composer().draft, "from the built in mic");
}

/// A microphone that has said something and stays open.
fn spoken_microphone() -> native::MicOpener {
    Arc::new(|| {
        let (tx, audio) = mpsc::channel();
        let (_, errors) = mpsc::channel();
        let _ = tx.send(vec![0.4_f32; 16_000]);
        Ok(native::Mic {
            rate: 16_000,
            audio,
            errors,
            // The sender lives as long as the device would.
            stream: Some(Box::new(tx)),
        })
    })
}

/// A focused settings field takes the transcript instead of the composer.
#[test]
fn a_transcript_goes_to_the_field_that_has_the_keys() {
    let (mut state, dir) = fresh_state("dictation-field");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "spoken words");
    state.set_picker(PickerKind::Models);
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    state.stop_dictation();
    wait_for(&mut state, |s| s.dictation_phase() == DictationPhase::Idle);
    wait_for(&mut state, |s| s.picker_query == "spoken words");
    assert!(state.composer().draft.is_empty());
}

/// With the terminal holding the keys, the words are typed at its prompt and not run.
#[test]
fn a_transcript_is_typed_into_the_focused_terminal() {
    let (mut state, dir) = fresh_state("dictation-terminal");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "dictated-marker");
    // Not the account's shell: its startup files differ between machines.
    if cfg!(unix) {
        state.set_terminal_shell_mode(true);
        state.settings_ui.prefs.terminal_shell = "/bin/sh".to_owned();
    }
    state.open_terminal();
    assert!(state.term.session.is_some(), "no pty: {}", state.status);
    // Type once the shell has drawn its prompt.
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|screen| screen.0.iter().any(|line| !line.trim().is_empty()))
    });
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    state.stop_dictation();
    // Rows are joined: a long prompt, as on hosted macOS, wraps the words.
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|screen| screen.0.concat().contains("dictated-marker"))
    });
    assert!(state.composer().draft.is_empty());
    state.close_tab(TERMINAL_TAB);
}
