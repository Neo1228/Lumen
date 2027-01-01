//! The bot templates dialog: search, category chips, the template list and a detail pane with
//! what the template does first and what it comes with.

use crate::icons::{self, AppIcon};
use crate::state::bots::{Category, Template};
use crate::state::{SettingsField, TemplatesUi};
use crate::view::bot_avatar::avatar;
use crate::view::dialog_scroll::{Fitted, content_height, fit_panel};
use crate::view::prelude::*;
use crate::view::settings::fields::text_field;
use crate::view::settings::i18n::{lang, tr};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, control_border, divider, edges, fg_text, muted, select_fill};
use crate::view::theme::{FS_CAPTION, FS_TITLE, ICON_LG, ICON_MD, ICON_SM, RADIUS_XS};
use crate::view::theme::{RADIUS_LG};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::{ButtonVariant, footer_button};
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    is_hovered, modal_overlay, scrim, scroll_thumb, thumb_len,
};

mod detail;
mod dialog;
mod list;
use detail::detail_pane;
use dialog::header_button;
pub(in crate::view) use dialog::{
    bots_import_overlay, bots_new_overlay, bots_share_overlay, bots_templates_overlay,
};
use list::{header, list_pane};
use crate::view::theme::{SPACE_3XL, SPACE_XL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

const PANEL_W: f32 = 1080.0;
const PANEL_MAX_H: f32 = 780.0;
const HEADER_H: f32 = 60.0;
const DETAIL_W: f32 = 400.0;
const PAD: f32 = SPACE_3XL;
/// Space above the search field and below it before the chips.
const LIST_PAD_TOP: f32 = SPACE_XL;
const ROW_H: f32 = 52.0;
const HEAD_H: f32 = CONTROL_COMPACT;
const CHIP_H: f32 = CONTROL_COMPACT;
const SEARCH_H: f32 = CONTROL_LARGE;
/// Space above the list: padding, search, gap, chips, gap.
/// Space between the chip row and the first list heading.
const CHIPS_GAP: f32 = 15.5;
const LIST_TOP: f32 = LIST_PAD_TOP + SEARCH_H + 8.0 + CHIP_H + CHIPS_GAP;

/// The template's own Korean text, or the catalog's wording of the English text.
fn pick(en: &'static str, ko: &'static str) -> String {
    if lang() == crate::state::Language::Ko {
        ko.to_owned()
    } else {
        tr(en)
    }
}

fn name(template: &Template) -> String {
    pick(template.name, template.name_ko)
}

fn summary(template: &Template) -> String {
    pick(template.summary, template.summary_ko)
}

fn first(template: &Template) -> String {
    pick(template.first, template.first_ko)
}

fn preview_lines(template: &Template) -> [String; 2] {
    [0, 1].map(|line| pick(template.preview[line], template.preview_ko[line]))
}

fn category_label(category: Category) -> String {
    pick(category.label(), category.label_ko())
}
