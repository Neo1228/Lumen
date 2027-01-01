//! Shortcuts pane of the Settings page: a heading with file actions, a filter panel (search,
//! status, category and scope with counts) beside tall action rows. A row shows the title, a
//! scope chip with its description and the chord chips with a per-row menu; clicking a chord
//! records a new one. Below 700px the filter panel collapses into selects above the list.

use crate::view::theme::{ICON_MD, ICON_SM, RADIUS_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::keys::{KeyStyle, key_cap};
use std::sync::Arc;

use crate::state::{
    SettingsField, ShortcutCategory, ShortcutConflict, ShortcutGroup, ShortcutRow, ShortcutScope,
};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::settings::fields::{BUTTON_H, outline_button, text_field_sized};
use crate::view::settings::i18n::{lang, tr as tr_uncached};
use crate::view::settings::metrics::{
    CARD_PAD_X_PX, CARD_RADIUS_PX, DESC_FS_PX, DESC_LINE_H_PX, GROUP_GAP_PX, GROUP_HEADING_FS_PX,
    GROUP_HEADING_H_PX, GROUP_SPACING_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::{SettingsCols, settings_select_row};
use crate::view::settings::select::{self, Entry};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_HOVER, FS_SMALL, RADIUS_MD, control_border, dim, fg_body, fg_text, muted, over, red, wash};
use crate::view::widgets::{blank, fixed_label, fixed_label_semibold, is_hovered, small_button};

mod filters;
mod list;
mod policy;
mod recorder;
use filters::{Facet, Filters, RAIL_W, description, facets, filter_bar, passes, rail};
use list::{heading_row, list_column, problem_row, reset_bar};
use policy::{button_w, file_actions, fixed_h, fixed_w, policy_card};
use recorder::{
    CAP_H, CONTROL_GAP, HINT_LINE_H, caps, caps_width, conflict_buttons, controls_block, hint_text,
    menu_button, recorder, shortcut_pill,
};
use crate::view::theme::{SPACE_3XL};
use crate::view::theme::{CONTROL_INNER};

const ELLIPSIS: &str = include_str!("../../../../../assets/icons/ellipsis.svg");

/// Page width from which the filter panel sits beside the list.
const WIDE_MIN_W: f32 = 700.0;
const COL_GAP: f32 = SPACE_3XL;
const CHIP_H: f32 = CONTROL_INNER;

thread_local! {
    /// Translations already looked up: the catalog scan is linear, the pane asks hundreds of times a frame.
    static TR_CACHE: std::cell::RefCell<
        std::collections::HashMap<(crate::state::Language, String), String>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn tr(text: &str) -> String {
    let language = lang();
    TR_CACHE.with(|cache| {
        if let Some(found) = cache.borrow().get(&(language, text.to_owned())) {
            return found.clone();
        }
        let value = tr_uncached(text);
        cache
            .borrow_mut()
            .insert((language, text.to_owned()), value.clone());
        value
    })
}

/// The catalog template `id` in the page language with `pairs` filled in.
fn fmt(id: &str, pairs: &[(&str, &str)]) -> String {
    let args: Vec<(&str, lumen_i18n::Arg<'_>)> = pairs
        .iter()
        .map(|(name, value)| (*name, lumen_i18n::Arg::Str(value)))
        .collect();
    crate::view::i18n::tr_args(id, &args)
}

// ---- entry point -----------------------------------------------------------------------

pub(in crate::view) fn shortcuts_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let outer_w = content_w + 42.0;
    let groups = state.shortcut_groups();
    let ui = state.settings_ui();
    let all: Vec<&ShortcutRow> = groups.iter().flat_map(|group| group.rows.iter()).collect();
    let filters = Filters {
        status: ui.shortcut_filter(),
        category: ui.shortcut_category(),
        scope: ui.shortcut_scope(),
        query: ui.text(SettingsField::ShortcutSearch),
    };
    let facets = facets(&all, filters);
    let visible: Vec<&ShortcutGroup> = groups.iter().collect();
    let shown: usize = all
        .iter()
        .filter(|row| passes(row, filters, Facet::None))
        .count();

    let mut out: Vec<El> = Vec::new();
    let mut above = 0.0_f32;
    let push = |out: &mut Vec<El>, above: &mut f32, el: El| {
        if let Size::Fixed(h) = el.style.height {
            *above += h;
        }
        out.push(el);
    };
    push(
        &mut out,
        &mut above,
        policy_card(state, outer_w, key_prefix),
    );
    push(&mut out, &mut above, blank(GROUP_SPACING_PX));
    push(
        &mut out,
        &mut above,
        heading_row(state, outer_w, key_prefix),
    );
    for problem in state.shortcut_diagnostics() {
        push(&mut out, &mut above, problem_row(problem, outer_w));
    }
    if state.shortcuts_reset_pending() {
        push(&mut out, &mut above, reset_bar(state, outer_w, key_prefix));
    }
    push(&mut out, &mut above, blank(14.0));

    let wide = outer_w >= WIDE_MIN_W;
    let list_w = if wide {
        outer_w - RAIL_W - COL_GAP
    } else {
        outer_w
    };
    let (list, list_h) = list_column(state, key_prefix, &visible, filters, list_w);
    if wide {
        let rail_el = rail(state, key_prefix, &facets, filters, shown, all.len());
        let rail_h = fixed_h(&rail_el);
        // Keep the panel in view while the long list scrolls, when it fits the window.
        let viewport_h = state.panels().viewport.1;
        let scroll = state.scroll().settings_scroll;
        let body_top = above + 22.0 + 32.0 + 4.0 + 20.0 + 24.0;
        let room = (list_h - rail_h).max(0.0);
        let sticky = if rail_h + 80.0 <= viewport_h {
            (scroll + 16.0 - body_top).clamp(0.0, room)
        } else {
            0.0
        };
        let body_h = list_h.max(rail_h + sticky);
        out.push(
            row()
                .size(Size::Fixed(outer_w), Size::Fixed(body_h))
                .align(Align::Start)
                .child(
                    col()
                        .size(Size::Fixed(RAIL_W), Size::Fixed(body_h))
                        .child(blank(sticky))
                        .child(rail_el),
                )
                .child(row().size(Size::Fixed(COL_GAP), Size::Fixed(1.0)))
                .child(list),
        );
    } else {
        let bar = filter_bar(
            state,
            key_prefix,
            &facets,
            filters,
            shown,
            all.len(),
            outer_w,
        );
        let bar_h = fixed_h(&bar);
        out.push(
            col()
                .size(Size::Fixed(outer_w), Size::Fixed(bar_h + 20.0 + list_h))
                .child(bar)
                .child(blank(20.0))
                .child(list),
        );
    }
    out
}

fn edges4(l: f32, t: f32, r: f32, b: f32) -> Edges {
    crate::view::theme::edges(l, t, r, b)
}
