//! Dictation pipeline tests with fake recorder and transcriber scripts (Unix only).

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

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

fn whisper_partial_script(
    dir: &Path,
    args_log: &Path,
    partial: &str,
    final_text: &str,
    fail_partial: bool,
) -> PathBuf {
    let path = dir.join("fake-whisper-stream");
    let partial_body = if fail_partial {
        "printf '%s\\n' 'partial failed' >&2; exit 1".to_owned()
    } else {
        format!("printf '%s\\n' '{partial}'")
    };
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\ntarget=\"\"\nprev=\"\"\nfor a in \"$@\"; do if [ \"$prev\" = \"-f\" ]; then target=\"$a\"; fi; prev=\"$a\"; done\ncase \"$target\" in\n  *partial.wav) {partial_body} ;;\n  *) printf '%s\\n' '{final_text}' ;;\nesac\n",
        args_log.display()
    );
    write_script(&path, &body);
    path
}

fn configure_streaming_local(
    state: &mut State,
    dir: &Path,
    recorder: PathBuf,
    partial: Option<&str>,
    final_text: &str,
    fail_partial: bool,
) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let args_log = bin.join("stream.args");
    let whisper = whisper_partial_script(
        &bin,
        &args_log,
        partial.unwrap_or(""),
        final_text,
        fail_partial,
    );
    let model = dir.join("ggml-base.bin");
    fs::write(&model, b"fake model").expect("model file");
    state.dictation.fixed_backends = Some(fixed_backends(recorder, Some(whisper), Some(&model)));
    state.settings_ui.prefs.dictation_engine = DictationEngine::Local;
    state.settings_ui.prefs.dictation_whisper_model = model.to_string_lossy().into_owned();
    args_log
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
fn holding_the_shortcut_records_until_release() {
    let (mut state, dir) = fresh_state("dictation-hold-long");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "held text");
    state.dictation.min_hold_override = Some(Duration::ZERO);
    let chord = hold_chord("Ctrl+Space");
    state.handle_key(lumen_input::KeyInput::HoldPressed(chord));
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path");
    state.handle_key(lumen_input::KeyInput::HoldReleased);
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.composer().draft.contains("held text")
    });
    assert_eq!(state.composer().draft, "held text");
    wait_for(&mut state, |_| !wav.exists());
}

#[test]
fn hold_shortcut_is_configurable_in_shortcuts_and_persists() {
    let (mut state, dir) = fresh_state("dictation-hold-bind");
    let default = hold_chord("Ctrl+Space");
    let custom = hold_chord("Ctrl+Alt+Space");
    assert!(state.keys.map.matches_hold(default));
    assert!(!state.keys.map.matches_hold(custom));

    state.start_shortcut_recording("chat.dictationHold", 0);
    // A plain chord press does not finish the hold row.
    let cmd_k = Chord {
        key: ChordKey::Char('k'),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    };
    assert!(state.handle_chord(cmd_k));
    assert!(state.keys_recording());
    state.handle_key(lumen_input::KeyInput::HoldPressed(custom));
    assert!(!state.keys_recording());
    assert!(state.keys.map.matches_hold(custom));
    assert!(!state.keys.map.matches_hold(default));
    let expected = dictation::hold_key::display(custom, cfg!(target_os = "macos"));
    assert_eq!(state.shortcut_label("chat.dictationHold"), expected);
    let file = fs::read_to_string(dir.join("data").join("keybindings.json")).expect("keybindings");
    assert!(file.contains("chat.dictationHold"), "{file}");
    assert!(file.contains("Ctrl+Alt+Space"), "{file}");
    let reloaded = Keymap::load(&dir.join("data"));
    assert!(reloaded.matches_hold(custom));
    assert!(!reloaded.matches_hold(default));

    state.start_shortcut_recording("chat.dictationHold", 0);
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(!state.keys_recording());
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

#[test]
fn local_whisper_streams_partials_while_recording() {
    let (mut state, dir) = fresh_state("dictation-partial");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let wav = dictation::wav::encode_pcm16_wav(16_000, 1, &vec![0_i16; 19_200]);
    let sidecar = dir.join("wav.path");
    let recorder = recorder_script_with_wav(&bin, &sidecar, &wav);
    let _log = configure_streaming_local(
        &mut state,
        &dir,
        recorder,
        Some("live partial"),
        "final words",
        false,
    );
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    wait_for(&mut state, |s| {
        s.dictation_partial() == Some("live partial")
    });
    assert_eq!(state.dictation_phase(), DictationPhase::Recording);
    state.stop_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.composer().draft.contains("final words")
    });
    assert_eq!(state.composer().draft, "final words");
}

#[test]
fn failed_local_partial_still_inserts_the_final_transcript() {
    let (mut state, dir) = fresh_state("dictation-partial-fail");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let wav = dictation::wav::encode_pcm16_wav(16_000, 1, &vec![0_i16; 19_200]);
    let sidecar = dir.join("wav.path");
    let recorder = recorder_script_with_wav(&bin, &sidecar, &wav);
    let log = configure_streaming_local(&mut state, &dir, recorder, None, "final only", true);
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    wait_for(&mut state, |_| {
        fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("partial.wav")
    });
    assert!(state.dictation_partial().is_none());
    state.stop_dictation();
    wait_for(&mut state, |s| {
        s.dictation_phase() == DictationPhase::Idle && s.composer().draft.contains("final only")
    });
    assert_eq!(state.composer().draft, "final only");
}

#[test]
fn escape_cancels_an_active_recording() {
    let (mut state, dir) = fresh_state("dictation-escape");
    let sidecar = dir.join("wav.path");
    let args_log = dir.join("whisper.args");
    configure_local(&mut state, &dir, &sidecar, &args_log, "unused");
    state.toggle_dictation();
    wait_for(&mut state, |_| wav_path_from_sidecar(&sidecar).is_some());
    let wav = wav_path_from_sidecar(&sidecar).expect("wav path written");
    assert_eq!(state.escape_target(), input::EscapeTarget::Dictation);
    state.handle_key(lumen_input::KeyInput::Escape);
    assert_eq!(state.dictation_phase(), DictationPhase::Idle);
    // Wait for the worker to stop the recorder and clean up before the test process exits,
    // or the detached worker's child would survive it.
    wait_for(&mut state, |_| !wav.exists());
}
