//! TZif reader (RFC 8536): version 1 data, or the 64-bit block of version 2+ with its POSIX footer.

use super::posix::PosixZone;

const MAGIC: &[u8; 4] = b"TZif";
const HEADER_LEN: usize = 44;
const MAX_COUNT: usize = 1 << 16;

/// Local time type: seconds east of UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LocalType {
    pub(super) offset: i32,
    /// Daylight saving time (`tm_isdst`).
    #[cfg(any(windows, test))]
    pub(super) daylight: bool,
}

#[derive(Debug)]
pub(super) struct Parsed {
    /// Ascending UTC instants of the explicit transitions.
    pub(super) transitions: Vec<i64>,
    /// `types[kinds[i]]` is in force from `transitions[i]`.
    pub(super) kinds: Vec<u8>,
    pub(super) types: Vec<LocalType>,
    pub(super) footer: Option<PosixZone>,
}

struct Header {
    version: u8,
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

fn be32(bytes: &[u8], at: usize) -> Result<usize, String> {
    bytes
        .get(at..at + 4)
        .and_then(|raw| <[u8; 4]>::try_from(raw).ok())
        .map(|raw| u32::from_be_bytes(raw) as usize)
        .ok_or_else(|| "truncated TZif header".to_string())
}

fn header(bytes: &[u8]) -> Result<Header, String> {
    if bytes.len() < HEADER_LEN || &bytes[..4] != MAGIC {
        return Err("not a TZif file".to_string());
    }
    let header = Header {
        version: bytes[4],
        isutcnt: be32(bytes, 20)?,
        isstdcnt: be32(bytes, 24)?,
        leapcnt: be32(bytes, 28)?,
        timecnt: be32(bytes, 32)?,
        typecnt: be32(bytes, 36)?,
        charcnt: be32(bytes, 40)?,
    };
    if [
        header.timecnt,
        header.typecnt,
        header.leapcnt,
        header.charcnt,
    ]
    .iter()
    .any(|count| *count > MAX_COUNT)
        || header.typecnt == 0
    {
        return Err("implausible TZif counts".to_string());
    }
    Ok(header)
}

impl Header {
    fn body_len(&self, time_size: usize) -> usize {
        self.timecnt * time_size
            + self.timecnt
            + self.typecnt * 6
            + self.charcnt
            + self.leapcnt * (time_size + 4)
            + self.isstdcnt
            + self.isutcnt
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    let first = header(bytes)?;
    let (head, time_size, body_start) = if first.version >= b'2' {
        let second_at = HEADER_LEN + first.body_len(4);
        let rest = bytes
            .get(second_at..)
            .ok_or("truncated TZif version 2 header")?;
        (header(rest)?, 8, second_at + HEADER_LEN)
    } else {
        (first, 4, HEADER_LEN)
    };
    let body = bytes
        .get(body_start..body_start + head.body_len(time_size))
        .ok_or("truncated TZif data block")?;
    let times_end = head.timecnt * time_size;
    let kinds_end = times_end + head.timecnt;
    let types_end = kinds_end + head.typecnt * 6;
    let transitions: Vec<i64> = body[..times_end]
        .chunks_exact(time_size)
        .map(|raw| match <[u8; 8]>::try_from(raw) {
            Ok(wide) => i64::from_be_bytes(wide),
            Err(_) => i64::from(i32::from_be_bytes(
                <[u8; 4]>::try_from(raw).unwrap_or([0; 4]),
            )),
        })
        .collect();
    if transitions.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("TZif transitions are not ascending".to_string());
    }
    let kinds = body[times_end..kinds_end].to_vec();
    let types: Vec<LocalType> = body[kinds_end..types_end]
        .as_chunks::<6>()
        .0
        .iter()
        .map(|raw| LocalType {
            offset: i32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]),
            #[cfg(any(windows, test))]
            daylight: raw[4] != 0,
        })
        .collect();
    if kinds.iter().any(|kind| usize::from(*kind) >= types.len()) {
        return Err("TZif transition names a missing local time type".to_string());
    }
    let footer = if head.version >= b'2' {
        let tail = &bytes[body_start + head.body_len(time_size)..];
        match tail {
            [b'\n', rest @ ..] => {
                let end = rest.iter().position(|byte| *byte == b'\n');
                let text = end.map_or(rest, |end| &rest[..end]);
                let text =
                    std::str::from_utf8(text).map_err(|_invalid| "TZif footer is not UTF-8")?;
                (!text.is_empty())
                    .then(|| PosixZone::parse(text))
                    .transpose()?
            }
            _ => None,
        }
    } else {
        None
    };
    Ok(Parsed {
        transitions,
        kinds,
        types,
        footer,
    })
}

