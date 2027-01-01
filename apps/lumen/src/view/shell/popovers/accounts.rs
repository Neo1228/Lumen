//! The accounts popover.

use super::*;
use crate::theme_tokens::SPACE_MD;
use crate::view::theme::{
    ALPHA_TINT, CONTROL_LARGE, FS_BODY, FS_CAPTION, ICON_MD, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD,
    ROW_DETAIL_H, TEXT_PAIR_H, fg_text, muted,
};
use crate::view::widgets::inline_empty;

pub(super) fn accounts_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 296.0;
    let rows = state.accounts_view();
    let inner = PANEL_W - 2.0 * PAD;
    let mut children = Vec::new();
    if rows.is_empty() {
        children.push(
            row()
                .key("accounts.empty")
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                .child(inline_empty(&tr("shell.popovers.no_accounts"), "", inner)),
        );
    }
    for account in rows {
        let id = account.id.clone();
        let detail = fit_text(
            &format!("{} · {}", account.base_host, account.default_model),
            FS_CAPTION,
            (inner - 16.0 - 14.0 - 8.0).max(40.0),
            false,
        );
        let el = row()
            .key(format!("accounts.row.{}", account.id))
            .role("menuitemradio")
            .label(tr_args(
                "shell.popovers.name_detail",
                &[
                    ("name", Arg::Str(&account.name)),
                    ("detail", Arg::Str(&detail)),
                ],
            ))
            .checked(account.active)
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(ROW_DETAIL_H))
            .radius(RADIUS_MD)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .fill(if account.active {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.accounts_select(&id);
                s.close_nav_overlay();
            })
            .child(if account.active {
                El::icon(icons::svg(AppIcon::Check), ICON_MD, fg_text())
            } else {
                row().size(Size::Fixed(14.0), Size::Fixed(14.0))
            })
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                    .gap(0.0)
                    .justify(Justify::Center)
                    .child(fixed_label_medium(
                        &account.name,
                        FS_BODY,
                        fg_text(),
                        LINE_H_BODY,
                    ))
                    .child(fixed_label(&detail, FS_CAPTION, muted(), LINE_H_SMALL)),
            );
        children.push(el);
    }
    // The account rows are the items of one menu.
    let count = children.len();
    let body_h = count as f32 * 44.0;
    if count > 0 {
        children = vec![
            col()
                .key("accounts.menu")
                .role("menu")
                .label(tr("shell.status.accounts_title"))
                .size(Size::Fixed(inner), Size::Fixed(body_h))
                .children(children),
        ];
    }
    // Opened by the avatar at the foot of the rail; without the rail, by the status bar.
    let rail = state.layout_widths().rail;
    status_popover(
        state,
        (rail > 0.0).then_some(rail + 2.0),
        "accounts.panel",
        &tr("shell.status.accounts_title"),
        &state.account_active_name(),
        PANEL_W,
        body_h,
        width,
        height,
        children,
    )
}
