//! Audio and video metadata read natively from container headers (WAV, MP3, FLAC, Ogg, MP4/MOV,
//! WebM/Matroska) and the command that hands the file to the OS default player.

use lumen_common::text::find_bytes;
use std::path::Path;

/// What kind of media a file is.
mod ebml;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,
}

/// Metadata card shown for an audio or video file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub kind: Option<MediaKind>,
    pub format: String,
    pub duration_ms: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub rate_hz: Option<u32>,
    pub channels: Option<u8>,
}

/// Audio file extensions recognized by the viewer.
#[must_use]
pub fn audio_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp3" | "wav" | "ogg" | "oga" | "m4a" | "aac" | "flac" | "opus"
    )
}

/// Video file extensions recognized by the viewer.
#[must_use]
pub fn video_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mov" | "webm" | "mkv" | "avi" | "m4v"
    )
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    let slice = bytes.get(at..at + 8)?;
    Some(u64::from_be_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}
fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
fn le_u64(bytes: &[u8], at: usize) -> Option<u64> {
    let slice = bytes.get(at..at + 8)?;
    Some(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

/// Read metadata from an audio/video file's header bytes, or `None` when unrecognized.
#[must_use]
pub fn media_metadata(bytes: &[u8]) -> Option<MediaInfo> {
    wav(bytes)
        .or_else(|| flac(bytes))
        .or_else(|| ogg(bytes))
        .or_else(|| mp4(bytes))
        .or_else(|| mp3(bytes))
        .or_else(|| ebml::ebml(bytes))
}

fn wav(bytes: &[u8]) -> Option<MediaInfo> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut info = MediaInfo {
        kind: Some(MediaKind::Audio),
        format: "WAV".into(),
        ..MediaInfo::default()
    };
    let mut at = 12;
    let mut byte_rate = 0u32;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = usize::try_from(le_u32(bytes, at + 4)?).unwrap_or(0);
        let body = at + 8;
        if id == b"fmt " && body + 16 <= bytes.len() {
            info.channels = Some(bytes[body + 2]);
            info.rate_hz = le_u32(bytes, body + 4);
            byte_rate = le_u32(bytes, body + 8).unwrap_or(0);
        } else if id == b"data" {
            if byte_rate > 0 {
                info.duration_ms = Some(u64::from(size as u32) * 1000 / u64::from(byte_rate));
            }
            break;
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    Some(info)
}

fn flac(bytes: &[u8]) -> Option<MediaInfo> {
    if !bytes.starts_with(b"fLaC") {
        return None;
    }
    let mut at = 4;
    while at + 4 <= bytes.len() {
        let header = bytes[at];
        let last = header & 0x80 != 0;
        let block_type = header & 0x7f;
        let length = (usize::from(bytes[at + 1]) << 16)
            | (usize::from(bytes[at + 2]) << 8)
            | usize::from(bytes[at + 3]);
        let body = at + 4;
        if block_type == 0 && body + 34 <= bytes.len() {
            let packed = &bytes[body + 10..body + 18];
            let rate_hz = (u32::from(packed[0]) << 12)
                | (u32::from(packed[1]) << 4)
                | (u32::from(packed[2]) >> 4);
            let channels = ((packed[2] >> 1) & 0x7) + 1;
            let total_frames = (u64::from(packed[3] & 0x0f) << 32)
                | (u64::from(packed[4]) << 24)
                | (u64::from(packed[5]) << 16)
                | (u64::from(packed[6]) << 8)
                | u64::from(packed[7]);
            let duration = if rate_hz > 0 {
                Some(total_frames * 1000 / u64::from(rate_hz))
            } else {
                None
            };
            return Some(MediaInfo {
                kind: Some(MediaKind::Audio),
                format: "FLAC".into(),
                duration_ms: duration,
                rate_hz: (rate_hz > 0).then_some(rate_hz),
                channels: Some(channels),
                ..MediaInfo::default()
            });
        }
        if last {
            break;
        }
        at = body + length;
    }
    Some(MediaInfo {
        kind: Some(MediaKind::Audio),
        format: "FLAC".into(),
        ..MediaInfo::default()
    })
}

fn ogg(bytes: &[u8]) -> Option<MediaInfo> {
    if !bytes.starts_with(b"OggS") {
        return None;
    }
    let mut info = MediaInfo {
        kind: Some(MediaKind::Audio),
        format: "Ogg".into(),
        ..MediaInfo::default()
    };
    // First page payload starts after 27 header bytes plus the segment count table.
    let segments = *bytes.get(26)? as usize;
    let payload = 27 + segments;
    let body = bytes.get(payload..)?;
    let mut rate = 0u32;
    if body.len() >= 16 && body.starts_with(b"\x01vorbis") {
        info.format = "Vorbis".into();
        info.channels = Some(body[11]);
        rate = u32::from_le_bytes([body[12], body[13], body[14], body[15]]);
        info.rate_hz = Some(rate);
    } else if body.len() >= 19 && body.starts_with(b"OpusHead") {
        info.format = "Opus".into();
        info.channels = Some(body[9]);
        rate = 48_000;
        let input_rate = u32::from_le_bytes([body[12], body[13], body[14], body[15]]);
        info.rate_hz = Some(input_rate);
    }
    // The last page's granule position is the frame count.
    let mut at = 0;
    let mut last_granule = 0u64;
    while at + 27 <= bytes.len() && &bytes[at..at + 4] == b"OggS" {
        if let Some(granule) = le_u64(bytes, at + 6)
            && granule != u64::MAX
        {
            last_granule = granule;
        }
        let count = usize::from(bytes[at + 26]);
        let size_at = at + 27;
        let Some(table) = bytes.get(size_at..size_at + count) else {
            break;
        };
        let data_len: usize = table.iter().map(|value| usize::from(*value)).sum();
        at = size_at + count + data_len;
    }
    if rate > 0 && last_granule > 0 {
        info.duration_ms = Some(last_granule * 1000 / u64::from(rate));
    }
    Some(info)
}

fn mp4(bytes: &[u8]) -> Option<MediaInfo> {
    let ftyp = find_bytes(bytes.get(..64)?, b"ftyp")?;
    let brand = bytes.get(ftyp + 4..ftyp + 8)?;
    let quicktime = brand == b"qt  ";
    let mut info = MediaInfo {
        kind: Some(MediaKind::Audio),
        format: if quicktime {
            "MOV".into()
        } else {
            "MP4".into()
        },
        ..MediaInfo::default()
    };
    if let Some(pos) = find_bytes(bytes, b"mvhd") {
        let body = pos + 4;
        let version = *bytes.get(body).unwrap_or(&0);
        let (timescale, duration) = if version == 1 {
            (be_u32(bytes, body + 20)?, be_u64(bytes, body + 24)?)
        } else {
            (
                be_u32(bytes, body + 12)?,
                u64::from(be_u32(bytes, body + 16)?),
            )
        };
        if timescale > 0 {
            info.duration_ms = Some(duration * 1000 / u64::from(timescale));
        }
    }
    if let Some(pos) = find_bytes(bytes, b"tkhd") {
        let body = pos + 4;
        let version = *bytes.get(body).unwrap_or(&0);
        let dims = if version == 1 { body + 88 } else { body + 76 };
        if let (Some(w), Some(h)) = (be_u32(bytes, dims), be_u32(bytes, dims + 4)) {
            let (w, h) = (w >> 16, h >> 16);
            if w > 0 && h > 0 {
                info.kind = Some(MediaKind::Video);
                info.width = Some(w);
                info.height = Some(h);
            }
        }
    }
    if let Some(title) = mp4_tag(bytes, *b"\xa9nam") {
        info.title = Some(title);
    }
    if let Some(artist) = mp4_tag(bytes, *b"\xa9ART") {
        info.artist = Some(artist);
    }
    Some(info)
}

fn mp4_tag(bytes: &[u8], marker: [u8; 4]) -> Option<String> {
    let at = find_bytes(bytes, &marker)?;
    let data = find_bytes(&bytes[at..], b"data")? + at;
    let size = be_u32(bytes, data.checked_sub(4)?)? as usize;
    if size < 16 {
        return None;
    }
    let payload = bytes.get(data + 12..data + size)?;
    let text = String::from_utf8_lossy(payload).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn syncsafe(bytes: &[u8], at: usize) -> Option<usize> {
    let slice = bytes.get(at..at + 4)?;
    if slice.iter().any(|byte| byte & 0x80 != 0) {
        return None;
    }
    Some(
        (usize::from(slice[0]) << 21)
            | (usize::from(slice[1]) << 14)
            | (usize::from(slice[2]) << 7)
            | usize::from(slice[3]),
    )
}

fn id3_text(payload: &[u8]) -> String {
    let Some((&encoding, rest)) = payload.split_first() else {
        return String::new();
    };
    let bytes = match encoding {
        0 | 3 => rest.to_vec(),
        1 | 2 => {
            let mut swapped = Vec::with_capacity(rest.len());
            let mut index = 0;
            if rest.starts_with(&[0xFF, 0xFE]) || rest.starts_with(&[0xFE, 0xFF]) {
                index = 2;
            }
            while index + 1 < rest.len() {
                swapped.push(rest[index]);
                swapped.push(rest[index + 1]);
                index += 2;
            }
            swapped
        }
        _ => rest.to_vec(),
    };

    String::from_utf8_lossy(&bytes)
        .trim_matches('\0')
        .trim()
        .to_owned()
}

fn mp3(bytes: &[u8]) -> Option<MediaInfo> {
    let mut info = MediaInfo {
        kind: Some(MediaKind::Audio),
        format: "MP3".into(),
        ..MediaInfo::default()
    };
    let mut audio_start = 0usize;
    if bytes.starts_with(b"ID3") && bytes.len() >= 10 {
        let version = bytes[3];
        let flags = bytes[5];
        let size = syncsafe(bytes, 6)?;
        audio_start = 10 + size + if flags & 0x10 != 0 { 10 } else { 0 };
        let mut at = 10;
        let end = (10 + size).min(bytes.len());
        while at + 6 <= end {
            let id = &bytes[at..at + 4];
            if id[0] == 0 {
                break;
            }
            let frame_size = if version >= 4 {
                syncsafe(bytes, at + 4)?
            } else {
                be_u32(bytes, at + 4)? as usize
            };
            let body = at + 10;
            if body + frame_size > bytes.len() {
                break;
            }
            let payload = &bytes[body..body + frame_size];
            match id {
                b"TIT2" => info.title = Some(id3_text(payload)),
                b"TPE1" => info.artist = Some(id3_text(payload)),
                _ => {}
            }
            at = body + frame_size;
        }
    } else if bytes.len() < 4 || bytes[0] != 0xFF {
        return None;
    }
    // First MPEG audio frame after any tag.
    let search_end = (audio_start + 8192).min(bytes.len());
    let mut frame_at = None;
    let mut index = audio_start;
    while index + 4 <= search_end {
        if bytes[index] == 0xFF && bytes[index + 1] & 0xE0 == 0xE0 {
            frame_at = Some(index);
            break;
        }
        index += 1;
    }
    let frame = frame_at?;
    let b1 = bytes[frame + 1];
    let b2 = bytes[frame + 2];
    let version_bits = (b1 >> 3) & 0x03;
    let layer_bits = (b1 >> 1) & 0x03;
    let bitrate_index = usize::from(b2 >> 4);
    let rate_index = usize::from((b2 >> 2) & 0x03);
    let channel_mode = b2 >> 6;
    if version_bits == 1
        || layer_bits == 0
        || bitrate_index == 0
        || bitrate_index == 15
        || rate_index == 3
    {
        return None;
    }
    const RATES: [u32; 3] = [44100, 48000, 32000];
    let base_rate = RATES[rate_index];
    let rate_hz = match version_bits {
        3 => base_rate,
        2 => base_rate / 2,
        _ => base_rate / 4,
    };
    const BITRATES_V1_L3: [u32; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const BITRATES_V2_L3: [u32; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];
    let bitrate_kbps = if version_bits == 3 {
        BITRATES_V1_L3[bitrate_index]
    } else {
        BITRATES_V2_L3[bitrate_index]
    };
    if bitrate_kbps == 0 || rate_hz == 0 {
        return None;
    }
    info.rate_hz = Some(rate_hz);
    info.channels = Some(if channel_mode == 3 { 1 } else { 2 });
    let audio_bytes = bytes.len().saturating_sub(audio_start) as u64;
    info.duration_ms = Some(audio_bytes * 8 / u64::from(bitrate_kbps));
    Some(info)
}

/// Platform default-player invocation for `path` (never a shell string).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Build the command that opens `path` in the OS default player/app.
#[must_use]
pub fn default_player_command(path: &Path, macos: bool, windows: bool) -> PlayerCommand {
    let text = path.to_string_lossy().into_owned();
    if macos {
        PlayerCommand {
            program: "open".into(),
            args: vec![text],
        }
    } else if windows {
        PlayerCommand {
            program: "powershell".into(),
            args: vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                "Start-Process -LiteralPath $args[0]".into(),
                text,
            ],
        }
    } else {
        PlayerCommand {
            program: "xdg-open".into(),
            args: vec![text],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_yields_rate_channels_and_duration() {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&0u32.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&192_000u32.to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&192_000u32.to_le_bytes());
        let info = media_metadata(&wav).expect("wav");
        assert_eq!(info.format, "WAV");
        assert_eq!(info.kind, Some(MediaKind::Audio));
        assert_eq!(info.rate_hz, Some(48_000));
        assert_eq!(info.channels, Some(2));
        assert_eq!(info.duration_ms, Some(1000));
    }

    #[test]
    fn mp3_id3_tags_and_frame_duration() {
        let mut mp3 = b"ID3\x03\x00\x00".to_vec();
        let frames = [
            (b"TIT2", b"\x03Hello".as_slice()),
            (b"TPE1", b"\x03Artist".as_slice()),
        ];
        let frames_len: usize = frames.iter().map(|(_, payload)| 10 + payload.len()).sum();
        let size = frames_len;
        mp3.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        for (id, payload) in frames {
            mp3.extend_from_slice(id);
            mp3.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            mp3.extend_from_slice(&[0, 0]);
            mp3.extend_from_slice(payload);
        }
        // MPEG-1 Layer III, 128 kbps, 44100 Hz, stereo.
        mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        mp3.resize(mp3.len() + 16_000, 0);
        let info = media_metadata(&mp3).expect("mp3");
        assert_eq!(info.format, "MP3");
        assert_eq!(info.title.as_deref(), Some("Hello"));
        assert_eq!(info.artist.as_deref(), Some("Artist"));
        assert_eq!(info.rate_hz, Some(44_100));
        assert_eq!(info.channels, Some(2));
        let duration = info.duration_ms.expect("duration");
        assert!((900..=1100).contains(&duration), "{duration}");
    }

    #[test]
    fn mp4_mvhd_and_tkhd_give_video_duration_and_size() {
        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&[0, 0, 0, 16]);
        mp4.extend_from_slice(b"ftypisom\0\0\0\0");
        let mut mvhd = vec![0u8; 100];
        mvhd[0] = 0;
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&5000u32.to_be_bytes());
        let mut tkhd = vec![0u8; 84];
        tkhd[0] = 0;
        let dims = 76;
        tkhd[dims..dims + 4].copy_from_slice(&(1920u32 << 16).to_be_bytes());
        tkhd[dims + 4..dims + 8].copy_from_slice(&(1080u32 << 16).to_be_bytes());
        let mut moov = Vec::new();
        moov.extend_from_slice(&((8 + mvhd.len()) as u32).to_be_bytes());
        moov.extend_from_slice(b"mvhd");
        moov.extend_from_slice(&mvhd);
        moov.extend_from_slice(&((8 + 8 + tkhd.len()) as u32).to_be_bytes());
        moov.extend_from_slice(b"trak");
        moov.extend_from_slice(&((8 + tkhd.len()) as u32).to_be_bytes());
        moov.extend_from_slice(b"tkhd");
        moov.extend_from_slice(&tkhd);
        mp4.extend_from_slice(&((8 + moov.len()) as u32).to_be_bytes());
        mp4.extend_from_slice(b"moov");
        mp4.extend_from_slice(&moov);
        let info = media_metadata(&mp4).expect("mp4");
        assert_eq!(info.format, "MP4");
        assert_eq!(info.kind, Some(MediaKind::Video));
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.height, Some(1080));
        assert_eq!(info.duration_ms, Some(5000));
    }
}
