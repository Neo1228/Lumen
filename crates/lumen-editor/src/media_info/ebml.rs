//! Matroska and WebM metadata.

use super::{MediaInfo, MediaKind};
use lumen_common::text::find_bytes;

fn ebml_vint(bytes: &[u8], at: usize, keep_marker: bool) -> Option<(u64, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 || at + length > bytes.len() {
        return None;
    }
    let mut value = if keep_marker {
        u64::from(first)
    } else {
        u64::from(first & (0xFF >> length))
    };
    for index in 1..length {
        value = (value << 8) | u64::from(bytes[at + index]);
    }
    Some((value, length))
}

#[allow(
    clippy::too_many_lines,
    reason = "one compact EBML walk for Info, Tracks and Tags"
)]
struct EbmlCtx {
    timecode_scale: u64,
    duration: Option<f64>,
    title: Option<String>,
    kind: Option<MediaKind>,
    width: Option<u32>,
    height: Option<u32>,
    rate_hz: Option<u32>,
    channels: Option<u8>,
}

fn walk_element(data: &[u8], at: &mut usize, end: usize, depth: usize, ctx: &mut EbmlCtx) {
    if depth > 6 {
        return;
    }
    while *at + 2 <= end {
        let Some((id, id_len)) = ebml_vint(data, *at, true) else {
            return;
        };
        let Some((size, size_len)) = ebml_vint(data, *at + id_len, false) else {
            return;
        };
        let body = *at + id_len + size_len;
        let unknown = size == (1u64 << (7 * size_len)) - 1;
        let body_end = if unknown {
            end
        } else {
            (body + size as usize).min(end)
        };
        if body > end {
            return;
        }
        match id {
            0x1853_8067 => {
                // Segment: descend into its children and leave the scan there.
                *at = body;
                walk_element(data, at, body_end, depth + 1, ctx);
                return;
            }
            0x1549_A966 => read_segment_info(data, body, body_end, ctx),
            0x1654_AE6B => read_tracks(data, body, body_end, ctx),
            0x1254_C367 => {
                // Tags element: find a simple Title tag anywhere inside.
                if let Some(pos) = find_bytes(&data[body..body_end], b"TITLE")
                    && let Some(raw) = data.get(body + pos..body_end)
                    && raw.len() >= 10
                {
                    let text: String = raw[8..]
                        .iter()
                        .take_while(|b| **b != 0)
                        .filter(|b| b.is_ascii_graphic() || **b == b' ')
                        .map(|b| char::from(*b))
                        .collect();
                    if !text.is_empty() && ctx.title.is_none() {
                        ctx.title = Some(text);
                    }
                }
            }
            _ => {}
        }
        if body_end <= *at {
            return;
        }
        *at = body_end;
    }
}

/// The Info element: time scale, duration and title.
fn read_segment_info(data: &[u8], body: usize, body_end: usize, ctx: &mut EbmlCtx) {
    let mut inner = body;
    while inner + 2 <= body_end {
        let Some((child_id, child_len)) = ebml_vint(data, inner, true) else {
            break;
        };
        let Some((child_size, child_size_len)) = ebml_vint(data, inner + child_len, false) else {
            break;
        };
        let child_body = inner + child_len + child_size_len;
        let child_end = (child_body + child_size as usize).min(body_end);
        if child_body > body_end {
            break;
        }
        match child_id {
            0x2AD7B1 => {
                if let Some(scale) = ebml_uint(&data[child_body..child_end]) {
                    ctx.timecode_scale = scale;
                }
            }
            0x4489 => {
                if let Some(value) = ebml_float(&data[child_body..child_end]) {
                    ctx.duration = Some(value);
                }
            }
            0x7BA9 => {
                ctx.title = Some(
                    String::from_utf8_lossy(&data[child_body..child_end])
                        .trim_matches('\0')
                        .to_owned(),
                );
            }
            _ => {}
        }
        inner = child_end;
    }
}

