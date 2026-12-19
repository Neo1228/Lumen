//! Standard-library WAV reading for the growing dictation clip: a RIFF header parser and a tail
//! reader that yields only the PCM values appended since the previous poll.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// What the header of the clip says about its PCM layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WavInfo {
    /// Byte offset of the first PCM value inside the file.
    pub(crate) data_offset: u64,
    pub(crate) rate_hz: u32,
    pub(crate) channels: u16,
    pub(crate) bits: u16,
}

impl WavInfo {
    /// The recorder plan writes 16 kHz mono 16-bit PCM, the layout the VAD works in.
    pub(crate) fn is_vad_layout(&self) -> bool {
        self.rate_hz == crate::dictation::vad::RATE_HZ && self.channels == 1 && self.bits == 16
    }
}

/// Parse a RIFF/WAVE header up to the `data` chunk. Returns `None` when the bytes are not a
/// complete PCM header yet (a growing file is retried) or not 16-bit PCM.
pub(crate) fn parse_header(bytes: &[u8]) -> Option<WavInfo> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12_usize;
    let mut fmt: Option<(u32, u16, u16)> = None;
    loop {
        let head_end = offset.checked_add(8)?;
        if head_end > bytes.len() {
            return None;
        }
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..head_end].try_into().ok()?) as usize;
        let payload = head_end;
        if id == b"fmt " {
            if payload.checked_add(16)? > bytes.len() {
                return None;
            }
            let format = u16::from_le_bytes([bytes[payload], bytes[payload + 1]]);
            if format != 1 {
                return None;
            }
            let channels = u16::from_le_bytes([bytes[payload + 2], bytes[payload + 3]]);
            let rate = u32::from_le_bytes([
                bytes[payload + 4],
                bytes[payload + 5],
                bytes[payload + 6],
                bytes[payload + 7],
            ]);
            let bits = u16::from_le_bytes([bytes[payload + 14], bytes[payload + 15]]);
            fmt = Some((rate, channels, bits));
        } else if id == b"data" {
            let (rate_hz, channels, bits) = fmt?;
            return Some(WavInfo {
                data_offset: payload as u64,
                rate_hz,
                channels,
                bits,
            });
        }
        offset = payload.checked_add(size)?.checked_add(size & 1)?;
        if offset > bytes.len() {
            return None;
        }
    }
}

/// Reads the PCM values appended to a WAV file since the last [`WavTail::poll`].
#[derive(Debug)]
pub(crate) struct WavTail {
    path: PathBuf,
    info: Option<WavInfo>,
    offset: u64,
    carry: Option<u8>,
}

impl WavTail {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            info: None,
            offset: 0,
            carry: None,
        }
    }

    pub(crate) fn info(&self) -> Option<WavInfo> {
        self.info
    }

    /// Read up to 1 MiB of newly appended bytes as little-endian `i16` values. An odd trailing
    /// byte waits for the next poll so pair boundaries never shift.
    pub(crate) fn poll(&mut self) -> Vec<i16> {
        let Ok(mut file) = File::open(&self.path) else {
            return Vec::new();
        };
        if self.info.is_none() {
            let mut prefix = Vec::new();
            if file.by_ref().take(4096).read_to_end(&mut prefix).is_err() {
                return Vec::new();
            }
            match parse_header(&prefix) {
                Some(info) => {
                    self.info = Some(info);
                    self.offset = info.data_offset;
                }
                None => return Vec::new(),
            }
        }
        let Ok(meta) = file.metadata() else {
            return Vec::new();
        };
        let len = meta.len();
        if len <= self.offset {
            return Vec::new();
        }
        let want = (len - self.offset).min(1 << 20) as usize;
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut buf = vec![0_u8; want];
        let Ok(read) = file.read(&mut buf) else {
            return Vec::new();
        };
        if read == 0 {
            return Vec::new();
        }
        self.offset += read as u64;
        let mut bytes = Vec::with_capacity(read + 1);
        if let Some(byte) = self.carry.take() {
            bytes.push(byte);
        }
        bytes.extend_from_slice(&buf[..read]);
        let whole = bytes.len() / 2;
        let mut pcm = Vec::with_capacity(whole);
        for pair in bytes[..whole * 2].as_chunks::<2>().0 {
            pcm.push(i16::from_le_bytes(*pair));
        }
        if bytes.len() % 2 == 1 {
            self.carry = bytes.last().copied();
        }
        pcm
    }
}

/// Build a canonical 16-bit PCM WAV in memory (used by tests and headless fixtures).
#[cfg(test)]
pub(crate) fn encode_pcm16_wav(rate_hz: u32, channels: u16, pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let block_align = channels.saturating_mul(2);
    let byte_rate = rate_hz.saturating_mul(u32::from(block_align));
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate_hz.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for value in pcm {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-dictation-wav-{tag}-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir.join("clip.wav")
    }

    #[test]
    fn header_parse_reads_layout_and_rejects_non_pcm() {
        let wav = encode_pcm16_wav(16_000, 1, &[1, -2, 3]);
        let info = parse_header(&wav).expect("header");
        assert_eq!(info.data_offset, 44);
        assert_eq!(info.rate_hz, 16_000);
        assert_eq!(info.channels, 1);
        assert_eq!(info.bits, 16);
        assert!(info.is_vad_layout());
        assert!(parse_header(&wav[..20]).is_none());
        let mut bad = wav.clone();
        bad[20] = 3; // IEEE float format
        assert!(parse_header(&bad).is_none());
        let stereo = encode_pcm16_wav(16_000, 2, &[0, 0]);
        assert!(!parse_header(&stereo).expect("header").is_vad_layout());
    }

    #[test]
    fn tail_reads_only_appended_pcm_and_holds_odd_bytes() {
        let path = temp("tail");
        let first = encode_pcm16_wav(16_000, 1, &[100, -100, 200]);
        std::fs::write(&path, &first).expect("write");
        let mut tail = WavTail::new(&path);
        assert_eq!(tail.poll(), vec![100, -100, 200]);
        assert!(tail.poll().is_empty());
        // Append one odd byte then the matching byte: the value appears on the second poll.
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open");
        use std::io::Write;
        file.write_all(&[0x34]).expect("odd byte");
        assert!(tail.poll().is_empty());
        file.write_all(&[0x12]).expect("even byte");
        assert_eq!(tail.poll(), vec![0x1234]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn growing_header_is_retried_until_complete() {
        let path = temp("header");
        let full = encode_pcm16_wav(16_000, 1, &[7, 8]);
        std::fs::write(&path, &full[..16]).expect("partial");
        let mut tail = WavTail::new(&path);
        assert!(tail.poll().is_empty());
        assert!(tail.info().is_none());
        std::fs::write(&path, &full).expect("complete");
        assert_eq!(tail.poll(), vec![7, 8]);
        assert!(tail.info().expect("info").is_vad_layout());
        let _ = std::fs::remove_file(&path);
    }
}
