//! The attention popover.

use super::*;
use crate::theme_tokens::SPACE_MD;
use crate::view::theme::{
    CONTROL_LARGE, FS_BODY, FS_CAPTION, ICON_MD, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD,
    ROW_DETAIL_H, TEXT_PAIR_H, fg_text, muted,
};
use crate::view::widgets::inline_empty;

pub(super) fn attention_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = crate::view::widgets::frame::POPOVER_W;
    let items = state.attention_items();
    let count = items.len();
    let inner = PANEL_W - 2.0 * PAD;
    let mut children = Vec::new();
    if items.is_empty() {
        children.push(
            row()
                .key("attention.empty")
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                .child(inline_empty(&tr("shell.status.no_attention"), "", inner)),
        );
    }
    for item in items {
        let key = item.key.clone();
        let item_key = key.clone();
        let budget = (inner - 16.0 - 14.0 - 8.0).max(40.0);
        let title = fit_text(&item.title, FS_BODY, budget, true);
        let detail = fit_text(&item.detail, FS_CAPTION, budget, false);
        let el = row()
            .key(key)
            .role("menuitem")
            .control()
            .label(format!("{} · {}", item.title, item.detail))
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(ROW_DETAIL_H))
            .radius(RADIUS_MD)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.attention_activate(&item_key))
            .child(El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, muted()))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                    .gap(0.0)
                    .justify(Justify::Center)
                    .child(fixed_label_medium(&title, FS_BODY, fg_text(), LINE_H_BODY))
                    .child(fixed_label(&detail, FS_CAPTION, muted(), LINE_H_SMALL)),
            );
        children.push(el);
    }
    status_popover(
        state,
        None,
        "attention.panel",
        &tr("shell.status.attention_title"),
        &count.to_string(),
        PANEL_W,
        (children.len() as f32 * 44.0).max(40.0),
        width,
        height,
        children,
    )
}
