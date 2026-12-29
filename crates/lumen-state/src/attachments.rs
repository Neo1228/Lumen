//! Pending image attachments in the composer: dropped or pasted image paths become base64 vision
//! attachments for the next user turn, shown as chips above the text field.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use lumen_common::hash::sha256_hex;
use lumen_provider::{
    ImageAttachment, MAX_IMAGE_BYTES, MAX_IMAGES_PER_MESSAGE, attachment_from_path, base64_encode,
    image_media_type, is_image_path,
};

use crate::State;
use crate::model::{Msg, MsgImage};
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// Height reserved above the field when at least one image is staged (chip row plus card gap).
pub const COMPOSER_CHIPS_H: f32 = 32.0;

/// Data-directory subfolder holding content-addressed message images.
pub(crate) const ATTACHMENTS_DIR: &str = "attachments";
/// Total bytes of stored attachment files; new images past this are sent but not persisted.
const MAX_STORE_BYTES: u64 = 64 * 1024 * 1024;
/// Most stored attachment files.
const MAX_STORE_FILES: usize = 512;

pub(crate) fn decode_base64(data: &str) -> Option<Vec<u8>> {
    let bytes = data.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let value = |ch: u8| -> Option<u8> {
        match ch {
            b'A'..=b'Z' => Some(ch - b'A'),
            b'a'..=b'z' => Some(ch - b'a' + 26),
            b'0'..=b'9' => Some(ch - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|&&ch| ch == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut bits = 0u32;
        for &ch in &chunk[..4 - pad] {
            bits = (bits << 6) | u32::from(value(ch)?);
        }
        bits <<= 6 * pad as u32;
        out.push((bits >> 16) as u8);
        if pad < 2 {
            out.push((bits >> 8) as u8);
        }
        if pad < 1 {
            out.push(bits as u8);
        }
    }
    Some(out)
}

fn attachments_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(ATTACHMENTS_DIR)
}

fn attachment_path(data_dir: &Path, sha256: &str) -> Option<PathBuf> {
    if sha256.len() != 64 || !sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    Some(attachments_dir(data_dir).join(sha256))
}

fn is_image_ref_valid(sha256: &str) -> bool {
    sha256.len() == 64 && sha256.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// Text of the saved chats on disk: the chat store and every window's spilled transcripts.
/// Another process (a headless run, a window that just closed) may have saved references there
/// that this one has not loaded.
fn saved_chats(data_dir: &Path) -> Vec<String> {
    let mut texts: Vec<String> = fs::read_to_string(data_dir.join("sessions.json"))
        .into_iter()
        .collect();
    let mut folders = vec![data_dir.join(crate::persist::cold::SPILL_DIR)];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => texts.extend(fs::read_to_string(entry.path())),
                Err(_) => {}
            }
        }
    }
    texts
}

/// Remove store files no message refers to. A referenced file is never removed: a full store
/// refuses new images instead.
fn prune_store(data_dir: &Path, referenced: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(attachments_dir(data_dir)) else {
        return;
    };
    let mut saved: Option<Vec<String>> = None;
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if is_image_ref_valid(&name)
            && (referenced.contains(&name)
                || saved
                    .get_or_insert_with(|| saved_chats(data_dir))
                    .iter()
                    .any(|text| text.contains(&name)))
        {
            continue;
        }
        let _ = fs::remove_file(entry.path());
    }
}

fn store_bytes(dir: &Path, bytes: &[u8]) -> Result<String, String> {
    let hash = sha256_hex(bytes);
    if lumen_core::fsutil::ensure_private_dir(dir).is_err() {
        return Err(
            crate::i18n::tr("state.msg.could_not_create_the_attachment_folder").to_string(),
        );
    }
    let path = dir.join(&hash);
    if path.is_file() {
        return Ok(hash);
    }
    let mut files = 0usize;
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                files += 1;
                total = total.saturating_add(meta.len());
            }
        }
    }
    if files >= MAX_STORE_FILES || total.saturating_add(bytes.len() as u64) > MAX_STORE_BYTES {
        return Err(crate::i18n::tr("state.msg.image_storage_is_full").to_string());
    }
    lumen_core::fsutil::write_private(&path, bytes).map_err(|err| {
        crate::i18n::tr_args(
            "state.msg.could_not_write_image_err",
            &[(
                "err",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
            )],
        )
    })?;
    Ok(hash)
}

