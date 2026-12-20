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

#[derive(Default)]
pub(crate) struct MediaUi {
    key: String,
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
                true
            }
            None if self.key.is_empty() => false,
            None => {
                self.key.clear();
                self.info = None;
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
        let viewer = self.viewer.as_ref()?;
        if viewer.image_png.is_some() {
            return None;
        }
        media_kind_of(&viewer.path)?;
        Some((viewer.path.clone(), self.cwd.join(&viewer.path)))
    }

    /// Whether the open file is audio or video shown as a media card.
    pub fn viewer_media_active(&self) -> bool {
        self.viewer_media_key().is_some()
    }

    /// The media card of the open file.
    pub fn viewer_media(&self) -> Option<MediaSnapshot> {
        let viewer = self.viewer.as_ref()?;
        let (key, _) = self.viewer_media_key()?;
        let kind = media_kind_of(&viewer.path)?;
        let ui = &self.tools.ext.media;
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

    /// Play the open media file in the OS default player.
    pub fn media_play(&mut self) -> bool {
        let Some((path, _)) = self.viewer_media_key() else {
            return false;
        };
        self.open_in_default_app(&path)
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
