//! The paired clients section under the list.

use crate::icons::{self, AppIcon};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, short_time_ago};
use crate::view::theme::ICON_MD;
use crate::view::theme::{FS_BODY, FS_SMALL, FS_CAPTION, edges, fg_text, muted};
use crate::view::theme::{SPACE_MD, SPACE_SM, SPACE_LG, SPACE_XS};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT};

/// Paired clients section at the end of the Activity page: phones/devices paired through the
/// companion server, newest seen first, or a short hint when none are paired.
pub(super) fn paired_clients_section(state: &State, content_w: f32, now: u64) -> (El, f32) {
    let devices = state.settings_ui().mobile().devices();
    let header_h = 30.0;
    let mut rows: Vec<El> = Vec::new();
    let mut height = header_h;
    let title = tr("inbox.paired.title");
    let count_text = tr_args("inbox.paired.count", &[("n", Arg::Usize(devices.len()))]);
    rows.push(
        row()
            .key("inbox.paired.header")
            .size(Size::Grow(1.0), Size::Fixed(header_h))
            .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
            .align(Align::Center)
            .gap(SPACE_SM)
            .child(fixed_label_semibold(&title, FS_SMALL, fg_text(), LINE_H_SMALL))
            .child(fixed_label(&count_text, FS_CAPTION, muted(), LINE_H_SMALL)),
    );
    if devices.is_empty() {
        rows.push(
            row()
                .key("inbox.paired.empty")
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&tr("inbox.paired.empty"), FS_SMALL, content_w - 8.0, false),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        );
        height += 24.0;
        if let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            "inbox.paired.open_pane",
            &tr("inbox.paired.empty"),
            24.0,
        ) {
            rows.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                    .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                    .align(Align::Center)
                    .child(open),
            );
            height += 28.0;
        }
    } else {
        let mut sorted: Vec<_> = devices.iter().collect();
        sorted.sort_by_key(|device| std::cmp::Reverse(device.last_seen_unix));
        for (index, device) in sorted.into_iter().enumerate() {
            let seen = if device.last_seen_unix == 0 {
                tr("inbox.paired.never_seen")
            } else {
                short_time_ago(device.last_seen_unix, now)
            };
            let age_w = 56.0;
            rows.push(
                row()
                    .key(format!("inbox.paired.device.{index}"))
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                    .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                    .align(Align::Center)
                    .gap(SPACE_MD)
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(fixed_label_medium(
                        &fit_text(&device.name, FS_BODY, content_w - age_w - 64.0, false),
                        FS_BODY,
                        fg_text(),
                        LINE_H_BODY,
                    ))
                    .child(spacer())
                    .child(fixed_label(&seen, FS_CAPTION, muted(), LINE_H_SMALL)),
            );
            height += 28.0;
        }
    }
    let box_h = height + 16.0;
    let section = col()
        .key("inbox.paired")
        .role("region")
        .label(title)
        .size(Size::Grow(1.0), Size::Fixed(box_h))
        .padding(edges(0.0, SPACE_LG, 0.0, SPACE_XS))
        .gap(0.0)
        .children(rows);
    (section, box_h)
}
