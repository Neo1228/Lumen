//! The bot templates dialog: search, category chips, the template list and a detail pane with
//! what the template does first and what it comes with.

use crate::icons::{self, AppIcon};
use crate::state::bots::{Category, Template};
use crate::state::{SettingsField, TemplatesUi};
use crate::view::bot_avatar::avatar;
use crate::view::prelude::*;
use crate::view::settings::fields::text_field;
use crate::view::settings::i18n::{lang, tr};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, control_border, divider, edges, fg_text,
    muted, select_fill,
};
use crate::view::theme::{FS_TINY, FS_XL, ICON_LG, ICON_MD, ICON_SM, RADIUS_XS};
use crate::view::theme::{ICON_LG_PLUS, RADIUS_3XL};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    is_hovered, modal_overlay, scrim, scroll_thumb, thumb_len,
};

const PANEL_W: f32 = 1080.0;
const PANEL_MAX_H: f32 = 780.0;
const HEADER_H: f32 = 61.0;
const DETAIL_W: f32 = 400.0;
const PAD: f32 = 24.0;
/// Space above the search field (`pt-3.5`) and below it before the chips.
const LIST_PAD_TOP: f32 = 15.0;
const ROW_H: f32 = 52.0;
const HEAD_H: f32 = 24.0;
const CHIP_H: f32 = 24.0;
const SEARCH_H: f32 = 37.0;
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

