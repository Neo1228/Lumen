//! The render hash of a scene.

use super::*;

impl Scene {
    /// Fingerprint of everything that is painted (rects, text, icons), not of
    /// hit targets or the debug tree. Equal hashes mean equal pixels, so a host
    /// can skip a frame whose scene was rebuilt but did not change.
    #[must_use]
    pub fn render_hash(&self) -> u64 {
        let mut h = Fnv::new();
        h.word(self.rects.len() as u64);
        for r in &self.rects {
            h.rect(r.rect);
            h.floats([r.radius, r.border_width]);
            h.floats(r.radii.unwrap_or([f32::NAN; 4]));
            h.color(r.fill);
            h.color(r.border_color);
            h.word(u64::from(r.backdrop) | u64::from(r.glass) << 1 | u64::from(r.layer) << 8);
            h.clip(r.clip, r.clip_round);
        }
        h.word(self.texts.len() as u64);
        for t in &self.texts {
            h.rect(t.rect);
            h.bytes(t.content.as_bytes());
            h.floats([t.size]);
            h.color(t.color);
            h.word(
                u64::from(t.mono)
                    | u64::from(t.italic) << 1
                    | u64::from(t.wrap) << 2
                    | u64::from(t.ellipsis) << 3
                    | u64::from(t.layer) << 8
                    | u64::from(t.weight.value()) << 16
                    | u64::from(t.max_lines) << 32,
            );
            h.clip(t.clip, t.clip_round);
        }
        h.word(self.images.len() as u64);
        for i in &self.images {
            h.rect(i.rect);
            h.word(i.image.id());
            h.word(u64::from(i.layer));
            h.clip(i.clip, i.clip_round);
        }
        h.word(self.icons.len() as u64);
        for i in &self.icons {
            h.rect(i.rect);
            h.bytes(i.source.as_bytes());
            h.color(i.color);
            h.word(u64::from(i.layer));
            h.floats([i.rotation]);
            h.clip(i.clip, i.clip_round);
        }
        h.0
    }
}

/// FNV-1a over the bit patterns of the painted fields.
pub(super) struct Fnv(u64);

impl Fnv {
    pub(super) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(super) fn word(&mut self, value: u64) {
        for byte in value.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    pub(super) fn floats<const N: usize>(&mut self, values: [f32; N]) {
        for value in values {
            self.word(u64::from(value.to_bits()));
        }
    }

    pub(super) fn rect(&mut self, rect: Rect) {
        self.floats([rect.x, rect.y, rect.w, rect.h]);
    }

    pub(super) fn color(&mut self, color: Color) {
        self.word(u64::from(u32::from_le_bytes([
            color.r, color.g, color.b, color.a,
        ])));
    }

    pub(super) fn clip(&mut self, clip: Option<Rect>, round: Option<RoundedClip>) {
        match clip {
            Some(rect) => {
                self.word(1);
                self.rect(rect);
            }
            None => self.word(0),
        }
        match round {
            Some(round) => {
                self.word(1);
                self.rect(round.rect);
                self.floats(round.radii);
            }
            None => self.word(0),
        }
    }
}
