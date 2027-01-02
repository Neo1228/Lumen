//! Shared leaf widgets, one module per kind; the hairline, spacers and [`ElExt`] live here.

pub(in crate::view) mod bare_segments;
pub(in crate::view) mod blob;
mod buttons;
mod cards;
pub(in crate::view) mod chip;
pub(in crate::view) mod controls;
pub(in crate::view) mod drag;
pub(in crate::view) mod enter;
pub(in crate::view) mod feedback;
pub(in crate::view) mod forms;
pub(in crate::view) mod frame;
pub(in crate::view) mod inline_edit;
pub(in crate::view) mod keys;
mod labels;
mod link;
pub(in crate::view) mod list_row;
mod marks;
pub(in crate::view) mod menu;
mod overlay;
pub(in crate::view) mod press;
mod rows;
mod scroll;
mod segmented;
mod spinner;
mod states;
pub(in crate::view) mod surfaces;
mod tabs;
pub(in crate::view) mod text_area;
pub(in crate::view) mod tooltip;
pub(in crate::view) mod warning_strip;

pub(super) use buttons::{
    TextButtonTone, column_width, ghost_hover_fill, ghost_svg_button, hit_target, icon_button,
    icon_pill_button, msg_action_button, msg_action_button_toned, responsive_actions, small_button,
    small_button_with_icon, text_button, text_button_icon, text_button_metrics, xs_button,
    xs_button_width,
};
pub(super) use cards::prompt_card;
pub(super) use forms::{SEARCH_BOX_H, input_frame, search_box, search_frame};
pub(super) use labels::{
    badge_pill, badge_pill_glyph, badge_pill_sized, badge_pill_width, clamped_paragraph,
    fitted_line, fixed_label, fixed_label_medium, fixed_label_semibold, keycap, line_label,
    line_label_medium, line_label_semibold, paragraph, sized_label, text_line,
};
#[allow(unused_imports, reason = "the conversion groups add the call sites")]
pub(super) use link::TextLink;
pub(super) use marks::{dashed_outline, dot, worker_dock_dot_grid};
pub(super) use overlay::{
    dialog_surface, elevate, lift, modal_overlay, overlay_root, pane_focus_rim, popover_surface,
    popover_surface_on, scrim, workspace_reveal_glow,
};
pub(super) use rows::{META_TOGGLE_H, choice_row, meta_toggle, section_header};
#[allow(unused_imports, reason = "the conversion groups add the call sites")]
pub(super) use rows::{radio_row, radio_row_disabled};
pub(super) use scroll::{ScrollThumb, scroll_thumb, thumb_len};
pub(super) use segmented::{
    SWITCH_W, checkbox, segment_group, segment_group_height, segment_group_locked,
    segment_group_natural_width, switch_control, switch_control_disabled, switch_control_with,
};
pub(super) use spinner::{disclosure_chevron, loading_spinner, progress_fill, working_spinner};
pub(super) use states::{empty_state, inline_empty, loading_pane, loading_row, panel_note};
pub(super) use surfaces::{DialogScaffold, group_card, shadow_card};
pub(crate) use tabs::tab_keys;
#[allow(unused_imports, reason = "the conversion groups add the call sites")]
pub(super) use tabs::{TabItem, tab_bar};

use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::theme::ALPHA_HOVER;

pub(super) fn is_hovered(state: &State, key: &str) -> bool {
    state.input().hovered == Some(key)
}

pub(super) fn hairline(color: Color, height: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(height)).fill(color)
}

pub(super) trait ElExt {
    fn then_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self
    where
        Self: Sized;
    /// Keyed, labelled, focusable `button` role.
    fn button(self, key: impl Into<String>, label: impl Into<String>) -> Self;
    /// Pointer feedback for a hand-built pressable: a wash over the element's own fill while
    /// its key is hovered. Call it after `key` and `fill`.
    fn hover_wash(self, state: &State) -> Self;
}

impl ElExt for El {
    fn then_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }

    fn button(self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .control()
    }

    fn hover_wash(self, state: &State) -> Self {
        if !self
            .key
            .as_deref()
            .is_some_and(|key| is_hovered(state, key))
        {
            return self;
        }
        let wash = fg_u8(ALPHA_HOVER);
        let fill = match self.style.fill {
            Some(base) if base.a == u8::MAX => crate::view::theme::over(wash, base),
            Some(base) if base.a > 0 => {
                Color::rgba(base.r, base.g, base.b, base.a.saturating_add(ALPHA_HOVER))
            }
            _ => wash,
        };
        self.fill(fill)
    }
}

