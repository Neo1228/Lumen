//! Host for the full pages that open over the main card (Stats, Session history, Artifacts,
//! Skills): header with close button, clipped scroll body and scrollbar thumb.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{PageKind, State};
use crate::view::i18n::{align_start, tr, tr_args};
use crate::view::prelude::*;
use crate::view::theme::{
    FS_SMALL, RADIUS_MD, canvas, divider, edges, fg_text, frame_divider, muted,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    scroll_thumb, spacer, thumb_len,
};

const PAGE_HEADER_H: f32 = 51.0;

/// The open page covering the centre card, if any.
pub(in crate::view) fn page_overlay(state: &State, _width: f32, height: f32) -> Option<El> {
    let kind = state.page()?;
    let widths = state.layout_widths();
    let page_w = widths.main.max(320.0);
    let menu_h = crate::view::app_menu::menu_bar_height(state);
    let page_h = (height - state.status_bar_h() - menu_h).max(220.0);
    let body_h = (page_h - PAGE_HEADER_H - 1.0).max(80.0);
    let pad_x = if page_w < 520.0 { 16.0 } else { 28.0 };
    let content_w = (page_w - pad_x * 2.0).clamp(220.0, 920.0);
    let (body, content_h) = match kind {
        PageKind::Stats => crate::view::stats::stats_body(state, content_w),
        PageKind::History => crate::view::history::history_body(state, content_w),
        PageKind::Artifacts => crate::view::artifacts::artifacts_body(state, content_w),
        PageKind::Skills => crate::view::skills::skills_body(state, content_w),
        PageKind::Automations => crate::view::automations::automations_body(state, content_w),
        PageKind::Dashboard => crate::view::dashboard::dashboard_body(state, content_w),
        PageKind::Orchestration => crate::view::orchestration::orchestration_body(state, content_w),
        PageKind::Mobile => crate::view::mobile::mobile_body(state, content_w),
        PageKind::Plugin => crate::view::plugin_page::plugin_body(state, content_w),
    };
    let total_h = content_h.max(body_h);
    state.report_page_extent(total_h, body_h);
    let max_scroll = (total_h - body_h).max(0.0);
    let offset = state.page_scroll().clamp(0.0, max_scroll);
    let inner = row()
        .size(Size::Fixed(page_w), Size::Fixed(total_h))
        .justify(Justify::Center)
        .align(align_start())
        .child(body);
    let mut viewport = col()
        .size(Size::Fixed(page_w), Size::Fixed(body_h))
        .clip()
        .child(inner.absolute(0.0, -offset));
    if max_scroll > 0.0 {
        let thumb_h = thumb_len(body_h, body_h, total_h);
        let thumb_y = (body_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            page_w - 12.0,
            0.0,
            body_h,
            thumb_h,
            thumb_y,
        ));
    }
    let header = page_header(state, kind, page_w);
    let surface = col()
        .key(format!("page.surface.{}", kind.key()))
        .role("dialog")
        .label(kind.title())
        .size(Size::Fixed(page_w), Size::Fixed(page_h))
        .fill(canvas())
        .border(frame_divider(), 1.0)
        .radius_corners([0.0, 0.0, 0.0, 0.0])
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(viewport);
    // While a dialog is open over the page, the page drops to the base layer so the dialog's
    // opaque fill and text paint over it in the overlay pass.
    let modal_open = state.automation_editor_open()
        || state.automation_delete_target().is_some()
        || state.skills_install_is_open()
        || state.skills_share_path_open().is_some();
    Some(
        surface
            .absolute(widths.rail + widths.sidebar, menu_h)
            .layer(if modal_open { 0 } else { 1 }),
    )
}

