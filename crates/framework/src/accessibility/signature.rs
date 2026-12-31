//! Fingerprint of the accessibility-relevant scene state.

use lumen_ui::Scene;

use super::tree::{active_layer, visible_entries};

/// Stable fingerprint of everything the native accessibility tree depends on,
/// including the window title.
///
/// Scene revisions change on hover, focus-ring, and animation rebuilds even
/// when hit targets are identical; comparing this signature avoids pushing
/// redundant AccessKit tree updates for those frames.
pub(crate) fn tree_signature(
    scene: &Scene,
    focused_key: Option<&str>,
    window_px: (u32, u32),
    scale: f32,
    window_title: Option<&str>,
) -> u64 {
    // Any seed works: signatures are only compared for equality within a process.
    let mut hash: u64 = 0x1465_0fb0_739d_0383;
    hash = hash_str(hash, focused_key.unwrap_or_default());
    hash = fnv_mix(hash, u64::from(window_px.0));
    hash = fnv_mix(hash, u64::from(window_px.1));
    hash = fnv_mix(hash, u64::from(scale.to_bits()));
    match window_title
        .map(str::trim)
        .filter(|title| !title.is_empty())
    {
        Some(title) => {
            hash = fnv_mix(hash, 1);
            hash = hash_str(hash, title);
        }
        None => hash = fnv_mix(hash, 0),
    }
    let entries = visible_entries(scene);
    hash = fnv_mix(hash, entries.len() as u64);
    for entry in entries {
        let hit = entry.hit;
        hash = fnv_mix(hash, hit.parent.map_or(u64::MAX, u64::from));
        hash = match hit.access.as_deref() {
            Some(access) => hash_access(fnv_mix(hash, 1), access),
            None => fnv_mix(hash, 0),
        };
        if let Some(region) = scene
            .scrolls
            .iter()
            .find(|region| region.key.as_deref() == hit.key.as_deref())
        {
            hash = fnv_mix(hash, 1);
            hash = fnv_mix(hash, u64::from(region.offset_x.to_bits()));
            hash = fnv_mix(hash, u64::from(region.max_offset_x.to_bits()));
        }
        hash = match hit.key.as_deref() {
            Some(key) => {
                hash = fnv_mix(hash, 1);
                hash_str(hash, key)
            }
            None => fnv_mix(hash, 0),
        };
        hash = fnv_mix(hash, u64::from(hit.rect.x.to_bits()));
        hash = fnv_mix(hash, u64::from(hit.rect.y.to_bits()));
        hash = fnv_mix(hash, u64::from(hit.rect.w.to_bits()));
        hash = fnv_mix(hash, u64::from(hit.rect.h.to_bits()));
        hash = fnv_mix(hash, u64::from(hit.press));
        hash = fnv_mix(hash, u64::from(hit.focusable));
        hash = fnv_mix(hash, u64::from(hit.layer));
        hash = match hit.role.as_deref() {
            Some(role) => {
                hash = fnv_mix(hash, 2);
                hash_str(hash, role)
            }
            None => fnv_mix(hash, 0),
        };
        hash = match hit.label.as_deref() {
            Some(label) => {
                hash = fnv_mix(hash, 2);
                hash_str(hash, label)
            }
            None => fnv_mix(hash, 0),
        };
        hash = match hit.checked {
            Some(true) => fnv_mix(hash, 2),
            Some(false) => fnv_mix(hash, 1),
            None => fnv_mix(hash, 0),
        };
        hash = match hit.clip {
            Some(clip) => {
                hash = fnv_mix(hash, 1);
                hash = fnv_mix(hash, u64::from(clip.x.to_bits()));
                hash = fnv_mix(hash, u64::from(clip.y.to_bits()));
                hash = fnv_mix(hash, u64::from(clip.w.to_bits()));
                hash = fnv_mix(hash, u64::from(clip.h.to_bits()));
                hash
            }
            None => fnv_mix(hash, 0),
        };
    }
    // Static text: what is painted without an element naming it is part of the tree.
    let layer = active_layer(scene);
    for text in scene.texts.iter().filter(|text| text.layer >= layer) {
        if text.content.trim().is_empty() {
            continue;
        }
        hash = hash_str(hash, &text.content);
        for value in [text.rect.x, text.rect.y, text.rect.w, text.rect.h] {
            hash = fnv_mix(hash, u64::from(value.to_bits()));
        }
        hash = match text.clip {
            Some(clip) => [clip.x, clip.y, clip.w, clip.h]
                .into_iter()
                .fold(fnv_mix(hash, 1), |hash, value| {
                    fnv_mix(hash, u64::from(value.to_bits()))
                }),
            None => fnv_mix(hash, 0),
        };
    }
    hash
}

fn fnv_mix(mut hash: u64, value: u64) -> u64 {
    for byte in value.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn hash_str(mut hash: u64, value: &str) -> u64 {
    hash = fnv_mix(hash, value.len() as u64);
    for byte in value.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn hash_access(mut hash: u64, access: &lumen_ui::AccessInfo) -> u64 {
    let opt_str = |hash: u64, value: &Option<String>| match value {
        Some(text) => hash_str(fnv_mix(hash, 1), text),
        None => fnv_mix(hash, 0),
    };
    hash = opt_str(hash, &access.value);
    hash = opt_str(hash, &access.description);
    if let Some((anchor, focus)) = access.selection {
        hash = fnv_mix(fnv_mix(fnv_mix(hash, 1), anchor as u64), focus as u64);
    }
    if let Some(number) = access.numeric {
        for value in [number.value, number.min, number.max, number.step] {
            hash = fnv_mix(hash, value.to_bits());
        }
    }
    hash = fnv_mix(
        hash,
        access.heading_level.map_or(0, |level| 1 + u64::from(level)),
    );
    hash = fnv_mix(hash, access.live.map_or(0, |live| 1 + live as u64));
    hash = fnv_mix(hash, access.expanded.map_or(0, |open| 1 + u64::from(open)));
    hash = fnv_mix(hash, access.selected.map_or(0, |on| 1 + u64::from(on)));
    hash = fnv_mix(hash, access.pressed.map_or(0, |on| 1 + u64::from(on)));
    hash = fnv_mix(
        hash,
        access.popup.map_or(0, |kind| u64::from(kind.as_bytes()[0])),
    );
    if let Some(text) = &access.text_lines {
        hash = fnv_mix(hash, u64::from(text.font_size.to_bits()));
        hash = fnv_mix(hash, u64::from(text.holds_caret));
        for line in &text.lines {
            hash = fnv_mix(hash, line.range.start as u64);
            hash = fnv_mix(hash, line.range.end as u64);
            for value in [line.x, line.y, line.h] {
                hash = fnv_mix(hash, u64::from(value.to_bits()));
            }
        }
    }
    let flags = u64::from(access.disabled)
        | u64::from(access.read_only) << 1
        | u64::from(access.multiline) << 2
        | u64::from(access.modal) << 3
        | u64::from(access.current) << 4
        | u64::from(access.invalid) << 5
        | u64::from(access.required) << 6
        | u64::from(access.wheel_scroll) << 7;
    fnv_mix(hash, flags)
}
