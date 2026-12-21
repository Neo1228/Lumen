//! Std-only encoders shared by the browser (RFC 6455 handshake) and forge
//! (HTTP Basic auth, query strings) clients.

use crate::error::IntegrationsError;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard padded base64.
pub(crate) fn base64_encode(data: &[u8]) -> String {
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

fn base64_value(byte: u8) -> Result<u8, IntegrationsError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        other => Err(format!("invalid base64 character {:?}", other as char).into()),
    }
}

/// Strict padded base64 decode; ASCII whitespace is ignored.
pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>, IntegrationsError> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !cleaned.len().is_multiple_of(4) {
        return Err(format!(
            "invalid base64 length {} (must be a multiple of 4)",
            cleaned.len()
        )
        .into());
    }
    let quads = cleaned.len() / 4;
    let mut out = Vec::with_capacity(quads * 3);
    for (index, quad) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let pad = quad.iter().rev().take_while(|&&byte| byte == b'=').count();
        if pad > 2 || (pad > 0 && index + 1 != quads) {
            return Err("invalid base64 padding".to_owned().into());
        }
        let mut bits = 0u32;
        for &byte in &quad[..4 - pad] {
            bits = bits << 6 | u32::from(base64_value(byte)?);
        }
        bits <<= 6 * pad;
        out.extend_from_slice(&bits.to_be_bytes()[1..4 - pad]);
    }
    Ok(out)
}

/// SHA-1 digest (RFC 3174); only used for the WebSocket accept key.
pub(crate) fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&(data.len() as u64).wrapping_mul(8).to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (slot, word) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc_u32),
                _ => (b ^ c ^ d, 0xca62_c1d6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        for (state, word) in h.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(word);
        }
    }
    let mut out = [0u8; 20];
    for (dst, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *dst = word.to_be_bytes();
    }
    out
}

/// OS-seeded random bytes without `/dev/urandom` (so also on Windows): every
/// `RandomState` carries fresh per-process random SipHash keys.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    for chunk in out.chunks_mut(8) {
        let word = RandomState::new().build_hasher().finish().to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
    out
}

/// RFC 3986 percent-encoding of everything but unreserved characters.
pub(crate) fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_known_vectors_and_roundtrip_for_every_tail_length() -> Result<(), String> {
        for (raw, encoded) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"Man", "TWFu"),
            (b"Ma", "TWE="),
            (b"M", "TQ=="),
            (b"dev@host.invalid:tok", "ZGV2QGhvc3QuaW52YWxpZDp0b2s="),
        ] {
            assert_eq!(base64_encode(raw), encoded);
            assert_eq!(base64_decode(encoded)?, raw);
        }
        let all: Vec<u8> = (0..=255u8).collect();
        for len in 0..all.len() {
            assert_eq!(base64_decode(&base64_encode(&all[..len]))?, &all[..len]);
        }
        assert_eq!(base64_decode("TW\nFu \r\n")?, b"Man");
        Ok(())
    }

    #[test]
    fn base64_decode_rejects_bad_length_characters_and_padding() {
        for bad in [
            "abc", "!!!!", "TQ=A", "=AAA", "A=AA", "====", "TQ==TQ==", "TWE=TWFu", "A===",
        ] {
            assert!(base64_decode(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn sha1_matches_rfc_vectors_including_block_boundaries() {
        let hex = |data: &[u8]| lumen_core::hash::hex_encode(&sha1(data));
        assert_eq!(hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // 55 / 56 / 64 bytes straddle the padding-length boundary.
        assert_eq!(hex(&[b'a'; 55]), "c1c8bbdc22796e28c0e15163d20899b65621d65a");
        assert_eq!(hex(&[b'a'; 56]), "c2db330f6083854c99d4b5bfb6e8f29f201be699");
        assert_eq!(hex(&[b'a'; 64]), "0098ba824b5c16427bd7a1122a5a442a25ec644d");
    }

    #[test]
    fn random_bytes_fill_every_byte_and_differ_between_calls() {
        let a = random_bytes::<16>();
        let b = random_bytes::<16>();
        assert_ne!(a, b);
        assert_ne!(random_bytes::<13>()[8..], [0u8; 5]);
        assert_eq!(random_bytes::<0>(), [0u8; 0]);
    }

    #[test]
    fn percent_encode_escapes_reserved_characters() {
        assert_eq!(
            percent_encode("project = X AND text ~ \"a&b\""),
            "project%20%3D%20X%20AND%20text%20~%20%22a%26b%22"
        );
        assert_eq!(percent_encode("AZaz09-_.~"), "AZaz09-_.~");
        assert_eq!(percent_encode("한"), "%ED%95%9C");
    }
}
