//! BMP and ICO behaviour.

use super::{decode_bmp, decode_ico};

const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_BITFIELDS: u32 = 3;

fn bmp(header: &[u8], palette: &[u8], pixels: &[u8]) -> Vec<u8> {
    let offset = 14 + header.len() + palette.len();
    let mut out = b"BM".to_vec();
    out.extend(((offset + pixels.len()) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((offset as u32).to_le_bytes());
    out.extend(header);
    out.extend(palette);
    out.extend(pixels);
    out
}

fn info_header(w: i32, h: i32, bpp: u16, compression: u32) -> Vec<u8> {
    let mut out = 40u32.to_le_bytes().to_vec();
    out.extend(w.to_le_bytes());
    out.extend(h.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(bpp.to_le_bytes());
    out.extend(compression.to_le_bytes());
    out.extend([0; 20]);
    out
}

#[test]
fn bottom_up_24_bit_rows_flip_and_swap_channels() {
    // Rows are 6 bytes padded to 8: bottom row (blue, green) first.
    let pixels = [255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0];
    let image = decode_bmp(&bmp(&info_header(2, 2, 24, BI_RGB), &[], &pixels)).expect("bmp");
    assert_eq!((image.width, image.height), (2, 2));
    assert_eq!(&image.rgba[..4], &[255, 0, 0, 255], "top-left is red");
    assert_eq!(&image.rgba[4..8], &[255, 255, 255, 255]);
    assert_eq!(&image.rgba[8..12], &[0, 0, 255, 255]);
}

#[test]
fn one_bit_palette_top_down_and_bitfield_alpha() {
    let palette = [0, 0, 0, 0, 0, 255, 0, 0];
    let one_bit = bmp(
        &info_header(2, -1, 1, BI_RGB),
        &palette,
        &[0b0100_0000, 0, 0, 0],
    );
    let image = decode_bmp(&one_bit).expect("1bpp");
    assert_eq!(&image.rgba[..4], &[0, 0, 0, 255]);
    assert_eq!(
        &image.rgba[4..8],
        &[0, 255, 0, 255],
        "palette entry 1 is stored BGR"
    );
    let mut header = info_header(1, 1, 32, BI_BITFIELDS);
    header.extend(0x00FF_0000u32.to_le_bytes());
    header.extend(0x0000_FF00u32.to_le_bytes());
    header.extend(0x0000_00FFu32.to_le_bytes());
    let image = decode_bmp(&bmp(&header, &[], &[1, 2, 3, 128])).expect("bitfields");
    assert_eq!(&image.rgba[..4], &[3, 2, 1, 255], "no alpha mask: opaque");
}

#[test]
fn rle8_runs_and_hostile_input() {
    let palette = [0, 0, 0, 0, 255, 255, 255, 0];
    let rle = [2, 1, 0, 0, 2, 0, 0, 1];
    let mut header = info_header(2, 2, 8, BI_RLE8);
    header[32] = 2;
    let image = decode_bmp(&bmp(&header, &palette, &rle)).expect("rle");
    assert_eq!(
        &image.rgba[8..12],
        &[255, 255, 255, 255],
        "first run is the bottom row"
    );
    assert_eq!(&image.rgba[..4], &[0, 0, 0, 255]);
    assert!(decode_bmp(b"BM").is_err());
    assert!(decode_bmp(&bmp(&info_header(i32::MAX, 1, 24, BI_RGB), &[], &[])).is_err());
    assert!(decode_bmp(&bmp(&info_header(4, 4, 24, BI_RGB), &[], &[0; 4])).is_err());
}

#[test]
fn ico_with_a_dib_entry_uses_the_and_mask_and_largest_entry() {
    let mut header = info_header(2, 4, 24, BI_RGB);
    header[0..4].copy_from_slice(&40u32.to_le_bytes());
    // 2x2 colour rows (6 bytes padded to 8) then AND mask rows (4 bytes each): hide top-left.
    let colour = [9u8; 16];
    let mask = [0b1000_0000, 0, 0, 0, 0, 0, 0, 0];
    let mut entry = header;
    entry.extend(colour);
    entry.extend(mask);
    let mut ico = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 24, 0];
    ico.extend((entry.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(&entry);
    let image = decode_ico(&ico).expect("ico");
    assert_eq!((image.width, image.height), (2, 2));
    assert_eq!(
        image.rgba[11], 0,
        "masked pixel (bottom-left) is transparent"
    );
    assert_eq!(image.rgba[3], 255);
    assert!(decode_ico(&ico[..10]).is_err());
}

#[test]
fn the_bundled_fixtures_decode() {
    let bmp = decode_bmp(include_bytes!("../../tests/fixtures/gradient.bmp")).expect("bmp");
    assert_eq!((bmp.width, bmp.height), (96, 64));
    let corner = |x: usize, y: usize| &bmp.rgba[(y * 96 + x) * 4..(y * 96 + x) * 4 + 3];
    assert_eq!(corner(0, 0)[0], 0, "red grows to the right");
    assert_eq!(corner(95, 0)[0], 255);
    assert_eq!(corner(0, 0)[1], 255, "green fades toward the bottom");
    assert_eq!(corner(0, 63)[1], 0);
    let ico = decode_ico(include_bytes!("../../tests/fixtures/mark.ico")).expect("ico");
    assert_eq!((ico.width, ico.height), (48, 48), "the largest entry wins");
    assert_eq!(ico.rgba[3], 0, "outside the disc is transparent");
    assert_eq!(ico.rgba[(24 * 48 + 24) * 4 + 3], 255);
}
