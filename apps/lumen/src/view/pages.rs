//! Host for the full pages that open over the main card (Stats, Session history, Artifacts,
//! Skills): header with close button, clipped scroll body and scrollbar thumb.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{PageKind, State};
use crate::view::i18n::{align_start, tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::rail::{HistoryDir, history_button};
use crate::view::theme::RADIUS_XXS;
use crate::view::theme::{
    FS_SMALL, RADIUS_MD, canvas, divider, edges, fg_text, frame_divider, muted,
};
use crate::view::theme::{ICON_LG, ICON_MD};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    scroll_thumb, spacer, thumb_len,
};

const PAGE_HEADER_H: f32 = 51.0;
/// Gap between the page header's hairline and the first control of the page.
pub(in crate::view) const PAGE_BODY_TOP: f32 = 16.0;

/// The open page covering the centre card, if any.
pub(in crate::view) fn page_overlay(state: &State, _width: f32, height: f32) -> Option<El> {
    // Inbox, Tasks and Settings are laid out in the centre slot itself.
    let kind = state.page().filter(|kind| !kind.hosts_itself())?;
    let widths = state.layout_widths();
    let page_w = widths.main.max(320.0);
    let menu_h = crate::view::app_menu::menu_bar_height(state);
    let page_h = (height - state.status_bar_h() - menu_h).max(220.0);
    // The header, its hairline and the surface's own bottom edge: scrolled cards stop above it.
    let body_h = (page_h - PAGE_HEADER_H - 2.0).max(80.0);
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
        PageKind::Evidence => crate::view::evidence::evidence_body(state, content_w),
        PageKind::Inbox | PageKind::Tasks | PageKind::Settings => return None,
    };
    // Every page starts its first control `PAGE_BODY_TOP` under the header hairline. Some bodies
    // open with a row that already centres its control lower, so only the rest is added here.
    let top = PAGE_BODY_TOP
        - match kind {
            PageKind::Dashboard => 12.0,
            PageKind::Stats | PageKind::Evidence => 6.0,
            PageKind::Artifacts => 5.0,
            PageKind::Skills => 3.0,
            PageKind::History => 2.0,
            _ => 0.0,
        };
    let total_h = (content_h + top).max(body_h);
    state.report_page_extent(total_h, body_h);
    let max_scroll = (total_h - body_h).max(0.0);
    // A keyboard move to a row outside the viewport scrolls just far enough to show it.
    if let Some(key) = state.take_page_reveal()
        && let Some((_, y, _, h)) = crate::view::field::key_rect(&body, &key)
    {
        let (above, below) = (top + y - 8.0, top + y + h + 8.0 - body_h);
        let current = state.page_scroll().clamp(0.0, max_scroll);
        state.report_page_scroll(current.max(below).min(above).clamp(0.0, max_scroll));
    }
    let offset = state.page_scroll().clamp(0.0, max_scroll);
    if kind == PageKind::Mobile
        && let Some((x, y, w, h)) =
            crate::view::field::key_rect(&body, crate::view::mobile_screen::SCREEN_KEY)
    {
        // The body is centred under the header, scrolled by `offset`.
        let body_w = match body.style.width {
            Size::Fixed(body_w) => body_w,
            _ => page_w,
        };
        state.report_emulator_screen(
            widths.rail + widths.sidebar + ((page_w - body_w) / 2.0).max(0.0) + x,
            menu_h + PAGE_HEADER_H + 1.0 + y - offset,
            w,
            h,
        );
    }
    let inner = row()
        .size(Size::Fixed(page_w), Size::Fixed(total_h))
        .justify(Justify::Center)
        .align(align_start())
        .child(body);
    let mut viewport = col()
        .key("page.body")
        .size(Size::Fixed(page_w), Size::Fixed(body_h))
        .clip()
        .child(inner.absolute(0.0, top - offset));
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
        .label(crate::state::i18n::tr_source(kind.title()))
        .size(Size::Fixed(page_w), Size::Fixed(page_h))
        .fill(canvas())
        .border(frame_divider(), 1.0)
        .radius_corners([0.0, 0.0, 0.0, 0.0])
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(viewport);
    Some(
        surface
            .absolute(widths.rail + widths.sidebar, menu_h)
            .layer(1),
    )
}

/// Back and forward over every destination and chat, shared by all page headers.
pub(in crate::view) fn history_pair(state: &State) -> El {
    row()
        .size(Size::Fixed(48.0), Size::Fixed(24.0))
        .align(Align::Center)
        .child(history_button(state, HistoryDir::Back))
        .child(history_button(state, HistoryDir::Forward))
}

/// A page that lays itself out (Inbox, Tasks) under the shared page header; `body` gets the
/// height the header leaves.
pub(in crate::view) fn routed_page(
    state: &State,
    kind: PageKind,
    width: f32,
    height: f32,
    body: impl FnOnce(f32) -> El,
) -> El {
    let body_h = (height - PAGE_HEADER_H - 1.0).max(80.0);
    col()
        .key(format!("page.surface.{}", kind.key()))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(canvas())
        .clip()
        .child(page_header(state, kind, width))
        .child(hairline(divider(), 1.0))
        .child(body(body_h))
}

