//! Speech models for local dictation: whisper.cpp `ggml` files fetched into the data directory
//! (`voice-models/`), verified by size and SHA-256, and switched on by pointing the Whisper model
//! preference at the file. The download is resumable, runs on a worker thread and reports progress
//! to the Voice settings pane.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use lumen_core::jobs::{Job, JobPoll};

use crate::Confirm;
use crate::State;
use crate::i18n::{Arg, tr_args};
use crate::status::StatusMessage;

/// Where the whisper.cpp project publishes its converted models.
const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

/// One downloadable speech model.
pub(crate) struct VoiceModelSpec {
    /// Row index in the Voice pane (kept stable across releases because prefs store it).
    pub(crate) index: u8,
    pub(crate) name: &'static str,
    pub(crate) file: &'static str,
    /// Exact size of the published file.
    pub(crate) bytes: u64,
    pub(crate) sha256: &'static str,
}

/// Models the pane offers. Sizes and digests are the published values for each file.
pub(crate) const VOICE_MODELS: [VoiceModelSpec; 2] = [
    VoiceModelSpec {
        index: 1,
        name: "Whisper Tiny",
        file: "ggml-tiny.bin",
        bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    },
    VoiceModelSpec {
        index: 2,
        name: "Whisper Turbo",
        file: "ggml-large-v3-turbo.bin",
        bytes: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
    },
];

pub(crate) fn model_spec(index: u8) -> Option<&'static VoiceModelSpec> {
    VOICE_MODELS.iter().find(|spec| spec.index == index)
}

/// A download in flight.
pub(crate) struct ModelJob {
    index: u8,
    job: Job<Result<PathBuf, String>>,
    received: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

/// Download `url` into `dir/file`, then check its size and digest. A file that fails the check is
/// removed so the next attempt starts clean.
pub(crate) fn fetch_model(
    url: &str,
    dir: &Path,
    spec: &VoiceModelSpec,
    cancel: &AtomicBool,
    received: &AtomicU64,
) -> Result<PathBuf, String> {
    let path = lumen_platform::updater::download::download(
        url,
        dir,
        spec.file,
        Some(spec.bytes),
        cancel,
        &mut |progress| received.store(progress.received, Ordering::Relaxed),
    )
    .map_err(|err| err.to_string())?;
    let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    let digest = lumen_platform::updater::verify::sha256_file(&path).map_err(|e| e.to_string())?;
    if size != spec.bytes || digest != spec.sha256 {
        let _ = std::fs::remove_file(&path);
        return Err(format!("{} failed its integrity check", spec.file));
    }
    Ok(path)
}

impl State {
    fn voice_models_dir(&self) -> PathBuf {
        self.data_dir.join("voice-models")
    }

    /// Where model `index` is (or would be) stored.
    pub fn voice_model_path(&self, index: u8) -> Option<PathBuf> {
        model_spec(index).map(|spec| self.voice_models_dir().join(spec.file))
    }

    /// Whether the models list shows `index` (the pane skips models this build cannot run).
    pub fn voice_model_offered(index: u8) -> bool {
        model_spec(index).is_some()
    }

    /// Whether model `index` is fully downloaded.
    pub fn voice_model_installed(&self, index: u8) -> bool {
        let (Some(spec), Some(path)) = (model_spec(index), self.voice_model_path(index)) else {
            return false;
        };
        std::fs::metadata(path).is_ok_and(|meta| meta.len() == spec.bytes)
    }

    /// Whether dictation currently transcribes with model `index`.
    pub fn voice_model_in_use(&self, index: u8) -> bool {
        self.voice_model_path(index).is_some_and(|path| {
            Path::new(self.settings_ui.prefs.dictation_whisper_model.trim()) == path.as_path()
        })
    }

    /// Download percentage while model `index` is being fetched.
    pub fn voice_model_progress(&self, index: u8) -> Option<u8> {
        let job = self
            .dictation
            .model_job
            .as_ref()
            .filter(|j| j.index == index)?;
        let total = model_spec(index)?.bytes.max(1);
        let done = job.received.load(Ordering::Relaxed).min(total);
        Some(u8::try_from(done * 100 / total).unwrap_or(100))
    }

