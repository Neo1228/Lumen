//! Image attachment validation and std-only base64 encoding for vision content blocks.

use crate::types::ImageAttachment;

/// Largest image accepted after decoding, in bytes (4 MiB).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Most images accepted on one message.
pub const MAX_IMAGES_PER_MESSAGE: usize = 4;

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard padded base64 without line breaks.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |acc, (i, &byte)| {
            acc | u32::from(byte) << (16 - 8 * i)
        });
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(
                    BASE64_TABLE[(bits >> (18 - 6 * i) & 0x3f) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Sniff a supported image type from its magic bytes.
pub fn image_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Validate image bytes and build an attachment. Refuses unknown formats and anything over
/// [`MAX_IMAGE_BYTES`].
pub fn attachment_from_bytes(name: &str, bytes: &[u8]) -> Result<ImageAttachment, String> {
    if bytes.is_empty() {
        return Err("image is empty".to_string());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "image is {} bytes; the limit is {MAX_IMAGE_BYTES} bytes",
            bytes.len()
        ));
    }
    let Some(media_type) = image_media_type(bytes) else {
        return Err("unsupported image type (use PNG, JPEG, GIF or WebP)".to_string());
    };
    Ok(ImageAttachment {
        name: name.to_string(),
        media_type: media_type.to_string(),
        data: base64_encode(bytes),
    })
}

/// File extension check used before reading an attachment from disk.
pub fn is_image_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
}

/// Read a local image file (bounded to [`MAX_IMAGE_BYTES`]) into an attachment.
pub fn attachment_from_path(path: &std::path::Path) -> Result<ImageAttachment, String> {
    let metadata = std::fs::metadata(path).map_err(|err| format!("unreadable image: {err}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".to_string());
    }
    if metadata.len() > MAX_IMAGE_BYTES as u64 {
        return Err(format!(
            "image is {} bytes; the limit is {MAX_IMAGE_BYTES} bytes",
            metadata.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|err| format!("unreadable image: {err}"))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_string());
    attachment_from_bytes(&name, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors_for_all_tail_lengths() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
    }

    #[test]
    fn sniffing_accepts_supported_formats_and_refuses_others() {
        assert_eq!(
            image_media_type(b"\x89PNG\r\n\x1a\nrest"),
            Some("image/png")
        );
        assert_eq!(
            image_media_type(b"\xff\xd8\xff\xe0rest"),
            Some("image/jpeg")
        );
        assert_eq!(image_media_type(b"GIF89a..."), Some("image/gif"));
        assert_eq!(image_media_type(b"RIFF1234WEBP"), Some("image/webp"));
        assert_eq!(image_media_type(b"<svg></svg>"), None);
        assert_eq!(image_media_type(b"%PDF-1.7"), None);
    }

    #[test]
    fn oversized_and_empty_images_are_refused() {
        let png = b"\x89PNG\r\n\x1a\npayload";
        let ok = attachment_from_bytes("shot.png", png).expect("valid png");
        assert_eq!(ok.media_type, "image/png");
        assert_eq!(ok.name, "shot.png");
        assert!(attachment_from_bytes("x.png", &[]).is_err());
        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(attachment_from_bytes("big.png", &huge).is_err());
        assert!(attachment_from_bytes("doc.pdf", b"%PDF-1.7").is_err());
    }
}
