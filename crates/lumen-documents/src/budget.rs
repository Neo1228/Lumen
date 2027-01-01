//! What a PDF would unpack to, looked over before the library unpacks it.
//!
//! This gives ordinary oversized files a clear message early. It reads the file as text and can
//! be led astray, so it is no protection: the limits of the helper process are. It therefore
//! also stops after [`MAX_STREAMS`] and lets the rest pass.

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
/// Streams looked at.
const MAX_STREAMS: usize = 20_000;
/// Numbers kept in an object of their own that are looked up.
const MAX_LOOKUPS: usize = 64;
/// What the width and the height of a picture are called: in full, short, and for fax data.
const WIDTHS: [&[u8]; 3] = [b"/Width", b"/W", b"/Columns"];
const HEIGHTS: [&[u8]; 3] = [b"/Height", b"/H", b"/Rows"];

pub(crate) fn check(data: &[u8]) -> Result<(), Error> {
    let mut total = 0_u64;
    let mut at = 0;
    let (mut streams, mut lookups) = (0, 0);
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
        streams += 1;
        if streams > MAX_STREAMS {
            break;
        }
        let dictionary = dictionary_before(data, found);
        picture_fits(data, dictionary, &mut lookups)?;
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

fn picture_fits(data: &[u8], dictionary: &[u8], lookups: &mut usize) -> Result<(), Error> {
    // Under several names the largest counts: which one the library takes depends on the filter.
    let mut largest = |keys: [&[u8]; 3]| {
        let numbers = keys.map(|key| number_after(data, dictionary, key, lookups));
        numbers.into_iter().flatten().max()
    };
    let (Some(width), Some(height)) = (largest(WIDTHS), largest(HEIGHTS)) else {
        return Ok(());
    };
    if width.saturating_mul(height) > MAX_PICTURE_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok(())
}

/// The number that `key` has, also when `9 0 R` says that it is in object 9.
fn number_after(data: &[u8], dictionary: &[u8], key: &[u8], lookups: &mut usize) -> Option<u64> {
    let (number, rest) = number(after_key(dictionary, key)?)?;
    let Some((generation, rest)) = self::number(rest) else {
        return Some(number);
    };
    if !rest.trim_ascii_start().starts_with(b"R") {
        return Some(number);
    }
    *lookups += 1;
    if *lookups > MAX_LOOKUPS {
        return None;
    }
    let object = format!("\n{number} {generation} obj");
    let at = find(data, 0, object.as_bytes())? + object.len();
    Some(self::number(data.get(at..)?)?.0)
}

/// What follows `key`, which a longer name does not count as.
fn after_key<'a>(text: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut from = 0;
    loop {
        from = find(text, from, key)? + key.len();
        let rest = text.get(from..)?;
        if rest.first().is_some_and(u8::is_ascii_whitespace) {
            return Some(rest);
        }
    }
}

/// The number at the start of `text`, and the rest. One too large to hold is the largest.
fn number(text: &[u8]) -> Option<(u64, &[u8])> {
    let text = text.trim_ascii_start();
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, rest) = text.split_at_checked(digits)?;
    if digits.is_empty() {
        return None;
    }
    let number = std::str::from_utf8(digits).ok()?.parse();
    Some((number.unwrap_or(u64::MAX), rest))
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
