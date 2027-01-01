//! What a PDF would unpack to, measured before the library unpacks it.
//!
//! `hayro` inflates a stream into memory without a bound, and no thread can be given a memory
//! limit of its own. So every deflated stream is inflated here first, against a budget, and the
//! declared size of every picture is read from its dictionary.

use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};

use crate::Error;

/// Bytes one stream, and all streams together, may unpack to.
const MAX_STREAM: u64 = 128 * 1024 * 1024;
const MAX_ALL: u64 = 512 * 1024 * 1024;
/// Pixels one picture may declare.
const MAX_PICTURE_PIXELS: u64 = 48_000_000;
/// A filter chain that deflates the same data again is followed this far.
const MAX_LAYERS: usize = 3;
/// How far back from `stream` its dictionary is looked for.
const DICTIONARY: usize = 4096;

pub(crate) fn check(data: &[u8]) -> Result<(), Error> {
    let mut total = 0_u64;
    let mut at = 0;
    while let Some(found) = find(data, at, b"stream") {
        at = found + 6;
        // `endstream` and words that merely contain the keyword.
        if data
            .get(..found)
            .is_some_and(|before| before.ends_with(b"end"))
        {
            continue;
        }
        let start = match data.get(at..) {
            Some([b'\r', b'\n', ..]) => at + 2,
            Some([b'\n' | b'\r', ..]) => at + 1,
            _ => continue,
        };
        let dictionary = dictionary_before(data, found);
        picture_fits(dictionary)?;
        let end = find(data, start, b"endstream").unwrap_or(data.len());
        let body = data.get(start..end).unwrap_or_default();
        let deflated = contains(dictionary, b"FlateDecode") || contains(dictionary, b"/Fl");
        unpack(body, deflated, 0, &mut total)?;
        at = end;
    }
    Ok(())
}

fn unpack(body: &[u8], deflated: bool, layer: usize, total: &mut u64) -> Result<(), Error> {
    let zlib = matches!(body, [first, second, ..]
        if first & 0x0f == 8 && (u16::from(*first) << 8 | u16::from(*second)) % 31 == 0);
    let mut out = Vec::new();
    // A damaged stream ends in an error after whatever it gave; that much counts.
    if zlib {
        let _ = ZlibDecoder::new(body)
            .take(MAX_STREAM + 1)
            .read_to_end(&mut out);
    } else if deflated {
        let _ = DeflateDecoder::new(body)
            .take(MAX_STREAM + 1)
            .read_to_end(&mut out);
    } else {
        return Ok(());
    }
    let size = out.len() as u64;
    *total = total.saturating_add(size);
    if size > MAX_STREAM || *total > MAX_ALL {
        return Err(Error::TooLarge);
    }
    if layer + 1 < MAX_LAYERS && !out.is_empty() {
        unpack(&out, false, layer + 1, total)?;
    }
    Ok(())
}

fn dictionary_before(data: &[u8], at: usize) -> &[u8] {
    let window = data
        .get(at.saturating_sub(DICTIONARY)..at)
        .unwrap_or_default();
    let from = window
        .windows(4)
        .rposition(|w| w == b" obj" || w == b"\nobj")
        .unwrap_or(0);
    window.get(from..).unwrap_or_default()
}

fn picture_fits(dictionary: &[u8]) -> Result<(), Error> {
    let (Some(width), Some(height)) = (
        number_after(dictionary, b"/Width"),
        number_after(dictionary, b"/Height"),
    ) else {
        return Ok(());
    };
    if width.saturating_mul(height) > MAX_PICTURE_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok(())
}

/// The number written after `key`.
fn number_after(text: &[u8], key: &[u8]) -> Option<u64> {
    let rest = text.get(find(text, 0, key)? + key.len()..)?;
    let digits: Vec<u8> = rest
        .iter()
        .skip_while(|b| b.is_ascii_whitespace())
        .take_while(|b| b.is_ascii_digit())
        .copied()
        .collect();
    if digits.is_empty() {
        return None;
    }
    Some(
        std::str::from_utf8(&digits)
            .ok()?
            .parse()
            .unwrap_or(u64::MAX),
    )
}

fn find(data: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    data.get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}

fn contains(data: &[u8], needle: &[u8]) -> bool {
    find(data, 0, needle).is_some()
}
