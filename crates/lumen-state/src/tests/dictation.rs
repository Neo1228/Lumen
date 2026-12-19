//! Dictation pipeline tests with fake recorder and transcriber scripts (Unix only).

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lumen_input::{Chord, ChordKey, ChordMods};

use super::support::*;
use crate::*;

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

#[test]
fn cancel_stops_the_recorder_and_leaves_the_draft() {
    let (mut state, dir) = fresh_state("dictation-cancel");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "never inserted");
    state.draft = "keep me".into();
    state.cursor = 7;

    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path written");
    state.cancel_dictation();
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
    wait_for(&mut state, |_| !wav.exists());
    assert_eq!(state.composer().draft, "keep me");
    assert!(state.status.contains("cancelled"), "{}", state.status);
}

#[test]
fn blocked_microphone_reports_permission_guidance() {
    let (mut state, dir) = fresh_state("dictation-permission");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let recorder = bin.join("denied-rec");
    write_script(
        &recorder,
        "#!/bin/sh\nprintf '%s\\n' 'Failed to create AV capture input device: Cannot use Built-in Microphone' >&2\nexit 1\n",
    );
    let args_log = dir.join("whisper.args");
    let whisper = whisper_script(&bin, &args_log, "unused");
    let model = dir.join("ggml-base.bin");
    fs::write(&model, b"fake model").expect("model file");
    state.dictation.fixed_backends = Some(fixed_backends(recorder, Some(whisper), Some(&model)));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.settings_ui.prefs.dictation_whisper_model = model.to_string_lossy().into_owned();

    state.toggle_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.status.contains("Microphone")
    });
    let lower = state.status.to_ascii_lowercase();
    assert!(lower.contains("microphone access"), "{}", state.status);
    assert!(state.composer().draft.is_empty());
}

#[test]
fn missing_recorder_explains_what_to_install() {
    let (mut state, _dir) = fresh_state("dictation-no-recorder");
    state.dictation.fixed_backends = Some(DictationBackends {
        probed: true,
        ..DictationBackends::default()
    });
    state.toggle_dictation();
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
    assert!(
        state.status.contains("No audio recorder"),
        "{}",
        state.status
    );
}

#[test]
fn local_transcriber_missing_model_explains_before_recording() {
    let (mut state, dir) = fresh_state("dictation-no-model");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let sidecar = dir.join("wav.path");
    let recorder = recorder_script(&bin, &sidecar);
    let whisper = whisper_script(&bin, &dir.join("args"), "unused");
    state.dictation.fixed_backends = Some(fixed_backends(recorder, Some(whisper), None));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.toggle_dictation();
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
    assert!(state.status.contains("model path"), "{}", state.status);
    assert!(!sidecar.exists(), "recorder never started");
}

fn spawn_endpoint_server(
    response_body: &'static str,
) -> (String, mpsc::Receiver<Vec<u8>>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    listener.set_nonblocking(true).expect("nonblocking");
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break Some(stream),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        break None;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break None,
            }
        };
        let Some(mut stream) = stream.take() else {
            return;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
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
fn shortcut_chord_toggles_recording() {
    let (mut state, dir) = fresh_state("dictation-chord");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "chord text");
    state.draft = "start ".into();
    state.cursor = state.draft.len();
    let chord = Chord {
        key: ChordKey::Char('m'),
        mods: ChordMods {
            shift: true,
            alt: false,
            cmd: true,
        },
    };
    assert!(state.handle_chord(chord));
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    assert!(state.handle_chord(chord));
    wait_for(&mut state, |s| s.composer().draft.contains("chord text"));
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
}

#[test]
fn dictation_settings_persist_in_preferences() {
    let (mut state, dir) = fresh_state("dictation-prefs");
    state.set_dictation_engine(DictationEngine::Endpoint);
    state.set_dictation_language(DictationLanguage::Ko);
    state.set_dictation_endpoint("https://speech.test/v1/audio/transcriptions");
    state.set_dictation_model("gpt-transcribe");
    state.set_dictation_whisper_model("/models/ggml-base.bin");
    let text = fs::read_to_string(dir.join("data").join("preferences.json")).expect("prefs file");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value["dictation_engine"], "endpoint");
    assert_eq!(value["dictation_language"], "ko");
    assert_eq!(
        value["dictation_endpoint"],
        "https://speech.test/v1/audio/transcriptions"
    );
    assert_eq!(value["dictation_model"], "gpt-transcribe");
    assert_eq!(value["dictation_whisper_model"], "/models/ggml-base.bin");
}

#[test]
fn escape_cancels_an_active_recording() {
    let (mut state, dir) = fresh_state("dictation-escape");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "unused");
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    assert_eq!(state.escape_target(), input::EscapeTarget::Dictation);
    state.handle_key(lumen_input::KeyInput::Escape);
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
}
