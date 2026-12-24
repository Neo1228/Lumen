# Voice dictation

Lumen records the microphone itself and transcribes the clip with a local whisper.cpp binary or an OpenAI-compatible endpoint. The transcript is inserted where you are typing, so you can edit it before you send or run it.

## Start and stop

- **Hold to talk**: hold **Ctrl+Space** while you speak and release to finish. The binding is the **Hold to dictate** row in **Settings → Keyboard shortcuts**; record a new key combination there to change it. A press shorter than 300 ms is rejected with a reminder so a stray tap never sends an empty clip; a 60 ms release grace absorbs keyboard auto-repeat.
- **Toggle**: press **Ctrl+Shift+M** (**Cmd+Shift+M** on macOS) or press the microphone button in the composer control row to start; press it again or press the stop button to finish and transcribe.
- While recording, the control row shows a red dot, elapsed time, a live input level meter and a cancel button. The microphone button becomes a stop button. For local Whisper the row shows the latest live partial transcript as you speak.
- Press **Esc**, press the cancel button, or press the microphone button while transcribing to discard the clip. Releasing the hold shortcut also ends a recording started by the hold shortcut; the toggle recording keeps running until stopped.

The status line reports the backend used, the character count inserted, or an actionable error.

## Partial transcripts and silence auto-stop

- **Local partial results**: `whisper-cli` has no streaming input, so while a local recording runs Lumen re-transcribes a snapshot of the growing WAV about every 1.2 seconds on a helper thread (for clips up to 30 seconds). The newest words appear in the composer indicator. A partial that fails or times out is ignored and the final transcript is still inserted; endpoint transcription is final-only.
- **Stop after silence** (off by default): turn on **Settings → Voice → Stop after silence**. After speech has been heard, about 1.2 seconds of quiet ends the recording and starts transcription. An energy detector on 16 kHz mono 16-bit PCM compares 20 ms frames against an adaptive room-noise floor; a silent microphone with no speech never stops on its own, and the hold shortcut still ends on release.

## Capture

Lumen records the default microphone itself (CoreAudio on macOS, WASAPI on Windows, ALSA on Linux, which PipeWire and PulseAudio provide). No recorder program is needed. Clips are 16 kHz mono 16-bit WAV, capped at 120 seconds, written to a unique file in the system temporary directory and deleted as soon as the clip is handed to the transcriber, on cancel and on failure.

When the device cannot be opened, Lumen falls back to the first recorder found on `PATH`:

| Platform | Fallback tools, in order |
| --- | --- |
| macOS | `ffmpeg`, `sox` |
| Linux | `parecord`, `arecord`, `ffmpeg`, `sox` |
| Windows | `ffmpeg`, `sox` |

Set `LUMEN_DICTATION_RECORDER` to use one recorder program instead of the built-in capture (`built-in` names the built-in one) and `LUMEN_WHISPER_BIN` to force one whisper binary.

## Where the words go

The transcript goes where typing goes when the recording starts: a focused terminal (inserted like a paste and never run; several lines ask first), the file editor, a focused text field, or else the composer. The microphone button in the composer always targets the composer.

## Transcription engines

**Settings → Voice** configures:

- **Dictation engine**: *Auto* (local Whisper when ready, otherwise the endpoint), *Local Whisper*, or *Endpoint*.
- **Dictation language**: automatic detection or English, Korean, Japanese, Chinese, Spanish, French or German.
- **Transcription endpoint**: an OpenAI-compatible `/audio/transcriptions` URL. Leave it empty to derive `audio/transcriptions` under the active provider's base URL (OpenGateway, or the OpenAI base for provider `openai`).
- **Transcription model**: sent as the `model` form field; `whisper-1` when empty.
- **Whisper model path**: path to a whisper.cpp ggml model file.

Local transcription runs `whisper-cli -m <model> -f <wav> -l <language> -nt -np` using the first of `whisper-cli`, `whisper-cpp` or `whisper` found on `PATH`. Install whisper.cpp and download a ggml model to use it. Local transcription never uploads audio.

The endpoint engine sends `multipart/form-data` with `file`, `model`, `response_format=json` and `language` (omitted for automatic). It uses the provider keys already configured for chat: `OPENGATEWAY_API_KEY(S)` for OpenGateway, `OPENAI_API_KEY(S)` for the `openai` provider, direct provider keys when those providers are active, and the `~/.omp/agent/.env` fallback. Keys are only sent over HTTPS, or plain HTTP to loopback; a remote `http://` endpoint is refused with an explanation.

## Privacy and permissions

- Audio never leaves the machine when local Whisper runs.
- The endpoint engine uploads the clip to the configured server with the provider key.
- The temporary WAV and recorder log are removed after every recording, including cancel, permission failure and recorder errors.
- The recording indicator and settings card state which backend is active.

The first recorder start asks the operating system for microphone access.

- **macOS**: allow Lumen (and the terminal app, or the recorder binary when started from a terminal) in **System Settings → Privacy & Security → Microphone**.
- **Linux**: check that PipeWire or PulseAudio is running and the user can access the audio device.
- **Windows**: allow desktop apps in **Settings → Privacy & security → Microphone**, and confirm a DirectShow microphone device exists.

When the recorder fails because access is blocked, Lumen shows the platform-specific permission guidance in the status line.

## Status card

**Settings → Voice → Detected backends** lists the recorders found, whether local Whisper has a binary and an existing model file, and the resolved transcription endpoint with the provider key state. **Detect again** refreshes the probe after installing a tool or changing a key.

Hold-to-talk lives in **Settings → Keyboard shortcuts → Hold to dictate** and is stored in `keybindings.json` alongside the other shortcuts. The toggle shortcut is **Dictate in composer**.
