use super::fixtures::{FIXTURES, Fixture};
use super::{Error, decode};
use crate::image_decode::{checked_dimensions, decode_image};

fn bytes(fixture: &Fixture) -> Vec<u8> {
    (0..fixture.hex.len() / 2)
        .map(|at| u8::from_str_radix(&fixture.hex[at * 2..at * 2 + 2], 16).unwrap_or(0))
        .collect()
}

fn fixture(name: &str) -> Vec<u8> {
    FIXTURES
        .iter()
        .find(|fixture| fixture.name == name)
        .map(bytes)
        .unwrap_or_default()
}

fn fnv(data: &[u8]) -> u64 {
    data.iter().fold(0xCBF2_9CE4_8422_2325u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

fn chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = chunks.concat();
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32 + 4).to_le_bytes());
    out.extend(b"WEBP");
    out.extend(body);
    out
}

fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut payload = vec![flags, 0, 0, 0];
    payload.extend(&(width - 1).to_le_bytes()[..3]);
    payload.extend(&(height - 1).to_le_bytes()[..3]);
    chunk(b"VP8X", &payload)
}

/// The first chunk of a fixture file (header and payload).
fn first_chunk(file: &[u8]) -> Vec<u8> {
    let size = u32::from_le_bytes([file[16], file[17], file[18], file[19]]) as usize;
    file[12..20 + size + (size & 1)].to_vec()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

#[test]
fn every_fixture_decodes_to_the_reference_pixels() {
    for fixture in FIXTURES {
        let image = decode(&bytes(fixture)).unwrap_or_else(|e| panic!("{}: {e}", fixture.name));
        assert_eq!(
            (image.width, image.height),
            (fixture.width, fixture.height),
            "{}",
            fixture.name
        );
        assert_eq!(
            image.rgba.len(),
            (fixture.width * fixture.height * 4) as usize
        );
        assert_eq!(
            fnv(&image.rgba),
            fixture.hash,
            "{} pixels differ",
            fixture.name
        );
        let routed = decode_image(&bytes(fixture))
            .expect("routed")
            .expect("some");
        assert_eq!(
            routed, image,
            "{} through the shared dispatch",
            fixture.name
        );
    }
}

#[test]
fn transparency_follows_each_alpha_path() {
    for name in [
        "lossless_alpha",
        "lossy_alpha_lossless_filtered",
        "lossy_alpha_raw",
    ] {
        let image = decode(&fixture(name)).expect(name);
        let alphas: Vec<u8> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .collect();
        assert!(alphas.contains(&0), "{name} has fully transparent pixels");
        assert!(
            alphas.iter().any(|a| (1..255).contains(a)),
            "{name} has partial alpha"
        );
    }
    let flat = decode(&fixture("lossy")).expect("lossy");
    assert!(flat.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    let two_colours = decode(&fixture("lossless_palette2")).expect("palette");
    assert_eq!(&two_colours.rgba[..4], &[255, 255, 255, 255]);
    let inside = (4 * two_colours.width as usize + 5) * 4;
    assert_eq!(&two_colours.rgba[inside..inside + 4], &[0, 0, 0, 255]);
}

#[test]
fn animation_shows_its_first_frame_on_a_transparent_canvas() {
    let image = decode(&fixture("animation_first_frame")).expect("animation");
    assert_eq!((image.width, image.height), (29, 21));
    assert_eq!(
        &image.rgba[..4],
        &[0, 0, 0, 0],
        "outside the frame stays transparent"
    );
    let still = decode(&fixture("lossless_alpha")).expect("frame");
    let at = |x: usize, y: usize| (y * image.width as usize + x) * 4;
    let still_at = |x: usize, y: usize| (y * still.width as usize + x) * 4;
    for (x, y) in [(0, 0), (8, 5), (16, 10)] {
        assert_eq!(
            image.rgba[at(2 + x, 4 + y)..at(2 + x, 4 + y) + 4],
            still.rgba[still_at(x, y)..still_at(x, y) + 4],
            "frame pixel ({x}, {y}) sits at the frame offset"
        );
    }
    // Compositing onto the transparent canvas keeps every visible pixel and clears the colour
    // under fully transparent ones.
    for y in 0..11 {
        for x in 0..17 {
            let from = &still.rgba[still_at(x, y)..still_at(x, y) + 4];
            let to = &image.rgba[at(2 + x, 4 + y)..at(2 + x, 4 + y) + 4];
            if from[3] == 0 {
                assert_eq!(to, [0, 0, 0, 0], "transparent pixel ({x}, {y})");
            } else {
                assert_eq!(to, from, "pixel ({x}, {y})");
            }
        }
    }
}

#[test]
fn container_variants_and_oddities() {
    let palette = fixture("lossless_palette4");
    let vp8l = first_chunk(&palette);
    let plain = decode(&palette).expect("simple lossless file");
    // Extended header, unknown chunks around the image data, odd-sized padding.
    let extended = riff(&[
        vp8x(0, plain.width, plain.height),
        chunk(b"ICCP", b"profile"),
        chunk(b"EXIF", b"x"),
        vp8l.clone(),
        chunk(b"XMP ", b"tail"),
    ]);
    assert_eq!(decode(&extended).expect("extended"), plain);
    // A canvas that disagrees with the bitstream is rejected.
    let wrong = riff(&[vp8x(0, plain.width + 1, plain.height), vp8l.clone()]);
    assert!(matches!(decode(&wrong), Err(Error::Malformed(_))));
    // No image data at all.
    assert!(decode(&riff(&[vp8x(0, 4, 4), chunk(b"EXIF", b"meta")])).is_err());
    // A RIFF size shorter than the file ignores trailing bytes; a longer one is cut to the input.
    let mut short = palette.clone();
    short[4..8].copy_from_slice(&(palette.len() as u32 - 8).to_le_bytes());
    short.extend(b"trailing bytes");
    assert_eq!(decode(&short).expect("trailing"), plain);
    let mut long = palette[..palette.len() - 4].to_vec();
    long[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(
        decode(&long).is_err(),
        "truncated image data is an error, not a panic"
    );
    // Not WebP at all.
    assert!(decode(b"RIFF\0\0\0\0WAVEfmt ").is_err());
    assert!(decode(b"").is_err());
    assert!(decode(b"RIFF").is_err());
}

#[test]
fn hostile_headers_are_rejected_before_allocating() {
    // VP8L declaring 16384 x 16384.
    let mut lossless = vec![0x2F];
    lossless.extend(0x0FFF_FFFFu32.to_le_bytes());
    lossless.extend([0; 16]);
    assert_eq!(
        decode(&riff(&[chunk(b"VP8L", &lossless)])).unwrap_err(),
        Error::Dimensions
    );
    // VP8L with a non-zero version.
    let mut versioned = lossless.clone();
    versioned[4] |= 0xE0;
    versioned[1..4].copy_from_slice(&[7, 0, 0]);
    assert!(decode(&riff(&[chunk(b"VP8L", &versioned)])).is_err());
    // VP8 key frame declaring 16383 x 16383.
    let mut lossy = vec![0x10, 0x00, 0x00, 0x9D, 0x01, 0x2A, 0xFF, 0x3F, 0xFF, 0x3F];
    lossy.extend([0; 16]);
    assert_eq!(
        decode(&riff(&[chunk(b"VP8 ", &lossy)])).unwrap_err(),
        Error::Dimensions
    );
    // Inter frame, wrong start code, hidden frame.
    let mut inter = lossy.clone();
    inter[0] |= 1;
    assert!(matches!(
        decode(&riff(&[chunk(b"VP8 ", &inter)])),
        Err(Error::Unsupported(_))
    ));
    let mut start = lossy.clone();
    start[3] = 0;
    assert!(matches!(
        decode(&riff(&[chunk(b"VP8 ", &start)])),
        Err(Error::Malformed(_))
    ));
    // Canvas of 2^24 x 2^24.
    assert_eq!(
        decode(&riff(&[vp8x(0, 1 << 24, 1 << 24)])).unwrap_err(),
        Error::Dimensions
    );
    // A frame outside the canvas, and a frame chunk cut short.
    let frame = |x: u32, width: u32, tail: &[u8]| {
        let mut payload = Vec::new();
        payload.extend(&(x / 2).to_le_bytes()[..3]);
        payload.extend([0; 3]);
        payload.extend(&(width - 1).to_le_bytes()[..3]);
        payload.extend([0; 3]);
        payload.extend([10, 0, 0, 0]);
        payload.extend(tail);
        riff(&[vp8x(2, 8, 8), chunk(b"ANMF", &payload)])
    };
    assert!(matches!(
        decode(&frame(6, 4, &[])),
        Err(Error::Malformed(_))
    ));
    assert!(decode(&frame(0, 4, &[])).is_err());
    assert!(matches!(checked_dimensions(0, 5), Err(Error::Dimensions)));
}

#[test]
fn small_inputs_with_large_headers_stop_at_the_data() {
    // 4096 x 4096 lossless header followed by almost nothing: truncation, not a 64 MiB decode.
    let mut lossless = vec![0x2F];
    lossless.extend((4095u32 | (4095 << 14)).to_le_bytes());
    lossless.extend([0x55; 24]);
    assert!(decode(&riff(&[chunk(b"VP8L", &lossless)])).is_err());
    // The same for a lossy key frame of that size.
    let mut lossy = vec![
        0x10 | (30 << 5),
        0x00,
        0x00,
        0x9D,
        0x01,
        0x2A,
        0x00,
        0x10,
        0x00,
        0x10,
    ];
    lossy.extend([0x55; 64]);
    assert!(decode(&riff(&[chunk(b"VP8 ", &lossy)])).is_err());
}

#[test]
fn every_truncation_is_handled() {
    for fixture in FIXTURES {
        let data = bytes(fixture);
        let step = (data.len() / 400).max(1);
        for cut in (0..data.len()).step_by(step) {
            // Fix the RIFF size so the container accepts the cut and the codecs see it.
            let mut part = data[..cut].to_vec();
            if part.len() >= 8 {
                part[4..8].copy_from_slice(&((cut as u32).saturating_sub(8)).to_le_bytes());
            }
            let _ = decode(&part);
            let _ = decode(&data[..cut]);
        }
    }
}

/// Decode `rounds` random corruptions of `original`; returns `(accepted, rejected)`.
fn mutate_and_decode(original: &[u8], rounds: usize, rng: &mut Rng) -> (u32, u32) {
    let (mut accepted, mut rejected) = (0u32, 0u32);
    for _ in 0..rounds {
        let mut data = original.to_vec();
        for _ in 0..1 + rng.below(4) {
            // Half of the damage lands in the headers, where sizes and flags live.
            let span = if rng.below(2) == 0 {
                data.len().min(72)
            } else {
                data.len()
            };
            let at = rng.below(span);
            match rng.below(5) {
                0 => data[at] ^= 1 << rng.below(8),
                1 => data[at] = 0x00,
                2 => data[at] = 0xFF,
                3 => data[at] = rng.next() as u8,
                _ => {
                    let end = (at + 4).min(data.len());
                    for byte in &mut data[at..end] {
                        *byte = rng.next() as u8;
                    }
                }
            }
        }
        match decode(&data) {
            Ok(image) => {
                assert_eq!(
                    image.rgba.len(),
                    image.width as usize * image.height as usize * 4
                );
                accepted += 1;
            }
            Err(_) => rejected += 1,
        }
    }
    (accepted, rejected)
}

#[test]
fn random_mutations_never_panic_or_overflow() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut accepted, mut rejected) = (0u32, 0u32);
    for fixture in FIXTURES {
        let (ok, err) = mutate_and_decode(&bytes(fixture), 220, &mut rng);
        accepted += ok;
        rejected += err;
    }
    assert!(
        accepted > 50 && rejected > 50,
        "accepted {accepted}, rejected {rejected}"
    );
}

/// Long corruption run over every `.webp` in `WEBP_ORACLE_DIR` (`WEBP_FUZZ_ROUNDS` each).
#[test]
#[ignore = "needs WEBP_ORACLE_DIR"]
fn random_mutations_of_a_directory() {
    let dir = std::env::var("WEBP_ORACLE_DIR").expect("WEBP_ORACLE_DIR");
    let rounds = std::env::var("WEBP_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500);
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for entry in std::fs::read_dir(dir).expect("directory").flatten() {
        if entry.path().extension().is_some_and(|ext| ext == "webp") {
            let data = std::fs::read(entry.path()).expect("file");
            mutate_and_decode(&data, rounds, &mut rng);
        }
    }
}

/// Compare a directory of `.webp` files with `.pam` output of the reference decoder:
/// `WEBP_ORACLE_DIR=/path cargo test -p lumen-editor webp::tests::matches_reference -- --ignored`.
#[test]
#[ignore = "needs WEBP_ORACLE_DIR with .webp and .pam pairs"]
fn matches_reference_decoder_on_a_directory() {
    let dir = std::env::var("WEBP_ORACLE_DIR").expect("WEBP_ORACLE_DIR");
    let mut mismatches = Vec::new();
    for entry in std::fs::read_dir(dir).expect("directory").flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "webp") {
            continue;
        }
        let pam = std::fs::read(path.with_extension("pam")).expect("pam file");
        let marker = b"ENDHDR\n";
        let start = pam
            .windows(marker.len())
            .position(|w| w == marker)
            .expect("header")
            + marker.len();
        let pixels = decode(&std::fs::read(&path).expect("webp file")).map(|image| image.rgba);
        if pixels.as_deref().ok() != Some(&pam[start..]) {
            mismatches.push(path);
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn animation_decodes_composited_frames_delays_and_loop_count() {
    use crate::image_decode::{LoopCount, decode_animation};
    let animation = decode_animation(&fixture("animation_first_frame"))
        .expect("animation decodes")
        .expect("animated webp");
    assert_eq!((animation.width, animation.height), (29, 21));
    assert_eq!(animation.frame_count(), 2);
    assert_eq!(animation.loop_count, LoopCount::Infinite);
    assert_eq!(animation.delay_ms(0), 120);
    assert_eq!(animation.delay_ms(1), 80);
    let first = &animation.frames[0];
    let second = &animation.frames[1];
    // Frame 0 sits at (2,4) on a transparent canvas; the first decode path agrees.
    assert_eq!(&first.rgba[..4], &[0, 0, 0, 0]);
    let still = decode(&fixture("animation_first_frame")).expect("first frame");
    assert_eq!(still.rgba, first.rgba);
    // Frame 1 overwrites its rectangle (blend bit 1) at (4,6), so the two canvases differ.
    assert_ne!(first.rgba, second.rgba);
    let at = |x: usize, y: usize| (y * 29 + x) * 4;
    assert_eq!(
        second.rgba[at(4, 6) + 3],
        first.rgba[at(4, 6) + 3],
        "overlap alpha agrees where frame 1 overwrites transparently"
    );
    // An animation without ANIM still decodes with infinite loop and zero delay.
    let mut no_anim: Vec<u8> = fixture("animation_first_frame");
    let at_anim = no_anim
        .windows(4)
        .position(|w| w == b"ANIM")
        .expect("ANIM chunk");
    no_anim[at_anim..at_anim + 4].copy_from_slice(b"JUNK");
    let animation = decode_animation(&no_anim)
        .expect("decodes")
        .expect("animated");
    assert_eq!(animation.frame_count(), 2);
    assert_eq!(animation.loop_count, LoopCount::Infinite);
}