/// Load the stored images of one message for replay. Missing, corrupt or oversized files are
/// skipped, so a damaged store never breaks a turn.
pub(crate) fn load_message_images(data_dir: &Path, msg: &Msg) -> Vec<ImageAttachment> {
    let mut out = Vec::new();
    for image in msg.images.iter().take(MAX_IMAGES_PER_MESSAGE) {
        let Some(path) = attachment_path(data_dir, &image.sha256) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES as u64 {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if sha256_hex(&bytes) != image.sha256 {
            continue;
        }
        let Some(media_type) = image_media_type(&bytes) else {
            continue;
        };
        out.push(ImageAttachment {
            name: image.name.clone(),
            media_type: media_type.to_string(),
            data: base64_encode(&bytes),
        });
    }
    out
}

impl State {
    /// Copy the turn's images into the content-addressed store and return the references saved
    /// on the user message. Images past the store cap or with invalid data are sent now but not
    /// persisted.
    pub(crate) fn persist_turn_images(&self, images: &[ImageAttachment]) -> Vec<MsgImage> {
        let dir = attachments_dir(&self.host.data_dir);
        let mut decoded: Vec<(usize, Vec<u8>)> = Vec::new();
        for (index, image) in images.iter().take(MAX_IMAGES_PER_MESSAGE).enumerate() {
            let Some(bytes) = decode_base64(&image.data) else {
                continue;
            };
            if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
                continue;
            }
            decoded.push((index, bytes));
        }
        if decoded.is_empty() {
            return Vec::new();
        }
        let mut referenced: HashSet<String> = self.referenced_images();
        for (_, bytes) in &decoded {
            referenced.insert(sha256_hex(bytes));
        }
        // Another open window holds chats this process cannot see, so nothing is removed then.
        let current = self.current_window_id();
        let alone = crate::window_registry::live_windows(&self.host.data_dir)
            .iter()
            .all(|window| Some(window.id.as_str()) == current.as_deref());
        if alone {
            prune_store(&self.host.data_dir, &referenced);
        }
        let mut refs = Vec::new();
        for (index, bytes) in decoded {
            let Ok(sha256) = store_bytes(&dir, &bytes) else {
                continue;
            };
            let image = &images[index];
            refs.push(MsgImage {
                name: image.name.clone(),
                media_type: image.media_type.clone(),
                sha256,
                bytes: bytes.len() as u64,
            });
        }
        refs
    }

    /// Images staged for the next turn.
    pub fn pending_images(&self) -> &[ImageAttachment] {
        &self.composer.pending_images
    }

    /// Height the composer reserves for image chips.
    pub(crate) fn composer_chips_h(&self) -> f32 {
        if self.composer.pending_images.is_empty() {
            0.0
        } else {
            COMPOSER_CHIPS_H
        }
    }

    /// Attach an image file (PNG, JPEG, GIF or WebP, at most 4 MiB each and 4 per message).
    /// Returns false and shows why on failure.
    pub fn attach_image_path(&mut self, path: &Path) -> bool {
        if self.composer.pending_images.len() >= MAX_IMAGES_PER_MESSAGE {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.at_most_max_images_per_message_images_per_message",
                &[(
                    "MAX_IMAGES_PER_MESSAGE",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&MAX_IMAGES_PER_MESSAGE)),
                )],
            ));
            return false;
        }
        match attachment_from_path(path) {
            Ok(image) => {
                let name = image.name.clone();
                self.composer.pending_images.push(image);
                self.set_focus(FocusArea::Chat);
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.attached_image_name",
                    &[(
                        "name",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                    )],
                ));
                self.mark_dirty();
                true
            }
            Err(reason) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.image_not_attached_reason",
                    &[(
                        "reason",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                    )],
                ));
                false
            }
        }
    }

    /// Remove one staged image chip.
    pub fn remove_pending_image(&mut self, index: usize) {
        if index < self.composer.pending_images.len() {
            self.composer.pending_images.remove(index);
            self.mark_dirty();
        }
    }

    /// True when pasted text is a path to an existing image file (whole paste, not typing).
    pub(crate) fn paste_image_path(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty()
            || trimmed.len() > 1024
            || trimmed.contains(['\n', '\r'])
            || !is_image_path(Path::new(trimmed))
        {
            return false;
        }
        let path = Path::new(trimmed);
        if path.is_file() {
            return self.attach_image_path(path);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    fn state(tag: &str) -> (State, TestDir) {
        let dir = TestDir::with_prefix("lumen-attach", tag).canonical();
        let workspace = dir.join("workspace");
        let _ = fs::create_dir_all(&workspace);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&workspace);
        (state, dir)
    }

    fn png_path(dir: &TestDir, name: &str) -> PathBuf {
        let path = dir.join("workspace").join(name);
        fs::write(&path, b"\x89PNG\r\n\x1a\nframe").expect("write png");
        path
    }

    #[test]
    fn dropped_image_files_attach_and_bad_or_excess_images_are_refused() {
        let (mut state, dir) = state("drop");
        let path = png_path(&dir, "dropped.png");
        state.attach_dropped_path(&path);
        assert_eq!(state.pending_images().len(), 1);
        assert!(state.composer.draft.is_empty());

        let not_image = dir.join("workspace").join("notes.txt");
        fs::write(&not_image, "text").expect("write text");
        assert!(!state.attach_image_path(&not_image));
        assert_eq!(state.pending_images().len(), 1);

        let bad = dir.join("workspace").join("fake.png");
        fs::write(&bad, b"not a png").expect("write bad");
        assert!(!state.attach_image_path(&bad));

        for index in 0..3 {
            let path = png_path(&dir, &format!("more-{index}.png"));
            assert!(state.attach_image_path(&path), "image {index}");
        }
        assert_eq!(state.pending_images().len(), MAX_IMAGES_PER_MESSAGE);
        let extra = png_path(&dir, "overflow.png");
        assert!(!state.attach_image_path(&extra));
        assert_eq!(state.pending_images().len(), MAX_IMAGES_PER_MESSAGE);
    }

    #[test]
    fn turn_images_are_stored_by_hash_referenced_from_sessions_and_replayed() {
        let (mut state, dir) = state("persist");
        let path = png_path(&dir, "frame.png");
        assert!(state.attach_image_path(&path));
        let image = state.pending_images()[0].clone();
        let refs = state.persist_turn_images(std::slice::from_ref(&image));
        assert_eq!(refs.len(), 1);
        let r = &refs[0];
        assert_eq!(r.name, "frame.png");
        assert_eq!(r.media_type, "image/png");
        assert_eq!(r.bytes, 13);
        assert_eq!(r.sha256.len(), 64);
        let stored = state.host.data_dir.join(ATTACHMENTS_DIR).join(&r.sha256);
        let bytes = fs::read(&stored).expect("stored image");
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\nframe");

        if state.chats.sessions.is_empty() {
            state.new_session();
        }
        let mut msg = Msg::user("");
        msg.images.push(r.clone());
        state.chats.sessions[0].messages.push(msg);
        state.save();
        let saved =
            fs::read_to_string(state.host.data_dir.join("sessions.json")).unwrap_or_default();
        assert!(
            saved.contains(&r.sha256),
            "sessions.json references the stored image"
        );
        assert!(
            !saved.contains(&image.data),
            "the base64 image body is not duplicated in sessions.json"
        );

        let loaded =
            load_message_images(&state.host.data_dir, &state.chats.sessions[0].messages[0]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "frame.png");
        assert_eq!(loaded[0].media_type, "image/png");
        assert_eq!(loaded[0].data, image.data);

        // A fresh state reading the same data dir replays the stored image on later turns.
        let reloaded = State::new_with_data_dir(state.host.data_dir.clone());
        let context = crate::chat_context::build_context_for_model_with_images(
            &reloaded.chats.sessions[0].messages,
            100_000,
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            &|msg| load_message_images(&reloaded.host.data_dir, msg),
        );
        assert_eq!(context.history.len(), 1);
        assert_eq!(context.history[0].images.len(), 1);
        assert_eq!(context.history[0].images[0].data, image.data);
    }

    #[test]
    fn missing_or_corrupt_store_files_are_skipped_and_unreferenced_files_pruned() {
        let (mut state, _dir) = state("prune");
        let images = [
            lumen_provider::attachment_from_bytes("a.png", b"\x89PNG\r\n\x1a\nfirst").expect("png"),
            lumen_provider::attachment_from_bytes("b.png", b"\x89PNG\r\n\x1a\nsecond")
                .expect("png"),
        ];
        let refs = state.persist_turn_images(&images);
        assert_eq!(refs.len(), 2);
        let store = state.host.data_dir.join(ATTACHMENTS_DIR);
        let stale = store.join("0".repeat(64));
        fs::write(&stale, b"orphan").expect("orphan");
        if state.chats.sessions.is_empty() {
            state.new_session();
        }
        let mut msg = Msg::user("");
        msg.images.push(refs[0].clone());
        let missing_ref = MsgImage {
            name: "gone.png".into(),
            media_type: "image/png".into(),
            sha256: "f".repeat(64),
            bytes: 10,
        };
        msg.images.push(missing_ref);
        state.chats.sessions[0].messages.push(msg);
        // Persisting again prunes the orphan file and keeps referenced ones.
        let again = state.persist_turn_images(&[images[1].clone()]);
        assert_eq!(again.len(), 1);
        assert!(!stale.exists(), "unreferenced attachment file was pruned");
        let loaded =
            load_message_images(&state.host.data_dir, &state.chats.sessions[0].messages[0]);
        assert_eq!(loaded.len(), 1, "missing reference is skipped");
        // Corrupting the referenced file makes replay skip it too.
        fs::write(store.join(&refs[0].sha256), b"\x89PNG\r\n\x1a\ntampered").unwrap();
        let loaded =
            load_message_images(&state.host.data_dir, &state.chats.sessions[0].messages[0]);
        assert!(loaded.is_empty());
    }

    #[test]
    fn base64_decode_matches_encode_for_all_tail_lengths() {
        for raw in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"hello",
            b"\x89PNG\r\n\x1a\nframe",
        ] {
            let encoded = base64_encode(raw);
            assert_eq!(decode_base64(&encoded).as_deref(), Some(raw));
        }
        assert!(decode_base64("not base64!").is_none());
    }

    #[test]
    fn pruning_keeps_images_saved_by_another_window_or_process() {
        let (state, dir) = state("shared");
        let first =
            lumen_provider::attachment_from_bytes("a.png", b"\x89PNG\r\n\x1a\nfirst").expect("png");
        let second = lumen_provider::attachment_from_bytes("b.png", b"\x89PNG\r\n\x1a\nsecond")
            .expect("png");
        let kept = state.persist_turn_images(std::slice::from_ref(&first))[0].clone();
        let file = state.host.data_dir.join(ATTACHMENTS_DIR).join(&kept.sha256);

        let other =
            crate::window_registry::WindowHandle::register(&state.host.data_dir, Some(&*dir))
                .expect("other window");
        state.persist_turn_images(std::slice::from_ref(&second));
        assert!(file.is_file(), "another window may refer to it");
        drop(other);

        let spill = state
            .host
            .data_dir
            .join(crate::persist::cold::SPILL_DIR)
            .join("w");
        fs::create_dir_all(&spill).expect("spill dir");
        fs::write(spill.join("t.json"), &kept.sha256).expect("spill");
        state.persist_turn_images(std::slice::from_ref(&second));
        assert!(file.is_file(), "a spilled chat refers to it");

        fs::remove_file(spill.join("t.json")).expect("forget");
        state.persist_turn_images(std::slice::from_ref(&second));
        assert!(!file.exists(), "nothing refers to it any more");
    }
}
