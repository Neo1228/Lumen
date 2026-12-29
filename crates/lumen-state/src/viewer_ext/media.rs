//! Audio and video viewer: header metadata card and a play button that hands the file to the
//! OS default player.

use std::io::Read;
use std::path::{Path, PathBuf};

use lumen_editor::media_info::{
    MediaInfo, MediaKind, audio_extension, media_metadata, video_extension,
};

use crate::State;

/// Header bytes read for metadata (MP4 `moov` boxes can sit after a large `mdat`, so the
/// limit is generous but bounded).
const MAX_HEADER_BYTES: u64 = 16 * 1024 * 1024;

/// In-app audio playback: the system `afplay` tool run as a child that is paused and resumed
/// with signals. The child is killed and reaped when the player is dropped.
pub(crate) struct AudioPlayer {
    child: std::process::Child,
    paused: bool,
}

impl AudioPlayer {
    fn start(path: &Path) -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let child = lumen_common::proc::command(lumen_common::host::program("afplay"))
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        Some(Self {
            child,
            paused: false,
        })
    }

    fn signal(&self, name: &str) -> bool {
        lumen_common::proc::command("kill")
            .arg(format!("-{name}"))
            .arg(self.child.id().to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn toggle_pause(&mut self) {
        let name = if self.paused { "CONT" } else { "STOP" };
        if self.signal(name) {
            self.paused = !self.paused;
        }
    }

    /// True once the track ended on its own.
    fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        if self.paused {
            // A stopped process only dies from SIGKILL, which is what `kill` sends below.
            let _ = self.signal("CONT");
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub(crate) struct MediaUi {
    key: String,
    player: Option<AudioPlayer>,
    /// `None` while reading; `Some(None)` when the header was not understood.
    info: Option<Option<MediaInfo>>,
}

impl MediaUi {
    pub(crate) fn sync(&mut self, key: Option<&str>) -> bool {
        match key {
            Some(key) if key == self.key => false,
            Some(key) => {
                self.key = key.to_owned();
                self.info = None;
                self.player = None;
                true
            }
            None if self.key.is_empty() => false,
            None => {
                self.key.clear();
                self.info = None;
                self.player = None;
                true
            }
        }
    }

    /// Scenes: a media file whose header was already read.
    pub(crate) fn seed(&mut self, key: &str, info: Option<MediaInfo>) {
        self.key = key.to_owned();
        self.info = Some(info);
    }

    pub(crate) fn has(&self, key: &str) -> bool {
        self.key == key && self.info.is_some()
    }

    pub(crate) fn set(&mut self, key: &str, info: Option<MediaInfo>) {
        if self.key == key {
            self.info = Some(info);
        }
    }
}

pub(crate) fn read_info(path: &Path) -> Option<MediaInfo> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_HEADER_BYTES).read_to_end(&mut bytes))
        .ok()?;
    media_metadata(&bytes)
}

/// What the media card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSnapshot {
    pub kind: MediaKind,
    pub name: String,
    pub size: u64,
    /// `None` while the header is being read.
    pub info: Option<Option<MediaInfo>>,
}

impl State {
    /// Key and absolute path of the open audio or video file.
    pub(crate) fn viewer_media_key(&self) -> Option<(String, PathBuf)> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.image_png.is_some() {
            return None;
        }
        media_kind_of(&viewer.path)?;
        Some((viewer.path.clone(), self.ws.cwd.join(&viewer.path)))
    }

    /// Whether the open file is audio or video shown as a media card.
    pub fn viewer_media_active(&self) -> bool {
        self.viewer_media_key().is_some()
    }

    /// The media card of the open file.
    pub fn viewer_media(&self) -> Option<MediaSnapshot> {
        let viewer = self.preview.viewer.as_ref()?;
        let (key, _) = self.viewer_media_key()?;
        let kind = media_kind_of(&viewer.path)?;
        let ui = &self.code.tools.ext.media;
        Some(MediaSnapshot {
            kind,
            name: viewer
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&viewer.path)
                .to_owned(),
            size: viewer.size,
            info: if ui.key == key { ui.info.clone() } else { None },
        })
    }

    /// Play or pause the open media file. Audio plays inside the app where a player tool
    /// exists; anything else (and every other system) goes to the OS default player.
    pub fn media_play(&mut self) -> bool {
        let Some((path, full)) = self.viewer_media_key() else {
            return false;
        };
        if media_kind_of(&path) == Some(MediaKind::Audio) {
            if let Some(player) = self.code.tools.ext.media.player.as_mut() {
                player.toggle_pause();
                return true;
            }
            if let Some(player) = AudioPlayer::start(&full) {
                self.code.tools.ext.media.player = Some(player);
                return true;
            }
        }
        self.open_in_default_app(&path)
    }

    /// Stop in-app playback and rewind.
    pub fn media_stop(&mut self) -> bool {
        self.code.tools.ext.media.player.take().is_some()
    }

    /// Whether the in-app player has a track going (playing or paused).
    #[must_use]
    pub fn media_player_active(&self) -> bool {
        self.code.tools.ext.media.player.is_some()
    }

    /// Whether the in-app player is paused.
    #[must_use]
    pub fn media_player_paused(&self) -> bool {
        self.code
            .tools
            .ext
            .media
            .player
            .as_ref()
            .is_some_and(|player| player.paused)
    }

    /// Drop a player whose track ended; true when the card must redraw.
    pub(crate) fn poll_media_player(&mut self) -> bool {
        let ended = self
            .code
            .tools
            .ext
            .media
            .player
            .as_mut()
            .is_some_and(AudioPlayer::finished);
        if ended {
            self.code.tools.ext.media.player = None;
        }
        ended
    }
}

fn media_kind_of(path: &str) -> Option<MediaKind> {
    let ext = path.rsplit_once('.')?.1;
    if audio_extension(ext) {
        Some(MediaKind::Audio)
    } else if video_extension(ext) {
        Some(MediaKind::Video)
    } else {
        None
    }
}