fn page_header(state: &State, kind: PageKind, page_w: f32) -> El {
    let close_key = format!("page.close.{}", kind.key());
    let hovered = is_hovered(state, &close_key);
    let title = match kind {
        PageKind::Automations => tr("automations.title"),
        PageKind::Dashboard => tr("dashboard.title"),
        PageKind::Orchestration => tr("orchestration.title"),
        PageKind::Mobile => tr("settings_a.mobile_page.page_title"),
        PageKind::Plugin => state
            .plugin_surface_view()
            .map_or_else(|| kind.title().to_owned(), |view| view.title),
        _ => kind.title().to_owned(),
    };
    let close = row()
        .button(
            close_key.clone(),
            tr_args("pages.close", &[("page", Arg::Str(&title))]),
        )
        .size(Size::Fixed(28.0), Size::Fixed(28.0))
        .radius(RADIUS_MD)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(|s: &mut State| s.close_open_page())
        .child(El::icon(
            icons::svg(AppIcon::Close),
            14.0,
            if hovered { fg_text() } else { muted() },
        ));
    // Page header: 15px semibold title at the 24px gutter, actions at the far right, on the page
    // surface itself (no tinted band), 51px plus the hairline below.
    row()
        .key(format!("page.header.{}", kind.key()))
        .size(Size::Fixed(page_w), Size::Fixed(PAGE_HEADER_H))
        .padding(edges(24.0, 0.0, 24.0, 0.0))
        .gap(12.0)
        .align(Align::Center)
        .child(fixed_label_semibold(&title, 15.0, fg_text(), 22.0))
        .child(spacer())
        .then_if(kind == PageKind::Skills, |el| {
            let share = tr("settings_a.skills.share_action");
            el.child(
                row()
                    .button("page.skills.refresh", tr("skills.refresh"))
                    .size(Size::Fixed(32.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .center()
                    .on_press(|s: &mut State| {
                        s.refresh_skills();
                        s.skills_check_updates();
                    })
                    .child(El::icon(icons::svg(AppIcon::Refresh), 14.0, fg_text())),
            )
            .child(
                row()
                    .button("page.skills.share", share.clone())
                    .size(Size::Fixed(122.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .center()
                    .gap(6.0)
                    .on_press(|s: &mut State| {
                        let _ = s.skills_share_current();
                    })
                    .child(El::icon(icons::svg(AppIcon::Link), 14.0, fg_text()))
                    .child(fixed_label_medium(&share, FS_SMALL, fg_text(), 17.0)),
            )
            .child(
                row()
                    .button("page.skills.more", tr("shell.rail.more"))
                    .size(Size::Fixed(32.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(divider(), 1.0)
                    .center()
                    .on_press(|s: &mut State| {
                        s.show_settings_pane(crate::state::SettingsPane::Skills);
                    })
                    .child(El::icon(icons::svg(AppIcon::Ellipsis), 16.0, fg_text())),
            )
            .child(
                row()
                    .button("page.skills.install", tr("settings_a.skills.install_link"))
                    .size(Size::Fixed(150.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .fill(t().primary)
                    .center()
                    .gap(6.0)
                    .on_press(|s: &mut State| s.skills_install_open())
                    .child(El::icon(
                        icons::svg(AppIcon::Plus),
                        14.0,
                        t().primary_foreground,
                    ))
                    .child(fixed_label_medium(
                        &tr("settings_a.skills.install_link"),
                        FS_SMALL,
                        t().primary_foreground,
                        17.0,
                    )),
            )
        })
        .then_if(kind != PageKind::Skills, |el| el.child(close))
}

/// Small pill button used by the page toolbars.
/// Width a pill needs for `label`: never narrower than `min`, so a longer translation grows the pill.
pub(super) fn pill_width(label: &str, min: f32) -> f32 {
    min.max(crate::view::widgets::badge_pill_width(
        label, FS_SMALL, true, 12.0, false,
    ))
}

pub(super) fn pill_button(state: &State, label: &str, key: &str, width: f32, active: bool) -> El {
    pill_button_capped(state, label, key, width, f32::INFINITY, active)
}

/// `pill_button` that never grows past `cap`: a longer label ends in an ellipsis instead.
pub(super) fn pill_button_capped(
    state: &State,
    label: &str,
    key: &str,
    width: f32,
    cap: f32,
    active: bool,
) -> El {
    let hovered = is_hovered(state, key);
    let width = pill_width(label, width).min(cap.max(32.0)).floor();
    let shown = crate::view::text::fit_text(label, FS_SMALL, (width - 16.0).max(24.0), false);
    let color = if active || hovered {
        fg_text()
    } else {
        muted()
    };
    let mut el = row()
        .button(key.to_owned(), label.to_owned())
        .pressed(active)
        .access(lumen_framework::AccessInfo::default().with_pressed(active))
        .size(Size::Fixed(width.max(32.0)), Size::Fixed(26.0))
        .fill(if active {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(
            if active {
                Color::TRANSPARENT
            } else {
                divider()
            },
            1.0,
        )),
        12.0,
        26.0,
        RADIUS_MD,
        width,
        None,
    )
    .button(key.to_owned(), label.to_owned())
    .pressed(active)
    .access(lumen_framework::AccessInfo::default().with_pressed(active))
}

/// Thin horizontal bar used by the page charts (no gradients, plain rounded rects).
pub(super) fn bar(fill_w: f32, height: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(fill_w.max(0.0)), Size::Fixed(height))
        .fill(color)
        .radius(2.0)
}

/// One pill of a page toolbar.
pub(super) struct ToolPill {
    pub label: String,
    pub key: String,
    /// Least width; a longer label grows the pill until the toolbar runs out of room.
    pub min: f32,
    pub active: bool,
    pub press: std::rc::Rc<dyn Fn(&mut State)>,
    /// Sits after the note, at the right edge.
    pub trailing: bool,
}

impl ToolPill {
    pub(super) fn new(
        label: impl Into<String>,
        key: impl Into<String>,
        min: f32,
        active: bool,
        press: impl Fn(&mut State) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            key: key.into(),
            min,
            active,
            press: std::rc::Rc::new(press),
            trailing: false,
        }
    }

    pub(super) fn trailing(mut self) -> Self {
        self.trailing = true;
        self
    }
}

/// Narrowest a toolbar pill shrinks to (its label then ends in an ellipsis).
const TOOL_PILL_FLOOR: f32 = 40.0;
const TOOLBAR_GAP: f32 = 8.0;
/// Least width worth giving the trailing note.
const TOOLBAR_NOTE_MIN: f32 = 48.0;

/// A page toolbar: pills left to right, then a flexible trailing `note`. When the width runs
/// short the note ellipsises (or drops) first, then the widest pills shrink.
pub(super) fn pill_toolbar(
    state: &State,
    key: &str,
    width: f32,
    height: f32,
    pills: Vec<ToolPill>,
    note: Option<(String, f32, Color, f32)>,
) -> El {
    let mut widths: Vec<f32> = pills
        .iter()
        .map(|pill| pill_width(&pill.label, pill.min))
        .collect();
    // Pills plus the spacer between the leading and trailing groups, one gap apart.
    let gaps = TOOLBAR_GAP * pills.len() as f32;
    let used = widths.iter().sum::<f32>() + gaps;
    // The note takes one more child (and gap).
    let note_room = width - used - TOOLBAR_GAP;
    let note_el = note.and_then(|(text, size, color, h)| {
        if note_room < TOOLBAR_NOTE_MIN {
            return None;
        }
        let shown = crate::view::text::fit_text(&text, size, note_room, false);
        Some(fixed_label(&shown, size, color, h))
    });
    let mut excess = used - width;
    while excess > 0.0 {
        let widest = widths
            .iter()
            .enumerate()
            .filter(|(_, w)| **w > TOOL_PILL_FLOOR)
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(index, _)| index);
        let Some(index) = widest else {
            break;
        };
        let cut = excess.min(widths[index] - TOOL_PILL_FLOOR).ceil();
        widths[index] -= cut;
        excess -= cut;
    }
    let mut bar = row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(height))
        .align(Align::Center)
        .gap(TOOLBAR_GAP);
    let mut leading = Vec::new();
    let mut trailing = Vec::new();
    for (pill, pill_w) in pills.into_iter().zip(widths) {
        let press = pill.press;
        let el = pill_button_capped(state, &pill.label, &pill.key, pill.min, pill_w, pill.active)
            .on_press(move |s: &mut State| press(s));
        if pill.trailing {
            trailing.push(el);
        } else {
            leading.push(el);
        }
    }
    bar = bar.children(leading).child(spacer());
    if let Some(note) = note_el {
        bar = bar.child(note);
    }
    bar.children(trailing)
}

#[cfg(test)]
mod pill_tests {
    use super::pill_width;

    #[test]
    fn pill_never_shrinks_below_its_minimum_and_grows_with_the_label() {
        assert!(pill_width("Go", 52.0) >= 52.0);
        let short = pill_width("Delete", 0.0);
        let long = pill_width("Delete every selected session", 0.0);
        assert!(long > short);
        assert!(pill_width("Delete every selected session", 20.0) >= long);
    }
}
