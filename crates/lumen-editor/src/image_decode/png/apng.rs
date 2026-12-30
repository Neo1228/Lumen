//! Animated PNG frame composition.

use super::*;

pub(super) fn valid_fctl(header: &Header, ctl: Fctl) -> bool {
    ctl.width > 0
        && ctl.height > 0
        && ctl.dispose <= 2
        && ctl.blend <= 1
        && ctl
            .x
            .checked_add(ctl.width)
            .is_some_and(|v| v <= header.width)
        && ctl
            .y
            .checked_add(ctl.height)
            .is_some_and(|v| v <= header.height)
        && u64::from(ctl.width) * u64::from(ctl.height) <= crate::image_decode::MAX_IMAGE_PIXELS
}

pub(super) fn compose_animation(
    header: &Header,
    specs: &[(Fctl, &[u8])],
    num_plays: u32,
    palette: &[u8],
    trns: &[u8],
) -> Result<Animation, DecodeError> {
    let width = header.width as usize;
    let height = header.height as usize;
    let mut canvas = vec![0u8; width * height * 4];
    let mut frames: Vec<AnimFrame> = Vec::new();
    let mut budget = 0usize;
    let mut truncated = false;
    let mut previous: Option<Fctl> = None;
    let mut saved: Option<(Fctl, Vec<u8>)> = None;
    for (ctl, data) in specs {
        if let Some(prev) = previous {
            match prev.dispose {
                1 => clear_rect(&mut canvas, width, prev),
                2 => {
                    if let Some((saved_ctl, pixels)) = saved.take() {
                        blit_rect(
                            &mut canvas,
                            width,
                            &pixels,
                            saved_ctl.x,
                            saved_ctl.y,
                            saved_ctl.width,
                            saved_ctl.height,
                        );
                    }
                }
                _ => {}
            }
        }
        saved = None;
        if ctl.dispose == 2 {
            let snapshot = rect_pixels(&canvas, width, *ctl);
            saved = Some((*ctl, snapshot));
        }
        let frame = decode_raw(header, ctl.width, ctl.height, data, palette, trns)?;
        composite(&mut canvas, width, ctl, &frame.rgba);
        if !truncated && frames.len() < MAX_ANIM_FRAMES && budget + canvas.len() <= MAX_ANIM_BYTES {
            budget += canvas.len();
            frames.push(AnimFrame {
                rgba: canvas.clone(),
                delay_ms: ctl.delay_ms(),
            });
        } else {
            truncated = true;
        }
        previous = Some(*ctl);
    }
    if frames.is_empty() {
        return Err(DecodeError::Dimensions);
    }
    Ok(Animation {
        width: header.width,
        height: header.height,
        frames,
        loop_count: if num_plays == 0 {
            LoopCount::Infinite
        } else {
            LoopCount::Times(num_plays)
        },
        truncated,
    })
}

pub(super) fn rect_pixels(canvas: &[u8], canvas_w: usize, ctl: Fctl) -> Vec<u8> {
    let mut out = Vec::with_capacity(ctl.width as usize * ctl.height as usize * 4);
    for y in 0..ctl.height as usize {
        let start = ((ctl.y as usize + y) * canvas_w + ctl.x as usize) * 4;
        let end = start + ctl.width as usize * 4;
        if let Some(row) = canvas.get(start..end) {
            out.extend_from_slice(row);
        }
    }
    out
}

pub(super) fn clear_rect(canvas: &mut [u8], canvas_w: usize, ctl: Fctl) {
    for y in 0..ctl.height as usize {
        let start = ((ctl.y as usize + y) * canvas_w + ctl.x as usize) * 4;
        let end = start + ctl.width as usize * 4;
        if let Some(row) = canvas.get_mut(start..end) {
            row.fill(0);
        }
    }
}

pub(super) fn blit_rect(
    canvas: &mut [u8],
    canvas_w: usize,
    pixels: &[u8],
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) {
    let row_bytes = w as usize * 4;
    for row in 0..h as usize {
        let from = row * row_bytes;
        let to = ((y as usize + row) * canvas_w + x as usize) * 4;
        if let (Some(src), Some(dst)) = (
            pixels.get(from..from + row_bytes),
            canvas.get_mut(to..to + row_bytes),
        ) {
            dst.copy_from_slice(src);
        }
    }
}

pub(super) fn composite(canvas: &mut [u8], canvas_w: usize, ctl: &Fctl, frame: &[u8]) {
    let fw = ctl.width as usize;
    let x0 = ctl.x as usize;
    let y0 = ctl.y as usize;
    let row_bytes = fw * 4;
    for row in 0..ctl.height as usize {
        let from = row * row_bytes;
        let to = ((y0 + row) * canvas_w + x0) * 4;
        let Some(src) = frame.get(from..from + row_bytes) else {
            continue;
        };
        let Some(dst) = canvas.get_mut(to..to + row_bytes) else {
            continue;
        };
        if ctl.blend == 0 {
            dst.copy_from_slice(src);
            continue;
        }
        for (s, d) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0)
        {
            let sa = u32::from(s[3]);
            if sa == 0 {
                continue;
            }
            if sa == 255 {
                d.copy_from_slice(s);
                continue;
            }
            let da = u32::from(d[3]);
            let out_a = sa * 255 + da * (255 - sa);
            for c in 0..3 {
                let num = u32::from(s[c]) * sa * 255 + u32::from(d[c]) * da * (255 - sa);
                d[c] = ((num + out_a / 2) / out_a.max(1)) as u8;
            }
            d[3] = ((out_a + 127) / 255) as u8;
        }
    }
}