/// The Tracks element: kind, size and audio format.
fn read_tracks(data: &[u8], body: usize, body_end: usize, ctx: &mut EbmlCtx) {
    let mut inner = body;
    while inner + 2 <= body_end {
        let Some((child_id, child_len)) = ebml_vint(data, inner, true) else {
            break;
        };
        let Some((child_size, child_size_len)) = ebml_vint(data, inner + child_len, false) else {
            break;
        };
        let child_body = inner + child_len + child_size_len;
        let child_end = (child_body + child_size as usize).min(body_end);
        if child_body > body_end {
            break;
        }
        if child_id == 0xAE {
            read_track_entry(data, child_body, child_end, ctx);
        }
        inner = child_end;
    }
}

fn read_track_entry(data: &[u8], child_body: usize, child_end: usize, ctx: &mut EbmlCtx) {
    let mut track_at = child_body;
    while track_at + 2 <= child_end {
        let Some((tid, tl)) = ebml_vint(data, track_at, true) else {
            break;
        };
        let Some((tsize, tsl)) = ebml_vint(data, track_at + tl, false) else {
            break;
        };
        let tb = track_at + tl + tsl;
        let te = (tb + tsize as usize).min(child_end);
        if tb > child_end {
            break;
        }
        match tid {
            0x83 => {
                if ebml_uint(&data[tb..te]) == Some(1) {
                    ctx.kind = Some(MediaKind::Video);
                } else if ebml_uint(&data[tb..te]) == Some(2) {
                    ctx.kind = Some(MediaKind::Audio);
                }
            }
            0xE0 => {
                let mut va = tb;
                while va + 2 <= te {
                    let Some((vid, vl)) = ebml_vint(data, va, true) else {
                        break;
                    };
                    let Some((vsize, vsl)) = ebml_vint(data, va + vl, false) else {
                        break;
                    };
                    let vb = va + vl + vsl;
                    let ve = (vb + vsize as usize).min(te);
                    match vid {
                        0xB0 => ctx.width = ebml_uint(&data[vb..ve]).map(|v| v as u32),
                        0xBA => ctx.height = ebml_uint(&data[vb..ve]).map(|v| v as u32),
                        _ => {}
                    }
                    va = ve;
                }
            }
            0xE1 => {
                let mut aa = tb;
                while aa + 2 <= te {
                    let Some((aid, al)) = ebml_vint(data, aa, true) else {
                        break;
                    };
                    let Some((asize, asl)) = ebml_vint(data, aa + al, false) else {
                        break;
                    };
                    let ab = aa + al + asl;
                    let ae = (ab + asize as usize).min(te);
                    match aid {
                        0xB5 => ctx.rate_hz = ebml_float(&data[ab..ae]).map(|v| v.round() as u32),
                        0x9F => ctx.channels = ebml_uint(&data[ab..ae]).map(|v| v as u8),
                        _ => {}
                    }
                    aa = ae;
                }
            }
            _ => {}
        }
        track_at = te;
    }
}

pub(super) fn ebml(bytes: &[u8]) -> Option<MediaInfo> {
    if !bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return None;
    }
    let mut info = MediaInfo {
        format: if find_bytes(bytes, b"webm").is_some() {
            "WebM".into()
        } else {
            "Matroska".into()
        },
        ..MediaInfo::default()
    };

    let mut ctx = EbmlCtx {
        timecode_scale: 1_000_000,
        duration: None,
        title: None,
        kind: None,
        width: None,
        height: None,
        rate_hz: None,
        channels: None,
    };
    // Skip the EBML header element and descend into Segment children.
    let (header_size, header_len) = ebml_vint(bytes, 4, false)?;
    let mut at = 4 + header_len + usize::try_from(header_size).ok()?;
    walk_element(bytes, &mut at, bytes.len(), 0, &mut ctx);
    info.kind = ctx.kind.or(Some(MediaKind::Audio));
    info.width = ctx.width;
    info.height = ctx.height;
    info.rate_hz = ctx.rate_hz;
    info.channels = ctx.channels;
    info.title = ctx.title;
    info.duration_ms = ctx.duration.map(|ticks| {
        let scale = ctx.timecode_scale.max(1) as f64;
        (ticks * scale / 1_000_000.0).round() as u64
    });
    Some(info)
}

fn ebml_uint(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut value = 0u64;
    for byte in bytes {
        value = (value << 8) | u64::from(*byte);
    }
    Some(value)
}

fn ebml_float(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        4 => Some(f64::from(f32::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ]))),
        8 => Some(f64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])),
        _ => None,
    }
}