    /// Start downloading model `index`.
    pub fn voice_model_download(&mut self, index: u8) {
        let Some(spec) = model_spec(index) else {
            return;
        };
        if self.dictation.model_job.is_some() {
            self.status = StatusMessage::info(crate::i18n::tr("chat_agents.voice.download_busy"));
            return;
        }
        if self.voice_model_installed(index) {
            return;
        }
        let dir = self.voice_models_dir();
        let url = format!(
            "{}/{}",
            self.dictation
                .model_base_override
                .as_deref()
                .unwrap_or(MODEL_BASE_URL),
            spec.file
        );
        let received = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker_received, worker_cancel) = (Arc::clone(&received), Arc::clone(&cancel));
        let job =
            Job::spawn(move || fetch_model(&url, &dir, spec, &worker_cancel, &worker_received));
        self.dictation.model_job = Some(ModelJob {
            index,
            job,
            received,
            cancel,
        });
        self.status = StatusMessage::info(tr_args(
            "chat_agents.voice.download_started",
            &[("name", Arg::Str(spec.name))],
        ));
    }

    /// Stop the running model download; the partial file stays so a later attempt resumes.
    pub fn voice_model_cancel(&mut self) {
        if let Some(job) = &self.dictation.model_job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Transcribe with model `index` from now on.
    pub fn voice_model_use(&mut self, index: u8) {
        let (Some(spec), Some(path)) = (model_spec(index), self.voice_model_path(index)) else {
            return;
        };
        if !self.voice_model_installed(index) {
            return;
        }
        self.settings_ui.prefs.dictation_whisper_model = path.to_string_lossy().into_owned();
        self.save_prefs();
        self.refresh_dictation_backends();
        self.status = StatusMessage::info(tr_args(
            "chat_agents.voice.model_in_use",
            &[("name", Arg::Str(spec.name))],
        ));
    }

    /// Delete model `index` from disk, and stop using it.
    pub fn voice_model_delete(&mut self, index: u8) {
        // A model is up to 1.6 GB to fetch again: the first press only arms.
        if !self.settings_confirm(Confirm::VoiceModelRemove(index)) {
            return;
        }
        let Some(path) = self.voice_model_path(index) else {
            return;
        };
        let was_in_use = self.voice_model_in_use(index);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(lumen_platform::updater::download::part_path(
            &self.voice_models_dir(),
            model_spec(index).map_or("", |spec| spec.file),
        ));
        if was_in_use {
            self.settings_ui.prefs.dictation_whisper_model.clear();
            self.save_prefs();
            self.refresh_dictation_backends();
        }
        self.status = StatusMessage::info(crate::i18n::tr("chat_agents.voice.model_removed"));
    }

    /// Land a finished model download; true when something changed.
    pub(crate) fn poll_voice_model_job(&mut self) -> bool {
        let Some(running) = self.dictation.model_job.as_ref() else {
            return false;
        };
        let outcome = match running.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => outcome,
            JobPoll::Lost => Err("the download worker stopped".to_owned()),
        };
        let index = running.index;
        let cancelled = running.cancel.load(Ordering::Relaxed);
        self.dictation.model_job = None;
        let name = model_spec(index).map_or("", |spec| spec.name);
        match outcome {
            Ok(_) => {
                self.status = StatusMessage::success(tr_args(
                    "chat_agents.voice.download_done",
                    &[("name", Arg::Str(name))],
                ));
                // The first model becomes the one in use; later ones wait for an explicit choice.
                if self
                    .settings_ui
                    .prefs
                    .dictation_whisper_model
                    .trim()
                    .is_empty()
                {
                    self.voice_model_use(index);
                }
            }
            Err(_) if cancelled => {
                self.status =
                    StatusMessage::info(crate::i18n::tr("chat_agents.voice.download_cancelled"));
            }
            Err(detail) => {
                self.status = StatusMessage::error(tr_args(
                    "chat_agents.voice.download_failed",
                    &[("detail", Arg::Str(&detail))],
                ));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn serve_once(body: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        format!("http://{addr}/model.bin")
    }

    #[test]
    fn fetch_keeps_a_verified_file_and_drops_a_corrupt_one() {
        let dir = std::env::temp_dir().join(format!("lumen-voice-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SHA-256 of "abc" (FIPS 180 test vector).
        let body: &'static [u8] = b"abc";
        let good = VoiceModelSpec {
            index: 9,
            name: "Test",
            file: "good.bin",
            bytes: body.len() as u64,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let cancel = AtomicBool::new(false);
        let received = AtomicU64::new(0);
        let url = serve_once(body);
        let path = fetch_model(&url, &dir, &good, &cancel, &received).expect("verified download");
        assert_eq!(std::fs::read(&path).expect("read"), body);
        assert_eq!(received.load(Ordering::Relaxed), body.len() as u64);

        let bad = VoiceModelSpec {
            file: "bad.bin",
            sha256: "00",
            ..good
        };
        let url = serve_once(body);
        let err = fetch_model(&url, &dir, &bad, &cancel, &received).expect_err("digest mismatch");
        assert!(err.contains("integrity"), "{err}");
        assert!(!dir.join("bad.bin").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