pub(in crate::view) fn bots_templates_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.bots_templates().open {
        return None;
    }
    let panel_w = PANEL_W.min((width - 16.0).max(320.0));
    let panel_h = (height - 48.0).clamp(360.0, PANEL_MAX_H);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let body_h = panel_h - HEADER_H - 1.0;
    let detail_w = if panel_w < 760.0 { 0.0 } else { DETAIL_W };
    let list_w = panel_w - detail_w - if detail_w > 0.0 { 1.0 } else { 0.0 };
    let ui = state.bots_templates();
    let matches = state.bots_template_matches();
    let mut body = row().size(Size::Fixed(panel_w), Size::Fixed(body_h));
    body = body.child(list_pane(state, ui, &matches, list_w, body_h));
    if detail_w > 0.0 {
        body = body.child(
            col()
                .size(Size::Fixed(1.0), Size::Fixed(body_h))
                .fill(divider()),
        );
        let chosen = ui
            .selected
            .and_then(lumen_bots_find)
            .or_else(|| matches.first().copied());
        body = body.child(detail_pane(state, chosen, detail_w, body_h));
    }
    let panel = dialog_surface("bots.templates.dialog")
        .role("dialog")
        .label(tr("Bot templates"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(header(state, panel_w))
        .child(hairline(divider(), 1.0))
        .child(body);
    let scrim_el = scrim(
        "bots.templates.scrim",
        &tr("Close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.bots_close_templates(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

fn lumen_bots_find(id: &'static str) -> Option<&'static Template> {
    crate::state::bots::TEMPLATES
        .iter()
        .find(|template| template.id == id)
}

fn header_button(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let shown = tr(label);
    let text_w = text_width_px(&shown, FS_BODY, true) + 1.0;
    crate::view::widgets::press::Pressable::new(key, shown.clone())
        .rest(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(text_w + 14.0 + 8.0 + 24.0), Size::Fixed(36.0))
                .border(
                    control_border(),
                    if label == "Blank bot" { 1.0 } else { 0.0 },
                )
                .radius(RADIUS_MD)
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .child(El::icon(icons::svg(icon), ICON_LG, fg_text()))
                .child(
                    El::text(shown, FS_BODY, fg_text())
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                ),
            press,
        )
}

/// New bot dialog (BUI-74): draft note, picture slot, Name and Purpose fields, setup summary,
/// and a Cancel/Create footer. Width 480 (340 on narrow windows).
pub(in crate::view) fn bots_new_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.bots_new_open() {
        return None;
    }
    let panel_w = 480.0_f32.min((width - 48.0).max(340.0));
    let panel_h = 560.0_f32.min((height - 48.0).max(360.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let pad = 20.0_f32;
    let content_w = panel_w - pad * 2.0;
    let typed_name = state
        .settings_ui()
        .text(SettingsField::BotNewName)
        .trim()
        .to_owned();
    let title = tr("New bot");
    let close = crate::view::widgets::controls::dialog_close(
        state,
        "bots.new.close",
        &tr("Close"),
        |s: &mut State| s.bots_close_new(),
    );
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(56.0))
        .padding(edges(16.0, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(title.clone(), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
        )
        .child(close);
    let avatar_n = state.bots_new_avatar();
    let picture = crate::view::widgets::press::Pressable::new(
        "bots.new.picture",
        tr("settings_a.bot_new.picture"),
    )
    .rest(t().accent)
    .build(
        row()
            .size(Size::Fixed(48.0), Size::Fixed(48.0))
            .radius(RADIUS_3XL)
            .border(control_border(), 1.0)
            .center()
            .child(if avatar_n > 0 {
                avatar("new-bot", &format!("blob:{avatar_n:02}"), 40.0)
            } else {
                El::icon(icons::svg(AppIcon::Plus), ICON_LG_PLUS, muted())
            }),
        |s: &mut State| s.bots_cycle_new_avatar(),
    );
    let field_label = |label: &str| {
        El::text(label, FS_LABEL, fg_text())
            .medium()
            .size(Size::Fixed(content_w), Size::Fixed(18.0))
    };
    let field_row = |label: &str, field: SettingsField, placeholder: &str| {
        col()
            .size(Size::Fixed(content_w), Size::Fixed(62.0))
            .gap(4.0)
            .child(field_label(&tr(label)))
            .child(text_field(state, "", field, placeholder, content_w - 2.0))
    };
    let meta_row = |label: &str, value: &str| {
        row()
            .size(Size::Fixed(content_w), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(
                El::text(label.to_owned(), FS_LABEL, muted())
                    .size(Size::Grow(1.0), Size::Fixed(18.0)),
            )
            .child(El::text(value.to_owned(), FS_LABEL, fg_text()))
    };
    let body = col()
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h - 56.0 - 1.0))
        .padding(edges(16.0, pad, 12.0, pad))
        .gap(12.0)
        .child(
            El::text(tr("settings_a.bot_new.draft_note"), FS_LABEL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(18.0)),
        )
        .child(picture)
        .child(field_row(
            "settings_a.bot_new.name",
            SettingsField::BotNewName,
            "settings_a.bot_new.name_placeholder",
        ))
        .child(field_row(
            "settings_a.bot_new.purpose",
            SettingsField::BotNewPurpose,
            "settings_a.bot_new.purpose_placeholder",
        ))
        .child(meta_row(&tr("settings_a.bot_new.agent"), &tr("Auto")))
        .child(meta_row(
            &tr("settings_a.bot_new.host"),
            &tr("settings_a.bot_new.host_this"),
        ))
        .child(meta_row(
            &tr("settings_a.bot_new.default_chat"),
            &tr("settings_a.bot_new.home_chat"),
        ))
        .child(meta_row(
            &tr("settings_a.bot_new.project"),
            &tr("settings_a.bot_new.no_project"),
        ))
        .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
        .child(if typed_name.is_empty() {
            El::text(tr("settings_a.bot_new.create_hint"), FS_SMALL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(18.0))
        } else {
            row().size(Size::Fixed(content_w), Size::Fixed(18.0))
        })
        .child(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(36.0))
                .align(Align::Center)
                .justify(Justify::End)
                .gap(8.0)
                .child(
                    crate::view::widgets::press::Pressable::new("bots.new.cancel", tr("Cancel"))
                        .build(
                            row()
                                .size(Size::Fixed(84.0), Size::Fixed(32.0))
                                .radius(RADIUS_MD)
                                .border(control_border(), 1.0)
                                .center()
                                .child(El::text(tr("Cancel"), FS_BODY, fg_text())),
                            |s: &mut State| s.bots_close_new(),
                        ),
                )
                .child(
                    crate::view::widgets::press::Pressable::new("bots.new.create", tr("Create"))
                        .rest(t().primary)
                        .build(
                            row()
                                .size(Size::Fixed(84.0), Size::Fixed(32.0))
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(tr("Create"), FS_BODY, t().primary_foreground)
                                        .medium(),
                                ),
                            |s: &mut State| {
                                s.bots_create_draft();
                            },
                        ),
                ),
        );
    let panel = dialog_surface("bots.new.dialog")
        .role("dialog")
        .label(title)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body);
    let scrim_el = scrim(
        "bots.new.scrim",
        &tr("Close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.bots_close_new(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

/// Import bot dialog (BUI-75): source dropdown, mascot, name, Host/Agent pair, export path,
/// and Cancel/Import footer.
pub(in crate::view) fn bots_import_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.bots_import_open() {
        return None;
    }
    let panel_w = 460.0_f32.min((width - 48.0).max(340.0));
    let panel_h = 520.0_f32.min((height - 48.0).max(360.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let pad = 20.0_f32;
    let content_w = panel_w - pad * 2.0;
    let title = tr("settings_a.bot_import.title");
    let source_index = state.bots_import_source();
    let source = State::BOT_IMPORT_SOURCES[source_index];
    let close = crate::view::widgets::controls::dialog_close(
        state,
        "bots.import.close",
        &tr("Close"),
        |s: &mut State| s.bots_close_import(),
    );
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(56.0))
        .padding(edges(16.0, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(title.clone(), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
        )
        .child(close);
    let source_btn = crate::view::widgets::press::Pressable::new(
        "bots.import.source",
        format!("{} {source}", tr("settings_a.bot_import.from")),
    )
    .build(
        row()
            .size(Size::Fixed(content_w), Size::Fixed(36.0))
            .padding(Edges::xy(12.0, 0.0))
            .radius(RADIUS_MD)
            .border(control_border(), 1.0)
            .align(Align::Center)
            .gap(8.0)
            .child(
                El::text(
                    format!("{} {source}", tr("settings_a.bot_import.from")),
                    FS_BODY,
                    fg_text(),
                )
                .size(Size::Grow(1.0), Size::Fixed(20.0)),
            )
            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        |s: &mut State| s.bots_cycle_import_source(),
    );
    let mascot = avatar("import-bot", "import", 48.0);
    let label = |text: String| {
        El::text(text, FS_LABEL, fg_text())
            .medium()
            .size(Size::Fixed(content_w), Size::Fixed(18.0))
    };
    let half = (content_w - 12.0) / 2.0;
    let pair = row()
        .size(Size::Fixed(content_w), Size::Fixed(60.0))
        .gap(12.0)
        .child(
            col()
                .size(Size::Fixed(half), Size::Fixed(60.0))
                .gap(4.0)
                .child(label(tr("settings_a.bot_new.host")))
                .child(
                    row()
                        .size(Size::Fixed(half), Size::Fixed(34.0))
                        .padding(Edges::xy(10.0, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(
                            tr("settings_a.bot_new.host_this"),
                            FS_LABEL,
                            fg_text(),
                        )),
                ),
        )
        .child(
            col()
                .size(Size::Fixed(half), Size::Fixed(60.0))
                .gap(4.0)
                .child(label(tr("settings_a.bot_new.agent")))
                .child(
                    row()
                        .size(Size::Fixed(half), Size::Fixed(34.0))
                        .padding(Edges::xy(10.0, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(tr("Auto"), FS_LABEL, fg_text())),
                ),
        );
    let body = col()
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h - 56.0 - 1.0))
        .padding(edges(16.0, pad, 12.0, pad))
        .gap(10.0)
        .child(source_btn)
        .child(mascot)
        .child(
            col()
                .size(Size::Fixed(content_w), Size::Fixed(60.0))
                .gap(4.0)
                .child(label(tr("settings_a.bot_new.name")))
                .child(text_field(
                    state,
                    "",
                    SettingsField::BotImportName,
                    "settings_a.bot_new.name_placeholder",
                    content_w - 2.0,
                )),
        )
        .child(pair)
        .child(
            col()
                .size(Size::Fixed(content_w), Size::Fixed(60.0))
                .gap(4.0)
                .child(label(tr("settings_a.bot_import.from_export")))
                .child(text_field(
                    state,
                    "",
                    SettingsField::BotImportExport,
                    "settings_a.bot_import.export_placeholder",
                    content_w - 2.0,
                )),
        )
        .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
        .child(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(36.0))
                .align(Align::Center)
                .justify(Justify::End)
                .gap(8.0)
                .child(
                    crate::view::widgets::press::Pressable::new("bots.import.cancel", tr("Cancel"))
                        .build(
                            row()
                                .size(Size::Fixed(84.0), Size::Fixed(32.0))
                                .radius(RADIUS_MD)
                                .border(control_border(), 1.0)
                                .center()
                                .child(El::text(tr("Cancel"), FS_BODY, fg_text())),
                            |s: &mut State| s.bots_close_import(),
                        ),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "bots.import.confirm",
                        tr("Import"),
                    )
                    .rest(t().primary)
                    .build(
                        row()
                            .size(Size::Fixed(84.0), Size::Fixed(32.0))
                            .radius(RADIUS_MD)
                            .center()
                            .child(
                                El::text(tr("Import"), FS_BODY, t().primary_foreground).medium(),
                            ),
                        |s: &mut State| {
                            s.bots_import_draft();
                        },
                    ),
                ),
        );
    let panel = dialog_surface("bots.import.dialog")
        .role("dialog")
        .label(title)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body);
    let scrim_el = scrim(
        "bots.import.scrim",
        &tr("Close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.bots_close_import(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

/// Share bot flow (BUI-76): review what leaves the computer, share/copy link/stop sharing,
/// and the installable-package note.
pub(in crate::view) fn bots_share_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.bots_share_open() {
        return None;
    }
    let panel_w = 460.0_f32.min((width - 48.0).max(340.0));
    let panel_h = 620.0_f32.min((height - 48.0).max(360.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let pad = 20.0_f32;
    let content_w = panel_w - pad * 2.0;
    let title = tr("settings_a.bot_share.title");
    let close = crate::view::widgets::controls::dialog_close(
        state,
        "bots.share.close",
        &tr("Close"),
        |s: &mut State| s.bots_close_share(),
    );
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(56.0))
        .padding(edges(16.0, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(title.clone(), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
        )
        .child(close);
    let check = |key: String, label: String, on: bool, press: fn(&mut State)| {
        crate::view::widgets::press::Pressable::new(key, label.clone()).build(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(8.0)
                .radius(RADIUS_MD)
                .child(
                    row()
                        .size(Size::Fixed(16.0), Size::Fixed(16.0))
                        .radius(RADIUS_XS)
                        .border(control_border(), 1.0)
                        .fill(if on { t().accent } else { Color::TRANSPARENT })
                        .center()
                        .then_if(on, |el| {
                            el.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, fg_text()))
                        }),
                )
                .child(
                    El::text(label, FS_BODY, fg_text()).size(Size::Grow(1.0), Size::Fixed(20.0)),
                ),
            press,
        )
    };
    let info = |label: &str, value: &str| {
        row()
            .size(Size::Fixed(content_w), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(
                El::text(label.to_owned(), FS_LABEL, muted())
                    .size(Size::Grow(1.0), Size::Fixed(18.0)),
            )
            .child(El::text(value.to_owned(), FS_LABEL, fg_text()))
    };
    let active = state.bots_share_active();
    let copied = state.bots_share_copied();
    let link = state.bots_share_link();
    let mut body = col()
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h - 56.0 - 1.0))
        .padding(edges(16.0, pad, 12.0, pad))
        .gap(10.0)
        .child(
            El::text(tr("settings_a.bot_share.subtitle"), FS_LABEL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(18.0)),
        )
        .child(info(
            &tr("settings_a.bot_share.base"),
            &tr("settings_a.bot_share.base_size"),
        ))
        .child(check(
            "bots.share.memory".to_owned(),
            tr("settings_a.bot_share.memory"),
            state.bots_share_memory(),
            |s| s.bots_toggle_share_memory(),
        ))
        .child(check(
            "bots.share.skills".to_owned(),
            tr("settings_a.bot_share.skills"),
            state.bots_share_skills(),
            |s| s.bots_toggle_share_skills(),
        ))
        .child(info(
            &tr("settings_a.bot_share.history"),
            &tr("settings_a.bot_share.stays_local"),
        ))
        .child(info(
            &tr("settings_a.bot_share.social_links"),
            &tr("settings_a.bot_share.social_none"),
        ))
        .child(info(
            &tr("settings_a.bot_share.safety_check"),
            &tr("settings_a.bot_share.safety_ok"),
        ));
    if active {
        body = body.child(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(34.0))
                .align(Align::Center)
                .gap(8.0)
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(32.0))
                        .padding(Edges::xy(10.0, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(
                            fit_text(&link, FS_LABEL, content_w - 110.0, false),
                            FS_LABEL,
                            fg_text(),
                        )),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "bots.share.copy",
                        tr("settings_a.bot_share.copy_link"),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(92.0), Size::Fixed(32.0))
                            .radius(RADIUS_MD)
                            .border(control_border(), 1.0)
                            .center()
                            .child(El::text(
                                tr(if copied {
                                    "settings_a.bot_share.copied"
                                } else {
                                    "settings_a.bot_share.copy_link"
                                }),
                                FS_LABEL,
                                fg_text(),
                            )),
                        |s: &mut State| s.bots_copy_share_link(),
                    ),
                ),
        );
    }
    body = body
        .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
        .child(
            El::text(tr("settings_a.bot_share.install_note"), FS_SMALL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(18.0)),
        );
    let mut footer = row()
        .size(Size::Fixed(content_w), Size::Fixed(36.0))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(8.0)
        .child(
            crate::view::widgets::press::Pressable::new("bots.share.cancel", tr("Cancel")).build(
                row()
                    .size(Size::Fixed(84.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(control_border(), 1.0)
                    .center()
                    .child(El::text(tr("Cancel"), FS_BODY, fg_text())),
                |s: &mut State| s.bots_close_share(),
            ),
        );
    if active {
        footer = footer.child(
            crate::view::widgets::press::Pressable::new(
                "bots.share.stop",
                tr("settings_a.bot_share.stop"),
            )
            .build(
                row()
                    .size(Size::Fixed(118.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(control_border(), 1.0)
                    .center()
                    .child(El::text(
                        tr("settings_a.bot_share.stop"),
                        FS_BODY,
                        fg_text(),
                    )),
                |s: &mut State| s.bots_stop_share(),
            ),
        );
    } else {
        footer = footer.child(
            crate::view::widgets::press::Pressable::new(
                "bots.share.confirm",
                tr("settings_a.bot_share.share"),
            )
            .rest(t().primary)
            .build(
                row()
                    .size(Size::Fixed(84.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(
                            tr("settings_a.bot_share.share"),
                            FS_BODY,
                            t().primary_foreground,
                        )
                        .medium(),
                    ),
                |s: &mut State| s.bots_share_now(),
            ),
        );
    }
    body = body.child(footer);
    let panel = dialog_surface("bots.share.dialog")
        .role("dialog")
        .label(title)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body);
    let scrim_el = scrim(
        "bots.share.scrim",
        &tr("Close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.bots_close_share(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

fn header(state: &State, panel_w: f32) -> El {
    let title = tr("Bot templates");
    let close = crate::view::widgets::controls::dialog_close(
        state,
        "bots.templates.close",
        &tr("Close"),
        |s: &mut State| s.bots_close_templates(),
    );
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(HEADER_H))
        .padding(edges(PAD, 0.0, 16.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(title, FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(26.0)),
        )
        .child(header_button(
            state,
            "bots.templates.link",
            "From a link",
            AppIcon::Link,
            |s| {
                s.bots_link_hint();
            },
        ))
        .child(header_button(
            state,
            "bots.templates.blank",
            "Blank bot",
            AppIcon::Plus,
            |s| {
                s.bots_create("");
            },
        ))
        .child(close)
}

/// Width of a category chip with `label`.
fn chip_width(label: &str) -> f32 {
    // Border 1, `px-2`, a 12px icon and a 4px gap around the label.
    2.0 + 12.0 + 12.0 + 4.0 + text_width_px(label, FS_SMALL, false) + 1.0
}

/// The glyph of a category, on its chip and on its list heading.
fn category_icon(category: Option<Category>) -> AppIcon {
    match category {
        None => AppIcon::LayoutGrid,
        Some(Category::Coding) => AppIcon::CodeXml,
        Some(Category::Releases) => AppIcon::Rocket,
        Some(Category::Support) => AppIcon::MessagesSquare,
        Some(Category::Planning) => AppIcon::FileText,
        Some(Category::Ops) => AppIcon::Wrench,
        Some(Category::Personal) => AppIcon::UserRound,
    }
}

fn chip(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    let text_w = text_width_px(label, FS_SMALL, false) + 1.0;
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(if active {
            select_fill()
        } else if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(chip_width(label)), Size::Fixed(CHIP_H))
                .border(control_border(), 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(6.0, 0.0))
                .align(Align::Center)
                .gap(4.0)
                .child(El::icon(
                    icons::svg(icon),
                    ICON_SM,
                    if active { fg_text() } else { muted() },
                ))
                .child(
                    El::text(
                        label.to_owned(),
                        FS_SMALL,
                        if active { fg_text() } else { muted() },
                    )
                    .size(Size::Fixed(text_w), Size::Fixed(18.0)),
                ),
            press,
        )
}

fn list_pane(state: &State, ui: &TemplatesUi, matches: &[&'static Template], w: f32, h: f32) -> El {
    let inner_w = w - 2.0 * PAD;
    let mut chip_list: Vec<(f32, El)> = Vec::new();
    let all_label = tr("All");
    chip_list.push((
        chip_width(&all_label),
        chip(
            state,
            "bots.templates.cat.all".to_owned(),
            &all_label,
            category_icon(None),
            ui.category.is_none(),
            |s| s.bots_set_template_category(None),
        ),
    ));
    for category in Category::ALL {
        let slug = category.slug();
        let label = category_label(category);
        chip_list.push((
            chip_width(&label),
            chip(
                state,
                format!("bots.templates.cat.{slug}"),
                &label,
                category_icon(Some(category)),
                ui.category == Some(category),
                move |s| s.bots_set_template_category(Some(category)),
            ),
        ));
    }
    // Chips that do not fit whole are left out instead of being cut off.
    let mut chips = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CHIP_H))
        .gap(3.0)
        .clip();
    let mut used = 0.0;
    for (width, el) in chip_list {
        if used + width > inner_w {
            break;
        }
        used += width + 3.0;
        chips = chips.child(el);
    }
    // Rows grouped under category headings, in catalog order.
    let mut rows: Vec<El> = Vec::new();
    let mut content_h = 0.0;
    for category in Category::ALL {
        let group: Vec<&&Template> = matches.iter().filter(|t| t.category == category).collect();
        if group.is_empty() {
            continue;
        }
        rows.push(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(HEAD_H))
                .align(Align::Center)
                .gap(7.0)
                .child(El::icon(
                    icons::svg(category_icon(Some(category))),
                    ICON_SM,
                    muted(),
                ))
                .child(fixed_label_medium(
                    &category_label(category),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
        );
        content_h += HEAD_H;
        for template in group {
            content_h += row_height(template, inner_w);
            rows.push(template_row(
                state,
                template,
                ui.selected == Some(template.id),
                inner_w,
            ));
        }
    }
    if rows.is_empty() {
        rows.push(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(40.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("No templates match."),
                    FS_BODY,
                    muted(),
                    20.0,
                )),
        );
        content_h = 40.0;
    }
    let viewport_h = h - LIST_TOP;
    let max_scroll = (content_h - viewport_h).max(0.0);
    let offset = ui.scroll.clamp(0.0, max_scroll);
    let list = col()
        .size(Size::Fixed(inner_w), Size::Fixed(content_h))
        .children(rows)
        .absolute(0.0, -offset);
    let mut viewport = col()
        .size(Size::Fixed(inner_w), Size::Fixed(viewport_h))
        .clip()
        .child(list);
    if max_scroll > 0.0 {
        let thumb_h = thumb_len(viewport_h, viewport_h, content_h);
        let thumb_y = (viewport_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            inner_w - 4.0,
            0.0,
            viewport_h,
            thumb_h,
            thumb_y,
        ));
    }
    col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(PAD, LIST_PAD_TOP, PAD, 0.0))
        .gap(0.0)
        .child(
            text_field(
                state,
                "",
                SettingsField::BotTemplateSearch,
                "Search templates",
                inner_w,
            )
            .height(Size::Fixed(SEARCH_H)),
        )
        .child(row().size(Size::Fixed(inner_w), Size::Fixed(8.0)))
        .child(chips)
        .child(row().size(Size::Fixed(inner_w), Size::Fixed(CHIPS_GAP)))
        .child(viewport)
}

/// The width left for a row's name and summary beside the avatar and the hover button.
fn row_text_width(w: f32) -> f32 {
    let use_w = (text_width_px(&tr("Use"), FS_SMALL, true) + 2.0).ceil();
    w - 16.0 - 32.0 - 12.0 - 16.0 - (use_w + 20.0).max(44.0)
}

/// The summary wrapped to at most two lines, the second cut short if it still does not fit.
fn row_summary(template: &'static Template, text_w: f32) -> Vec<String> {
    let lines = wrap_to_width(&summary(template), FS_SMALL, text_w, false);
    let mut shown: Vec<String> = lines.iter().take(2).cloned().collect();
    if let Some(last) = shown.get_mut(1)
        && lines.len() > 2
    {
        *last = fit_text(&lines[1..].join(" "), FS_SMALL, text_w, false);
    }
    shown
}

fn row_height(template: &'static Template, w: f32) -> f32 {
    let extra = row_summary(template, row_text_width(w))
        .len()
        .saturating_sub(1);
    ROW_H + extra as f32 * 17.0
}

fn template_row(state: &State, template: &'static Template, selected: bool, w: f32) -> El {
    let key = format!("bots.templates.row.{}", template.id);
    let hovered = is_hovered(state, &key);
    let title = name(template);
    let id = template.id;
    let use_label = tr("Use");
    let use_w = (text_width_px(&use_label, FS_SMALL, true) + 2.0).ceil();
    let button_w = (use_w + 20.0).max(44.0);
    let text_w = row_text_width(w);
    let mut title_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(20.0))
        .align(Align::Center)
        .gap(8.0);
    title_row = title_row.child(fixed_label_medium(
        &fit_text(&title, 13.0, text_w - 90.0, true),
        13.0,
        fg_text(),
        18.0,
    ));
    if template.needs_setup() {
        let label = tr("Needs setup");
        let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
        title_row = title_row.child(
            row()
                .size(Size::Fixed(label_w + 12.0), Size::Fixed(18.0))
                .fill(select_fill())
                .radius(RADIUS_XS)
                .center()
                .child(
                    El::text(label, FS_TINY, muted()).size(Size::Fixed(label_w), Size::Fixed(16.0)),
                ),
        );
    }
    let mut item = crate::view::widgets::press::Pressable::new(key, title.to_owned())
        .rest(if selected || hovered {
            select_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(w), Size::Fixed(row_height(template, w)))
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .gap(10.0)
                .child(avatar(template.id, &title, 32.0))
                .child({
                    let lines = row_summary(template, text_w);
                    let extra = lines.len().saturating_sub(1) as f32 * 17.0;
                    let mut text = col()
                        .size(Size::Fixed(text_w), Size::Fixed(36.0 + extra))
                        .justify(Justify::Center)
                        .gap(1.0)
                        .child(title_row);
                    for line in &lines {
                        text = text.child(fixed_label(line, FS_SMALL, muted(), 17.0));
                    }
                    text
                }),
            move |s: &mut State| s.bots_select_template(id),
        );
    if selected || hovered {
        let use_key = format!("bots.templates.use.{}", template.id);
        item = item.child(
            crate::view::widgets::press::Pressable::new(use_key, use_label.clone())
                .build(
                    row()
                        .size(Size::Fixed(button_w), Size::Fixed(24.0))
                        .border(control_border(), 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::text(use_label, FS_SMALL, fg_text())
                                .medium()
                                .size(Size::Fixed(use_w), Size::Fixed(16.0)),
                        ),
                    move |s: &mut State| {
                        s.bots_select_template(id);
                        s.bots_use_selected_template();
                    },
                )
                .hover_wash(state),
        );
    }
    item
}

fn section_title(text: &str, w: f32) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(18.0))
        .align(Align::Center)
        .child(fixed_label(&tr(text), FS_SMALL, muted(), 16.0))
}

fn detail_pane(state: &State, chosen: Option<&'static Template>, w: f32, h: f32) -> El {
    let inner_w = w - 2.0 * PAD;
    let Some(template) = chosen else {
        return col().size(Size::Fixed(w), Size::Fixed(h));
    };
    let title = name(template);
    let by = format!("{} · {}", category_label(template.category), tr("by Lumen"));
    let mut pane = col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(PAD, PAD, PAD, 0.0))
        .gap(14.0)
        .clip();
    pane = pane.child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(56.0))
            .align(Align::Center)
            .gap(12.0)
            .child(avatar(template.id, &title, 56.0))
            .child(
                col()
                    .size(Size::Fixed(inner_w - 68.0), Size::Fixed(42.0))
                    .justify(Justify::Center)
                    .gap(2.0)
                    .child(fixed_label_semibold(
                        &fit_text(&title, 18.0, inner_w - 68.0, true),
                        18.0,
                        fg_text(),
                        24.0,
                    ))
                    .child(
                        row()
                            .size(Size::Fixed(inner_w - 68.0), Size::Fixed(18.0))
                            .align(Align::Center)
                            .gap(4.0)
                            .child(fixed_label(
                                &fit_text(&by, FS_LABEL, (inner_w - 68.0 - 18.0).max(40.0), false),
                                FS_LABEL,
                                muted(),
                                18.0,
                            ))
                            .child(El::icon(
                                icons::svg(AppIcon::CircleCheck),
                                ICON_MD,
                                t().primary,
                            ))
                            .then_if(template.needs_setup(), |row_el| {
                                let label = tr("Needs setup");
                                let label_w = text_width_px(&label, FS_SMALL, false) + 1.0;
                                row_el.child(
                                    row()
                                        .size(Size::Fixed(label_w + 12.0), Size::Fixed(18.0))
                                        .fill(select_fill())
                                        .radius(RADIUS_XS)
                                        .center()
                                        .child(
                                            El::text(label, FS_TINY, muted())
                                                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                                        ),
                                )
                            }),
                    ),
            ),
    );
    pane = pane.child(wrapped(&summary(template), inner_w, 15.0, fg_text()));
    let hovered = is_hovered(state, "bots.templates.use_selected");
    let use_label = tr("Use template…");
    let label_w = text_width_px(&use_label, FS_BODY, true) + 1.0;
    pane = pane.child(
        crate::view::widgets::press::Pressable::new(
            "bots.templates.use_selected",
            use_label.clone(),
        )
        .rest(if hovered {
            crate::theme_tokens::mix(t().foreground, t().background, 90.0)
        } else {
            t().foreground
        })
        .build(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(38.0))
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(use_label, FS_BODY, t().background)
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(20.0)),
                ),
            |s: &mut State| s.bots_use_selected_template(),
        ),
    );
    // A preview of the bot in its chat.
    let card_w = inner_w - 30.0;
    let mut card_h = 24.0 + 20.0;
    let preview = preview_lines(template);
    for line in &preview {
        card_h += 8.0 + wrapped_h(line, card_w, FS_BODY);
    }
    let mut chat = col()
        .size(Size::Fixed(inner_w), Size::Fixed(card_h))
        .fill(crate::theme_tokens::mix_alpha(t().foreground, 4.0, 255))
        .radius(RADIUS_MD)
        .padding(Edges::xy(14.0, 12.0))
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(inner_w - 30.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(6.0)
                .child(avatar(template.id, &title, 16.0))
                .child(fixed_label_medium(
                    &fit_text(&title, FS_SMALL, 160.0, true),
                    FS_SMALL,
                    fg_text(),
                    18.0,
                ))
                .child(fixed_label(&tr("in its chat"), FS_SMALL, muted(), 18.0)),
        );
    for line in &preview {
        chat = chat.child(wrapped(line, inner_w - 30.0, FS_BODY, fg_text()));
    }
    pane = pane.child(chat);
    pane = pane.child(section_title("What it does first", inner_w));
    pane = pane.child(wrapped(&first(template), inner_w, FS_BODY, fg_text()));
    pane = pane.child(section_title("Comes with", inner_w));
    for skill in template.skill_assets() {
        pane = pane.child(comes_with(
            AppIcon::Brain,
            skill.name,
            skill.summary_in(lang() == crate::state::Language::Ko),
            "",
            inner_w,
            true,
        ));
    }
    for schedule in template.schedules {
        pane = pane.child(comes_with(
            AppIcon::History,
            schedule.label,
            schedule.cron,
            &tr("Starts off"),
            inner_w,
            false,
        ));
    }
    for event in template.events {
        pane = pane.child(comes_with(
            AppIcon::Sparkles,
            &tr(event.when),
            &tr(event.then),
            &tr("First chat"),
            inner_w,
            false,
        ));
    }
    for service in template.services {
        pane = pane.child(comes_with(
            AppIcon::Plug,
            service.name,
            "",
            &tr("Not connected"),
            inner_w,
            false,
        ));
    }
    pane
}

