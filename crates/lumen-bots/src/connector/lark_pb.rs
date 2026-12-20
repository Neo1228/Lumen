//! The protobuf wire codec of the Feishu/Lark long-connection frames (`pbbp2.Frame` and
//! `pbbp2.Header`), plus event fragment reassembly. Only the fields the service uses are read;
//! unknown fields are skipped. Every length is checked against the buffer, so a hostile frame
//! can fail the decode but never read out of bounds or allocate without limit.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Most fragments one event may be split into.
const MAX_FRAGMENTS: u64 = 1024;
/// Most events being reassembled at once.
const MAX_PENDING: usize = 64;
/// How long a partly received event is kept.
const FRAGMENT_TTL: Duration = Duration::from_secs(10);

/// `method` of control frames (ping, pong).
pub const METHOD_CONTROL: i32 = 0;
/// `method` of data frames (events).
pub const METHOD_DATA: i32 = 1;

/// One decoded `pbbp2.Frame`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub seq_id: u64,
    pub log_id: u64,
    pub service: i32,
    pub method: i32,
    pub headers: Vec<(String, String)>,
    pub payload_encoding: Option<String>,
    pub payload_type: Option<String>,
    pub payload: Option<Vec<u8>>,
    pub log_id_new: Option<String>,
}

impl Frame {
    /// A header value.
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// The ping the client sends every `PingInterval`.
    pub fn ping(service: i32) -> Self {
        Self {
            service,
            method: METHOD_CONTROL,
            headers: vec![("type".to_owned(), "ping".to_owned())],
            ..Self::default()
        }
    }
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_varint_field(out: &mut Vec<u8>, field: u64, value: u64) {
    put_varint(out, field << 3);
    put_varint(out, value);
}

fn put_bytes_field(out: &mut Vec<u8>, field: u64, data: &[u8]) {
    put_varint(out, (field << 3) | 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Encode a frame.
pub fn encode(frame: &Frame) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, frame.seq_id);
    put_varint_field(&mut out, 2, frame.log_id);
    // Negative values are sign-extended to 64 bits, like any protobuf `int32`.
    put_varint_field(&mut out, 3, i64::from(frame.service) as u64);
    put_varint_field(&mut out, 4, i64::from(frame.method) as u64);
    for (key, value) in &frame.headers {
        let mut header = Vec::new();
        put_bytes_field(&mut header, 1, key.as_bytes());
        put_bytes_field(&mut header, 2, value.as_bytes());
        put_bytes_field(&mut out, 5, &header);
    }
    if let Some(text) = &frame.payload_encoding {
        put_bytes_field(&mut out, 6, text.as_bytes());
    }
    if let Some(text) = &frame.payload_type {
        put_bytes_field(&mut out, 7, text.as_bytes());
    }
    if let Some(bytes) = &frame.payload {
        put_bytes_field(&mut out, 8, bytes);
    }
    if let Some(text) = &frame.log_id_new {
        put_bytes_field(&mut out, 9, text.as_bytes());
    }
    out
}

fn read_varint(buf: &[u8], pos: usize) -> Result<(u64, usize), String> {
    let mut value = 0u64;
    let mut shift = 0u32;
    let mut at = pos;
    while let Some(&byte) = buf.get(at) {
        at += 1;
        if shift == 63 && byte > 1 {
            return Err("varint exceeds 64 bits".to_owned());
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok((value, at));
        }
        shift += 7;
        if shift > 63 {
            return Err("varint exceeds 10 bytes".to_owned());
        }
    }
    Err("truncated varint".to_owned())
}

fn read_bytes(buf: &[u8], pos: usize) -> Result<(&[u8], usize), String> {
    let (len, start) = read_varint(buf, pos)?;
    let len = usize::try_from(len).map_err(|_| "field exceeds frame bounds".to_owned())?;
    let end = start
        .checked_add(len)
        .filter(|end| *end <= buf.len())
        .ok_or_else(|| "field exceeds frame bounds".to_owned())?;
    Ok((&buf[start..end], end))
}

fn skip(buf: &[u8], pos: usize, wire: u64) -> Result<usize, String> {
    match wire {
        0 => read_varint(buf, pos).map(|(_, next)| next),
        1 | 5 => {
            let next = pos + if wire == 1 { 8 } else { 4 };
            if next > buf.len() {
                Err("truncated fixed field".to_owned())
            } else {
                Ok(next)
            }
        }
        2 => read_bytes(buf, pos).map(|(_, next)| next),
        other => Err(format!("unsupported wire type {other}")),
    }
}

fn utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn decode_header(buf: &[u8]) -> Result<(String, String), String> {
    let (mut key, mut value) = (String::new(), String::new());
    let mut seen = 0u8;
    let mut pos = 0;
    while pos < buf.len() {
        let (tag, next) = read_varint(buf, pos)?;
        let (field, wire) = (tag >> 3, tag & 7);
        if wire == 2 && (field == 1 || field == 2) {
            let (data, after) = read_bytes(buf, next)?;
            pos = after;
            if field == 1 {
                key = utf8(data);
                seen |= 1;
            } else {
                value = utf8(data);
                seen |= 2;
            }
        } else {
            pos = skip(buf, next, wire)?;
        }
    }
    if seen == 3 {
        Ok((key, value))
    } else {
        Err("header is missing its key or value".to_owned())
    }
}

/// Decode a frame; the four required numeric fields must be present.
///
/// # Errors
/// Describes the first malformed part.
pub fn decode(buf: &[u8]) -> Result<Frame, String> {
    let mut frame = Frame::default();
    let mut seen = 0u8;
    let mut pos = 0;
    while pos < buf.len() {
        let (tag, next) = read_varint(buf, pos)?;
        let (field, wire) = (tag >> 3, tag & 7);
        if field == 0 {
            return Err("invalid field 0".to_owned());
        }
        if wire == 0 && (1..=4).contains(&field) {
            let (value, after) = read_varint(buf, next)?;
            pos = after;
            seen |= 1 << (field - 1);
            match field {
                1 => frame.seq_id = value,
                2 => frame.log_id = value,
                // `int32` fields keep their low 32 bits.
                3 => frame.service = value as u32 as i32,
                _ => frame.method = value as u32 as i32,
            }
        } else if wire == 2 && (5..=9).contains(&field) {
            let (data, after) = read_bytes(buf, next)?;
            pos = after;
            match field {
                5 => frame.headers.push(decode_header(data)?),
                6 => frame.payload_encoding = Some(utf8(data)),
                7 => frame.payload_type = Some(utf8(data)),
                8 => frame.payload = Some(data.to_vec()),
                _ => frame.log_id_new = Some(utf8(data)),
            }
        } else {
            pos = skip(buf, next, wire)?;
        }
    }
    if seen == 0b1111 {
        Ok(frame)
    } else {
        Err("frame is missing a required field".to_owned())
    }
}

/// The pieces of one event received so far, and when the first arrived.
type Pending = (Vec<Option<Vec<u8>>>, Instant);

/// Collects the pieces of events the service split into several frames.
#[derive(Debug, Default)]
pub(crate) struct Fragments {
    pending: HashMap<String, Pending>,
}

impl Fragments {
    /// Add one frame's piece (`message_id`, `sum` pieces in all, this is `seq`). Returns the whole
    /// payload once every piece has arrived (immediately when `sum` is 1).
    ///
    /// # Errors
    /// The piece numbers are out of range or disagree with earlier pieces.
    pub(crate) fn add(
        &mut self,
        message_id: &str,
        sum: u64,
        seq: u64,
        piece: Vec<u8>,
        now: Instant,
    ) -> Result<Option<Vec<u8>>, String> {
        if message_id.is_empty() || sum == 0 || sum > MAX_FRAGMENTS || seq >= sum {
            return Err(format!(
                "invalid event fragment metadata (sum {sum}, seq {seq})"
            ));
        }
        if sum == 1 {
            return Ok(Some(piece));
        }
        self.pending
            .retain(|_, (_, at)| now.duration_since(*at) < FRAGMENT_TTL);
        if !self.pending.contains_key(message_id) && self.pending.len() >= MAX_PENDING {
            self.pending.clear();
        }
        let entry = self
            .pending
            .entry(message_id.to_owned())
            .or_insert_with(|| (vec![None; sum as usize], now));
        if entry.0.len() as u64 != sum {
            self.pending.remove(message_id);
            return Err("event fragment count changed".to_owned());
        }
        entry.0[seq as usize] = Some(piece);
        if entry.0.iter().all(Option::is_some) {
            let done = self.pending.remove(message_id);
            let whole = done
                .map(|(pieces, _)| pieces.into_iter().flatten().flatten().collect())
                .unwrap_or_default();
            return Ok(Some(whole));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_frame() -> Frame {
        Frame {
            seq_id: 7,
            log_id: 1 << 40,
            service: 33,
            method: METHOD_DATA,
            headers: vec![
                ("type".to_owned(), "event".to_owned()),
                ("message_id".to_owned(), "m1".to_owned()),
            ],
            payload_encoding: Some("json".to_owned()),
            payload_type: None,
            payload: Some(br#"{"a":1}"#.to_vec()),
            log_id_new: Some("abc".to_owned()),
        }
    }

    #[test]
    fn a_frame_survives_a_round_trip() {
        let frame = one_frame();
        assert_eq!(decode(&encode(&frame)), Ok(frame));
    }

    #[test]
    fn a_ping_decodes_with_zero_ids() {
        let ping = decode(&encode(&Frame::ping(9))).unwrap_or_default();
        assert_eq!((ping.service, ping.method, ping.seq_id), (9, 0, 0));
        assert_eq!(ping.header("type"), Some("ping"));
    }

    #[test]
    fn a_known_wire_vector_decodes() {
        // Frame{seq 1, log 2, service 3, method 1, header type=event}.
        let mut wire = vec![0x08, 1, 0x10, 2, 0x18, 3, 0x20, 1];
        wire.extend_from_slice(&[0x2a, 0x0d, 0x0a, 4, b't', b'y', b'p', b'e', 0x12, 5]);
        wire.extend_from_slice(b"event");
        let frame = decode(&wire).unwrap_or_default();
        assert_eq!(frame.seq_id, 1);
        assert_eq!(frame.log_id, 2);
        assert_eq!(frame.service, 3);
        assert_eq!(frame.method, 1);
        assert_eq!(frame.header("type"), Some("event"));
    }

    #[test]
    fn unknown_fields_are_skipped_and_required_ones_enforced() {
        let mut wire = encode(&one_frame());
        wire.extend_from_slice(&[0x50, 5]); // field 10 varint
        wire.extend_from_slice(&[0x6a, 2, b'h', b'i']); // field 13 bytes
        assert_eq!(decode(&wire), Ok(one_frame()));
        assert!(decode(&[0x08, 1]).is_err(), "missing fields");
    }

    #[test]
    fn hostile_frames_fail_without_panicking() {
        assert!(
            decode(&[0x2a, 0xff, 0xff, 0xff, 0x7f]).is_err(),
            "length past the end"
        );
        assert!(decode(&[0x08]).is_err(), "truncated varint");
        assert!(
            decode(&[
                0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f
            ])
            .is_err()
        );
        assert!(decode(&[0x07]).is_err(), "unsupported wire type");
        assert!(decode(&[0x00, 0x01]).is_err(), "field zero");
        let mut bad_header = vec![0x08, 1, 0x10, 2, 0x18, 3, 0x20, 1];
        bad_header.extend_from_slice(&[0x2a, 2, 0x0a, 0]);
        assert!(decode(&bad_header).is_err(), "header without a value");
    }

    #[test]
    fn fragments_reassemble_in_any_order() {
        let mut parts = Fragments::default();
        let now = Instant::now();
        assert_eq!(parts.add("m", 3, 2, b"c".to_vec(), now), Ok(None));
        assert_eq!(parts.add("m", 3, 0, b"a".to_vec(), now), Ok(None));
        assert_eq!(
            parts.add("m", 3, 1, b"b".to_vec(), now),
            Ok(Some(b"abc".to_vec()))
        );
        assert_eq!(
            parts.add("n", 1, 0, b"x".to_vec(), now),
            Ok(Some(b"x".to_vec()))
        );
    }

    #[test]
    fn bad_fragment_metadata_is_refused() {
        let mut parts = Fragments::default();
        let now = Instant::now();
        assert!(parts.add("m", 0, 0, vec![], now).is_err());
        assert!(parts.add("m", 2, 2, vec![], now).is_err());
        assert!(parts.add("", 2, 0, vec![], now).is_err());
        assert!(parts.add("m", 5000, 0, vec![], now).is_err());
        assert_eq!(parts.add("m", 2, 0, vec![1], now), Ok(None));
        assert!(parts.add("m", 3, 1, vec![1], now).is_err(), "count changed");
    }

    #[test]
    fn stale_fragments_expire() {
        let mut parts = Fragments::default();
        let start = Instant::now();
        assert_eq!(parts.add("m", 2, 0, b"a".to_vec(), start), Ok(None));
        let later = start + FRAGMENT_TTL + Duration::from_secs(1);
        assert_eq!(
            parts.add("m", 2, 1, b"b".to_vec(), later),
            Ok(None),
            "the first piece expired"
        );
    }
}