pub(super) fn spacer() -> El {
    row().size(Size::Grow(1.0), Size::Grow(1.0))
}

pub(super) fn blank(height: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(height))
}

#[cfg(test)]
mod new_widgets_tests;

#[cfg(test)]
mod align_tests {
    use super::*;
    use crate::theme_tokens::set_dark;
    use crate::view::theme::FS_CAPTION;
    use crate::view::theme::fg_text;
    use crate::view::widgets::labels::text_line_height;

    #[test]
    fn badge_pill_has_symmetric_padding_and_measured_text() {
        set_dark(true);
        let pill = badge_pill(
            "Beta",
            FS_CAPTION,
            true,
            fg_text(),
            Color::TRANSPARENT,
            None,
            5.0,
            16.0,
            4.0,
            None,
        );
        assert_eq!(pill.style.align, Align::Center);
        assert_eq!(pill.style.justify, Justify::Center);
        assert_eq!(pill.style.padding.left, 5.0);
        assert_eq!(pill.style.padding.right, 5.0);
        assert_eq!(pill.style.padding.top, 0.0);
        assert_eq!(pill.style.padding.bottom, 0.0);
        let Size::Fixed(w) = pill.style.width else {
            panic!("pill width fixed");
        };
        let Size::Fixed(h) = pill.style.height else {
            panic!("pill height fixed");
        };
        assert_eq!(w, badge_pill_width("Beta", FS_CAPTION, true, 5.0, false));
        let child = &pill.children[0];
        let Size::Fixed(child_w) = child.style.width else {
            panic!("text width fixed");
        };
        let Size::Fixed(child_h) = child.style.height else {
            panic!("text height fixed");
        };
        assert!((child_w + 2.0 * 5.0 - w).abs() <= 1.0);
        let ratio = child_h / 10.0;
        assert!((1.3..=1.7).contains(&ratio), "line-height ratio {ratio}");
        assert!(child_h <= h);
    }

    #[test]
    fn text_button_reserves_equal_padding_and_fits_content() {
        for (label, font, min_w) in [
            ("Add site", 13.0, 64.0),
            ("Import", 13.0, 64.0),
            ("Re-import", 13.0, 64.0),
        ] {
            let (w, text_w) = text_button_metrics(label, font, min_w);
            assert!(w >= min_w);
            assert!(
                w - text_w >= 24.0 - 0.01,
                "{label}: width {w} text {text_w}"
            );
            assert!((w - text_w - 24.0).abs() <= 1.0 || w == min_w);
        }
    }

    #[test]
    fn responsive_actions_stacks_when_measured_widths_do_not_fit() {
        let make = || {
            vec![
                (88.0, row().size(Size::Fixed(88.0), Size::Fixed(28.0))),
                (64.0, row().size(Size::Fixed(64.0), Size::Fixed(28.0))),
            ]
        };
        let (_, wide_h) = responsive_actions(200.0, 6.0, 28.0, make());
        assert_eq!(wide_h, 28.0);
        let (_, narrow_h) = responsive_actions(120.0, 6.0, 28.0, make());
        assert_eq!(narrow_h, 62.0);
    }

    #[test]
    fn shared_controls_keep_four_sided_padding_and_line_height() {
        set_dark(true);
        let pill = badge_pill_sized(
            "Beta",
            FS_CAPTION,
            true,
            fg_text(),
            Color::TRANSPARENT,
            None,
            5.0,
            16.0,
            4.0,
            40.0,
            None,
        );
        assert_eq!(pill.style.padding.left, pill.style.padding.right);
        assert_eq!(pill.style.align, Align::Center);
        assert_eq!(pill.style.justify, Justify::Center);
        let Size::Fixed(h) = pill.style.height else {
            panic!("height");
        };
        let Size::Fixed(label_h) = pill.children[0].style.height else {
            panic!("label height");
        };
        assert!(label_h <= h);
        assert!((0.0..=(h - label_h) / 2.0 + 0.01).contains(&0.0));
        for (font, box_h) in [(10.0, 16.0), (12.0, 28.0), (14.0, 32.0)] {
            let line_h = text_line_height(font, box_h);
            let ratio = line_h / font;
            assert!((1.3..=1.7).contains(&ratio), "{font}/{box_h}: {ratio}");
            assert!(line_h <= box_h);
        }
    }
}