/// Height of `text` wrapped to `w` by [`wrapped`].
fn wrapped_h(text: &str, w: f32, font: f32) -> f32 {
    (font * 1.45).round() * wrap_to_width(text, font, w, false).len() as f32
}

/// Text wrapped to `w`, one fixed-height line per row.
fn wrapped(text: &str, w: f32, font: f32, color: Color) -> El {
    let lines = wrap_to_width(text, font, w, false);
    let line_h = (font * 1.45).round();
    let mut block = col().size(Size::Fixed(w), Size::Fixed(line_h * lines.len() as f32));
    for line in &lines {
        block = block.child(fixed_label(line, font, color, line_h));
    }
    block
}

fn comes_with(icon: AppIcon, title: &str, detail: &str, tag: &str, w: f32, mono: bool) -> El {
    let text_w = w
        - 28.0
        - if tag.is_empty() {
            0.0
        } else {
            text_width_px(tag, FS_SMALL, false) + 12.0
        };
    let detail_h = if detail.is_empty() {
        0.0
    } else {
        2.0 + wrapped_h(detail, text_w, FS_LABEL)
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(20.0 + detail_h))
        .gap(2.0);
    let shown = fit_text(title, FS_BODY, text_w, false);
    text = text.child(if mono {
        El::mono(shown.clone(), FS_BODY, fg_text()).size(Size::Fixed(text_w), Size::Fixed(20.0))
    } else {
        fixed_label(&shown, FS_BODY, fg_text(), 20.0)
    });
    if !detail.is_empty() {
        text = text.child(wrapped(detail, text_w, FS_LABEL, muted()));
    }
    let mut item = row()
        .size(Size::Fixed(w), Size::Fixed(20.0 + detail_h + 8.0))
        .gap(12.0)
        .padding(edges(0.0, 4.0, 0.0, 4.0))
        .child(
            col()
                .size(Size::Fixed(16.0), Size::Fixed(20.0))
                .child(El::icon(icons::svg(icon), ICON_LG, muted())),
        )
        .child(text);
    if !tag.is_empty() {
        item = item.child(fixed_label(tag, FS_SMALL, muted(), 18.0));
    }
    item
}