/// A minimal v2 TZif image, for tests of the reader and of zones that must not depend on the host.
#[cfg(test)]
pub(super) fn build_v2(transitions: &[(i64, i32)], initial: i32, footer: &str) -> Vec<u8> {
    let mut types = vec![initial];
    let mut kinds = Vec::new();
    for (_, offset) in transitions {
        let index = types
            .iter()
            .position(|known| known == offset)
            .unwrap_or_else(|| {
                types.push(*offset);
                types.len() - 1
            });
        kinds.push(index as u8);
    }
    let chars = b"X\0";
    let mut out = Vec::new();
    for (version, time_size) in [(b'2', 4_usize), (b'2', 8)] {
        out.extend_from_slice(b"TZif");
        out.push(version);
        out.extend_from_slice(&[0; 15]);
        for count in [0, 0, 0, transitions.len(), types.len(), chars.len()] {
            out.extend_from_slice(&(count as u32).to_be_bytes());
        }
        for (at, _) in transitions {
            if time_size == 8 {
                out.extend_from_slice(&at.to_be_bytes());
            } else {
                out.extend_from_slice(&(*at as i32).to_be_bytes());
            }
        }
        out.extend_from_slice(&kinds);
        for offset in &types {
            out.extend_from_slice(&offset.to_be_bytes());
            out.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(chars);
    }
    out.push(b'\n');
    out.extend_from_slice(footer.as_bytes());
    out.push(b'\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_64_bit_block_and_the_footer() {
        let image = build_v2(&[(1_000, 3_600), (2_000, 7_200)], -1_800, "UTC0");
        let parsed = parse(&image);
        let Ok(parsed) = parsed else {
            panic!("parse failed: {parsed:?}");
        };
        assert_eq!(parsed.transitions, vec![1_000, 2_000]);
        assert_eq!(
            parsed.types.iter().map(|ty| ty.offset).collect::<Vec<_>>(),
            vec![-1_800, 3_600, 7_200]
        );
        assert_eq!(parsed.kinds, vec![1, 2]);
        assert_eq!(parsed.footer.map(|zone| zone.std_offset), Some(0));
    }

    #[test]
    fn malformed_images_are_errors_not_panics() {
        let image = build_v2(&[(1_000, 3_600)], 0, "UTC0");
        for cut in 0..image.len() {
            // Every truncation either parses (cut inside the footer) or reports an error.
            let _ = parse(&image[..cut]);
        }
        assert!(parse(b"").is_err());
        assert!(parse(b"TZxf0000000000000000000000000000000000000000000000").is_err());
        let mut bad_kind = image.clone();
        let kind_at = HEADER_LEN + (4 + 1 + 2 * 6 + 2) + HEADER_LEN + 8;
        bad_kind[kind_at] = 9;
        assert!(parse(&bad_kind).is_err());
        let mut backwards = build_v2(&[(2_000, 3_600), (1_000, 7_200)], 0, "");
        assert!(parse(&backwards).is_err());
        backwards.clear();
        assert!(parse(&backwards).is_err());
    }

    #[test]
    fn randomized_images_and_footers_never_panic() {
        let mut state = 0x0123_4567_89ab_cdef_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        let base = build_v2(
            &[(1_000, 3_600), (2_000, 7_200)],
            -1_800,
            "EST5EDT,M3.2.0,M11.1.0",
        );
        for _ in 0..1_500 {
            let len = (next() % 96) as usize;
            let raw: Vec<u8> = (0..len).map(|_| (next() & 0xff) as u8).collect();
            let _ = parse(&raw);
            let mut mutated = base.clone();
            if !mutated.is_empty() {
                let flips = 1 + (next() as usize) % 8;
                for _ in 0..flips {
                    let at = (next() as usize) % mutated.len();
                    mutated[at] = (next() & 0xff) as u8;
                }
                let cut = (next() as usize) % (mutated.len() + 1);
                mutated.truncate(cut.max(1));
            }
            let _ = parse(&mutated);
            let posix: String = (0..(next() % 40))
                .map(|_| {
                    let alphabet = b"EST<>+-0123456789:,;./MJ";
                    alphabet[(next() as usize) % alphabet.len()] as char
                })
                .collect();
            let _ = PosixZone::parse(&posix);
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "TZif parser took {:?}",
            started.elapsed()
        );
    }
}