fn page_header(state: &State, kind: PageKind, page_w: f32) -> El {
    let close_key = format!("page.close.{}", kind.key());
    let hovered = is_hovered(state, &close_key);
    let title = match kind {
        PageKind::Automations => tr("automations.title"),
        PageKind::Dashboard => tr("dashboard.title"),
        PageKind::Orchestration => tr("orchestration.title"),
        PageKind::Mobile => tr("settings_a.mobile_page.page_title"),
        PageKind::Plugin => state.plugin_surface_view().map_or_else(
            || crate::state::i18n::tr_source(kind.title()),
            |view| view.title,
        ),
        _ => crate::state::i18n::tr_source(kind.title()),
    };
    let close = crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &close_key.clone(),
            &tr_args("pages.close", &[("page", Arg::Str(&title))]),
            icons::svg(AppIcon::Close),
        )
        .size(28.0)
        .icon_size(ICON_MD)
        .ink(if hovered { fg_text() } else { muted() })
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD),
        |s: &mut State| s.close_open_page(),
    );
    // Page header: 15px semibold title at the 24px gutter, actions at the far right, on the page
    // surface itself (no tinted band), 51px plus the hairline below.
    row()
        .key(format!("page.header.{}", kind.key()))
        .size(Size::Fixed(page_w), Size::Fixed(PAGE_HEADER_H))
        .padding(edges(24.0, 0.0, 24.0, 0.0))
        .gap(12.0)
        .align(Align::Center)
        .child(history_pair(state))
        .child(
            row()
                .heading(1)
                .label(title.clone())
                .child(fixed_label_semibold(&title, 15.0, fg_text(), 22.0)),
        )
        .child(spacer())
        .then_if(kind == PageKind::Skills, |el| {
            let new = tr("ui_polish.skills.new");
            let new_w = (crate::view::text::text_width_px(&new, FS_SMALL, true) + 56.0).ceil();
            el.child(
                crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "page.skills.refresh",
                        &tr("skills.refresh"),
                        icons::svg(AppIcon::Refresh),
                    )
                    .size(32.0)
                    .icon_size(ICON_MD)
                    .ink(fg_text())
                    .radius(RADIUS_MD),
                    |s: &mut State| {
                        s.refresh_skills();
                        s.skills_check_updates_task();
                    },
                )
                .border(divider(), 1.0),
            )
            .child(
                crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "page.skills.more",
                        &tr("shell.rail.more"),
                        icons::svg(AppIcon::Ellipsis),
                    )
                    .size(32.0)
                    .icon_size(ICON_LG)
                    .ink(fg_text())
                    .radius(RADIUS_MD),
                    |s: &mut State| {
                        s.show_settings_anchor(crate::state::SettingsPane::Sharing, "share-allow");
                    },
                )
                .border(divider(), 1.0),
            )
            // One primary: New skill, New command and Install from link live in its menu.
            .child(
                crate::view::widgets::press::Pressable::new("page.skills.new", new.clone())
                    .rest(t().primary)
                    .build(
                        row()
                            .size(Size::Fixed(new_w), Size::Fixed(32.0))
                            .radius(RADIUS_MD)
                            .center()
                            .gap(6.0)
                            .child(El::icon(
                                icons::svg(AppIcon::Plus),
                                ICON_MD,
                                t().primary_foreground,
                            ))
                            .child(fixed_label_medium(
                                &new,
                                FS_SMALL,
                                t().primary_foreground,
                                17.0,
                            )),
                        |s: &mut State| s.open_row_menu("page.skills.new"),
                    )
                    .access(lumen_framework::AccessInfo::default().with_menu_popup())
                    .hover_wash(state),
            )
        })
        .child(close)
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
    // Round the natural width up: rounding it down cuts the last letter into an ellipsis.
    let width = pill_width(label, width)
        .ceil()
        .min(cap.max(32.0).floor())
        .max(32.0);
    // Fitted with the weight the pill paints: a bold budget would cut a label that fits.
    let shown = crate::view::text::fit_text_weight(
        label,
        FS_SMALL,
        (width - 24.0).max(12.0),
        lumen_framework::FontWeight::Medium,
    );
    let color = if active || hovered {
        fg_text()
    } else {
        muted()
    };
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(crate::view::widgets::badge_pill_sized(
            &shown,
            FS_SMALL,
            true,
            color,
            if active {
                t().accent
            } else {
                Color::TRANSPARENT
            },
            Some((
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
        ))
        .pressed(active)
        .access(lumen_framework::AccessInfo::default().with_pressed(active))
}

/// Thin horizontal bar used by the page charts (no gradients, plain rounded rects).
pub(super) fn bar(fill_w: f32, height: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(fill_w.max(0.0)), Size::Fixed(height))
        .fill(color)
        .radius(RADIUS_XXS)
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
        .map(|pill| pill_width(&pill.label, pill.min).ceil())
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
