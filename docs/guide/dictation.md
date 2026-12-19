# Voice dictation

Lumen records the microphone through an external audio tool and transcribes the clip with a local whisper.cpp binary or an OpenAI-compatible endpoint. The transcript is inserted at the caret in the composer so it can be edited before sending.

## Start and stop

- Press **Ctrl+Shift+M** (**Cmd+Shift+M** on macOS) or press the microphone button in the composer control row.
- While recording, the control row shows a red dot, elapsed time, a live input level meter and a cancel button. The microphone button becomes a stop button.
- Press **Ctrl+Shift+M** again or press the stop button to finish recording and start transcription.
- Press **Esc**, press the cancel button, or press the microphone button while transcribing to discard the clip.

The status line reports the backend used, the character count inserted, or an actionable error. Dictation is a toggle only: the current keyboard layer has no key-release event for hold-to-talk.

## Capture tools

Lumen does not link audio libraries. It looks for the first available recorder on `PATH`:

| Platform | Tools, in order | Capture device |
| --- | --- | --- |
| macOS | `ffmpeg`, `sox` | AVFoundation default audio input, CoreAudio default input |
| Linux | `parecord`, `arecord`, `ffmpeg`, `sox` | PulseAudio/PipeWire default source, ALSA default, PipeWire/Pulse, ALSA default |
| Windows | `ffmpeg`, `sox` | First DirectShow audio device, waveaudio default |

Clips are 16 kHz mono 16-bit WAV, capped at 120 seconds. The recorder receives the duration bound and the worker stops it at the same deadline. Audio is written to a unique file in the system temporary directory and deleted as soon as the clip is handed to the transcriber, on cancel and on failure.

Set `LUMEN_DICTATION_RECORDER` to force one recorder program and `LUMEN_WHISPER_BIN` to force one whisper binary.

## Transcription engines

**Settings → Chat & agent → Voice input** configures:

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

**Settings → Chat & agent → Voice input → Detected backends** lists the recorders found, whether local Whisper has a binary and an existing model file, and the resolved transcription endpoint with the provider key state. **Detect again** refreshes the probe after installing a tool or changing a key.
