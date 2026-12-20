//! Emulator-level tests for inline images and Kitty keyboard mode negotiation.

use super::emulator::{Emulator, Overlay};
use super::images::ImageFormat;

fn overlay() -> Overlay<'static> {
    Overlay {
        matches: &[],
        current: None,
        hover: None,
    }
}

fn b64(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn text_after_a_picture_starts_below_the_rows_it_covers() {
    let mut emu = Emulator::new(10, 40);
    let png = b"\x89PNG\r\n\x1a\nbody";
    let seq = format!(
        "ab\x1b]1337;File=inline=1;width=6;height=3:{}\x07next",
        b64(png)
    );
    emu.feed(seq.as_bytes());
    let snapshot = emu.snapshot(&overlay());
    assert_eq!(snapshot.inline_images[0].row, 0);
    let row = |index: usize| -> String { snapshot.cells[index].iter().map(|c| c.ch).collect() };
    assert!(row(0).starts_with("ab"), "{:?}", row(0));
    assert!(
        row(3).starts_with("next"),
        "the cursor moved under the 3 picture rows: {:?}",
        row(3)
    );
}

#[test]
fn a_picture_taller_than_the_screen_still_leaves_room_for_the_prompt() {
    let mut emu = Emulator::new(4, 40);
    let png = b"\x89PNG\r\n\x1a\nbody";
    let seq = format!(
        "\x1b]1337;File=inline=1;width=6;height=50:{}\x07z",
        b64(png)
    );
    emu.feed(seq.as_bytes());
    let snapshot = emu.snapshot(&overlay());
    let last: String = snapshot.cells[3].iter().map(|c| c.ch).collect();
    assert!(last.starts_with('z'), "{last:?}");
}

#[test]
fn iterm2_image_lands_in_the_next_snapshot_at_the_cursor_cell() {
    let mut emu = Emulator::new(8, 40);
    let png = b"\x89PNG\r\n\x1a\nbody";
    let seq = format!(
        "ab\x1b]1337;File=inline=1;width=6;height=3:{}\x07",
        b64(png)
    );
    emu.feed(seq.as_bytes());
    let snapshot = emu.snapshot(&overlay());
    assert_eq!(snapshot.inline_images.len(), 1);
    let placed = &snapshot.inline_images[0];
    assert_eq!(placed.col, 2);
    assert_eq!(placed.row, 0);
    assert_eq!(placed.image.format, ImageFormat::Png);
    assert_eq!(placed.image.data, png);
    assert_eq!(placed.image.cols, Some(6));
    assert_eq!(placed.image.rows, Some(3));
}

#[test]
fn kitty_image_survives_a_split_feed_and_scrolls_off_when_history_grows() {
    let mut emu = Emulator::new(4, 20);
    let png = b"\x89PNG\r\n\x1a\nbody";
    let encoded = b64(png);
    let (a, b) = encoded.split_at(4);
    let first = format!("\x1b_Ga=T,f=32,i=1,c=2,r=2,m=1:{a}\x1b\\");
    let second = format!("\x1b_Gm=0,i=1:{b}\x1b\\");
    emu.feed(first.as_bytes());
    emu.feed(second.as_bytes());
    assert_eq!(emu.snapshot(&overlay()).inline_images.len(), 1);
    // Push four lines so the image row stays in view, then many more so it scrolls out.
    emu.feed(b"\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    let snapshot = emu.snapshot(&overlay());
    assert!(snapshot.inline_images.is_empty());
}

#[test]
fn kitty_keyboard_push_pop_switches_input_modes() {
    let mut emu = Emulator::new(4, 20);
    assert!(!emu.modes().kitty_active());
    emu.feed(b"\x1b[>1u");
    assert!(emu.modes().kitty_disambiguate);
    assert!(!emu.modes().kitty_report_all);
    emu.feed(b"\x1b[>8u");
    assert!(emu.modes().kitty_report_all);
    emu.feed(b"\x1b[<u");
    assert!(emu.modes().kitty_disambiguate);
    emu.feed(b"\x1b[<u");
    assert!(!emu.modes().kitty_active());
}
