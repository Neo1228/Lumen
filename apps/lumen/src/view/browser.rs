//! Embedded browser panel: address bar with back/forward/reload-or-stop,
//! per-page tab list, find in page, console/network logs, device presets,
//! clearing data and screenshots. The page itself is a live screenshot of the
//! workspace Chrome attached over CDP.

use crate::view::theme::{FS_LG, FS_MD, ICON_MD, ICON_XL, ICON_XS, RADIUS_LG};
use crate::view::theme::{ICON_LG_PLUS, RADIUS_2XL, RADIUS_CHIP, RADIUS_PILL};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::icon_button;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;

use lumen_framework::Image;

use crate::icons::{self, AppIcon};
use crate::state::{BrowserClearKind, BrowserLogTab, BrowserOverlay, PickMode};
use crate::theme_tokens::fg_u8;
use crate::view::browser_design::{clear_confirm, design_card};
use crate::view::i18n::{tr, tr_args};
use crate::view::lift;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, ALPHA_ROW_HOVER, ALPHA_SOFT, FS_3XS, FS_BODY, FS_CAPTION,
    FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, RADIUS_XS, accent, canvas, dim, divider,
    edges, fg_body, fg_text, green, muted, over, red, wash, yellow,
};
use crate::view::widgets::{ElExt, dot, hairline, is_hovered, overlay_root, small_button, spacer};
use lumen_i18n::Arg;
use lumen_integrations::browser::{LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind};

mod find;
mod library;
mod logs;
mod menu;
mod new_tab;
mod prompt;
mod tabs;
mod toolbar;
mod viewport;
use find::{browser_find_row, browser_main_row};
use library::browser_library_overlay;
use logs::{browser_footer, browser_logs};
use menu::{browser_menu, browser_menu_item};
use new_tab::browser_new_tab_page;
use prompt::{action_button, action_button_width, browser_prompt_layer};
use tabs::browser_tabs;
use toolbar::{browser_address_row, browser_lib_button, browser_reload_menu, browser_suggestions};
use viewport::browser_viewport;

/// Width of the open-pages list (the state layout reserves the same).
const TABS_W: f32 = 216.0;
const HEADER_H: f32 = 0.0;
const ADDRESS_H: f32 = 41.0;
const FIND_H: f32 = 38.0;
const LOG_ROW_H: f32 = 18.0;

/// Cached decode: buffer pointer, length, the PNG bytes and the decoded image.
type ShotCacheEntry = (usize, usize, Vec<u8>, Arc<Image>);

/// One decoded live frame, keyed by the frame sequence from the bridge.
struct FrameCacheEntry {
    seq: u64,
    image: Option<Arc<Image>>,
}

thread_local! {
    /// Decoded screenshot, with the PNG bytes it came from: the buffer pointer and
    /// length are only a fast pre-check, the bytes catch an in-place rewrite (a
    /// reused Vec of the same size) that would otherwise serve the old image.
    static SHOT_CACHE: RefCell<Option<ShotCacheEntry>> = const { RefCell::new(None) };
    /// Single decoded live frame; the bridge keeps at most one pending raw frame.
    static FRAME_CACHE: RefCell<Option<FrameCacheEntry>> = const { RefCell::new(None) };
}

fn decoded_screenshot(png: &[u8]) -> Option<Arc<Image>> {
    let ptr = png.as_ptr() as usize;
    let len = png.len();
    let cached = SHOT_CACHE.with(|cache| {
        let cache = cache.borrow();
        let (old_ptr, old_len, bytes, image) = cache.as_ref()?;
        (*old_ptr == ptr && *old_len == len && bytes.as_slice() == png).then(|| Arc::clone(image))
    });
    if let Some(image) = cached {
        return Some(image);
    }
    let image = lumen_framework::render::decode_png(png).ok()?;
    SHOT_CACHE.with(|cache| {
        *cache.borrow_mut() = Some((ptr, len, png.to_vec(), Arc::clone(&image)));
    });
    Some(image)
}

/// A moving page sends JPEG, a resting one PNG.
fn decode_frame(bytes: &[u8]) -> Option<Arc<Image>> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return lumen_framework::render::decode_png(bytes).ok();
    }
    let frame = lumen_editor::image_decode::decode_jpeg(bytes).ok()?;
    Image::new(frame.width, frame.height, frame.rgba)
}

/// Decode the latest pending live frame, keeping one decoded image in memory.
fn decoded_live_frame(ui: &crate::state::BrowserUi) -> Option<Arc<Image>> {
    let (seq, bytes) = ui.live_frame()?;
    let cached = FRAME_CACHE.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .filter(|entry| entry.seq == seq)
            .map(|entry| entry.image.clone())
    });
    if let Some(image) = cached {
        return image;
    }
    let image = decode_frame(&bytes);
    FRAME_CACHE.with(|cache| {
        *cache.borrow_mut() = Some(FrameCacheEntry {
            seq,
            image: image.clone(),
        });
    });
    image
}

/// Middle-ellipsis a path or URL so both its start and its end stay visible.
fn fit_middle(text: &str, size: f32, max_w: f32) -> String {
    if text_width_px(text, size, false) <= max_w {
        return text.to_owned();
    }
    let ell_w = text_width_px("…", size, false);
    if max_w <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width_px(&chars[left].to_string(), size, false);
        if left_w + w > (max_w - ell_w) * 0.55 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width_px(&chars[right - 1].to_string(), size, false);
        if left_w + right_w + w + ell_w > max_w {
            break;
        }
        right_w += w;
        right -= 1;
    }
    let mut out: String = chars[..left].iter().collect();
    out.push('…');
    out.extend(chars[right..].iter());
    out
}

