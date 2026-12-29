//! The attention popover.

use super::*;

pub(super) fn attention_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 360.0;
    let items = state.attention_items();
    let count = items.len();
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let mut children = Vec::new();
    if items.is_empty() {
        children.push(status_text_row(
            "attention.empty".to_owned(),
            &tr("shell.status.no_attention"),
            "",
            inner,
            false,
        ));
    }
    for item in items {
        let key = item.key.clone();
        let item_key = key.clone();
        let budget = (inner - 16.0 - 14.0 - 8.0).max(40.0);
        let title = fit_text(&item.title, FS_BODY, budget, true);
        let detail = fit_text(&item.detail, FS_TINY, budget, false);
        let el = row()
            .key(key)
            .role("menuitem")
            .label(format!("{} · {}", item.title, item.detail))
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(44.0))
            .radius(RADIUS_MD)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.attention_activate(&item_key))
            .child(El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, muted()))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(34.0))
                    .gap(0.0)
                    .justify(Justify::Center)
                    .child(fixed_label_medium(&title, FS_BODY, fg_text(), 18.0))
                    .child(fixed_label(&detail, FS_TINY, muted(), 16.0)),
            );
        children.push(el);
    }
    status_popover(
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