/// Small rounded letter tile standing in for a page favicon.
fn favicon_tile(letter: &str, size: f32) -> El {
    row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .fill(over(t().border, canvas()))
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .center()
        .child(
            El::text(
                letter,
                if size < 16.0 { FS_3XS } else { FS_TINY },
                fg_text(),
            )
            .fit_content(),
        )
}

/// The browser panel overlay, or `None` when the panel is closed.
pub(in crate::view) fn browser_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let ui = state.browser();
    if !state.browser_on_screen() {
        return None;
    }
    let (x, y, panel_w, panel_h) = state.browser_panel_rect(width, height);
    let (vx, vy, vw, vh) = state.browser_viewport_rect(width, height);
    let (ovx, ovy) = ((vx - x).max(0.0), (vy - y).max(0.0));
    let page_label = if ui.new_tab {
        tr("browser.new_tab")
    } else {
        // The state's fallback for a page without title or address is the English word.
        match ui.page_label() {
            label if label == "Browser" => tr("tab.browser"), // i18n-ignore
            label => label,
        }
    };
    let suggestions = if ui.menu_open || state.browser_reload_menu_open() {
        Vec::new()
    } else {
        state.browser_address_suggestions()
    };
    let dropdown_open = state.browser_reload_menu_open() || !suggestions.is_empty();
    let panel = col()
        .key("browser.panel")
        .role("region")
        .label(tr_args(
            "browser.panel_title",
            &[("page", Arg::Str(&page_label))],
        ))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .fill(canvas())
        .clip()
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(browser_address_row(state, panel_w))
        .then_if(ui.find_open, |el| {
            el.child(hairline(divider(), 1.0))
                .child(browser_find_row(state, panel_w))
        })
        .child(hairline(divider(), 1.0))
        // While a dropdown is open the page area is left blank: the page list and the library
        // row draw their text above later siblings, so a menu over them would be unreadable.
        .child(if dropdown_open {
            col()
                .key("browser.main.blank")
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .fill(canvas())
        } else {
            browser_main_row(state, width, height, &page_label)
        })
        .then_if(state.pane_prefs().browser_devtools, |el| {
            el.child(hairline(divider(), 1.0))
                .child(browser_footer(state, panel_w))
        })
        // The menus are children of the clipped panel so they paint above its text.
        .then_if(state.browser_reload_menu_open(), |el| {
            el.child(browser_reload_menu(state, panel_w, panel_h))
        })
        .then_if(!suggestions.is_empty(), |el| {
            el.child(browser_suggestions(state, &suggestions, panel_w))
        });
    let mut root = overlay_root(width, height)
        .key("browser.overlay")
        .child(panel);
    let ov_x = x + ovx + 12.0;
    let ov_y = y + ovy + 12.0;
    let ov_w = (vw - 24.0).min((width - ov_x - 12.0).max(80.0));
    let ov_h = (vh - 24.0).min((height - ov_y - 12.0).max(80.0));
    if let Some(panel_overlay) =
        browser_library_overlay(state, ov_x, ov_y, ov_w.max(0.0), ov_h.max(0.0))
    {
        root = root.child(panel_overlay);
    }
    if ui.menu_open {
        root = root.child(browser_menu(state, x, y, panel_w));
    }
    if let Some(pick) = ui.design.as_ref() {
        root = root.child(design_card(state, pick, (x, y, panel_w, panel_h)).raise(lift::PANEL));
    }
    if let Some(kind) = ui.clear_confirm {
        root = root.child(clear_confirm(state, kind, width, height).raise(lift::DIALOG));
    }
    Some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state(label: &str) -> (State, lumen_common::testutil::TestDir) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-browser-view", label);
        (State::new_with_data_dir(dir.join("data")), dir)
    }

    #[test]
    fn screenshot_cache_tracks_buffer_contents_not_only_address() {
        let (_state, dir) = temp_state("shot-cache");
        let first_path = dir.join("first.png");
        let second_path = dir.join("second.png");
        let shot = |pixel: u8| lumen_framework::render::Snapshot {
            width: 1,
            height: 1,
            pixels: vec![pixel, 0, 0, 255],
        };
        lumen_framework::render::write_png(&first_path, &shot(10)).expect("writes first PNG");
        lumen_framework::render::write_png(&second_path, &shot(240)).expect("writes second PNG");
        let first_png = std::fs::read(&first_path).expect("reads first PNG");
        let second_png = std::fs::read(&second_path).expect("reads second PNG");
        assert_eq!(first_png.len(), second_png.len());
        let mut buffer = first_png;
        let first = decoded_screenshot(&buffer).expect("decodes first PNG");
        let cached = decoded_screenshot(&buffer).expect("reuses cached image");
        assert!(Arc::ptr_eq(&first, &cached), "same bytes reuse the decode");
        // Rewrite the buffer in place: same pointer and length, new pixels.
        buffer.copy_from_slice(&second_png);
        let changed = decoded_screenshot(&buffer).expect("decodes second PNG");
        assert_ne!(
            *first, *changed,
            "a same-size rewrite must not serve the old image"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
