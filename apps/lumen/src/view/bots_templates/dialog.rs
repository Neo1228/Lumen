//! The new bot, import and share dialogs.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_LARGE, FS_BODY, FS_SMALL, FS_TITLE, ICON_LG, ICON_MD, ICON_SM, LINE_H_BODY,
    LINE_H_SMALL, LINE_H_TITLE, RADIUS_LG, RADIUS_MD, RADIUS_XS, SCRIM_ALPHA, SPACE_2XL, SPACE_LG,
    SPACE_MD, SPACE_XL, SPACE_XS, control_border, divider, edges, fg_text, muted,
};

pub(in crate::view) fn bots_templates_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.bots_templates().open {
        return None;
    }
    let panel_w = crate::view::widgets::frame::DialogWidth::Workbench.fit(width);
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

pub(super) fn lumen_bots_find(id: &'static str) -> Option<&'static Template> {
    crate::state::bots::TEMPLATES
        .iter()
        .find(|template| template.id == id)
}

pub(super) fn header_button(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let shown = tr(label);
    let width = text_width_px(&shown, FS_BODY, true) + 1.0 + 14.0 + 8.0 + 24.0;
    let mut spec = ButtonSpec::new(key, &shown)
        .variant(ButtonVariant::Ghost)
        .ink(fg_text())
        .icon(icon)
        .icon_size(ICON_LG)
        .height(CONTROL_LARGE)
        .width(width)
        .font(FS_BODY);
    if label == "Blank bot" {
        spec = spec.border(control_border());
    }
    Button::new(spec).on_press(press).build(state)
}

/// New bot dialog (BUI-74): draft note, picture slot, Name and Purpose fields, setup summary,
/// and a Cancel/Create footer. Width 480 (340 on narrow windows).
pub(in crate::view) fn bots_new_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.bots_new_open() {
        return None;
    }
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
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
        .size(
            Size::Fixed(panel_w),
            Size::Fixed(crate::view::widgets::frame::HEADER_H),
        )
        .padding(crate::view::widgets::frame::header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            El::text(title.clone(), FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_TITLE)),
        )
        .child(close);
    let avatar_n = state.bots_new_avatar();
    let picture = crate::view::widgets::press::Pressable::new(
        "bots.new.picture",
        tr("settings_a.bot_new.picture"),
    )
    .rest(t().selected)
    .build(
        row()
            .size(Size::Fixed(48.0), Size::Fixed(48.0))
            .radius(RADIUS_LG)
            .border(control_border(), 1.0)
            .center()
            .child(if avatar_n > 0 {
                avatar("new-bot", &format!("blob:{avatar_n:02}"), 40.0)
            } else {
                El::icon(icons::svg(AppIcon::Plus), ICON_LG, muted())
            }),
        |s: &mut State| s.bots_cycle_new_avatar(),
    );
    let field_label = |label: &str| {
        El::text(label, FS_SMALL, fg_text())
            .medium()
            .size(Size::Fixed(content_w), Size::Fixed(LINE_H_SMALL))
    };
    let field_row = |label: &str, field: SettingsField, placeholder: &str| {
        col()
            .size(Size::Fixed(content_w), Size::Fixed(64.0))
            .gap(SPACE_XS)
            .child(field_label(&tr(label)))
            .child(text_field(state, "", field, placeholder, content_w - 2.0))
    };
    let meta_row = |label: &str, value: &str| {
        row()
            .size(Size::Fixed(content_w), Size::Fixed(CONTROL))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(
                El::text(label.to_owned(), FS_SMALL, muted())
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::text(value.to_owned(), FS_SMALL, fg_text()))
    };
    let body = col()
        .padding(edges(SPACE_XL, pad, 0.0, pad))
        .gap(SPACE_LG)
        .child(
            El::text(tr("settings_a.bot_new.draft_note"), FS_SMALL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(LINE_H_SMALL)),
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
        .child(if typed_name.is_empty() {
            El::text(tr("settings_a.bot_new.create_hint"), FS_SMALL, muted())
                .size(Size::Fixed(content_w), Size::Fixed(LINE_H_SMALL))
        } else {
            row().size(Size::Fixed(content_w), Size::Fixed(LINE_H_SMALL))
        });
    let footer = vec![
        footer_button(
            state,
            "bots.new.cancel",
            &tr("Cancel"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.bots_close_new(),
        ),
        footer_button(
            state,
            "bots.new.create",
            &tr("Create"),
            ButtonVariant::Primary,
            true,
            |s: &mut State| {
                s.bots_create_draft();
            },
        ),
    ];
    let panel = bot_dialog(
        state,
        ("bots.new", title),
        header,
        body,
        footer,
        (panel_w, width, height),
    );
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
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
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
        .size(
            Size::Fixed(panel_w),
            Size::Fixed(crate::view::widgets::frame::HEADER_H),
        )
        .padding(crate::view::widgets::frame::header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            El::text(title.clone(), FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_TITLE)),
        )
        .child(close);
    let source_btn = crate::view::widgets::press::Pressable::new(
        "bots.import.source",
        format!("{} {source}", tr("settings_a.bot_import.from")),
    )
    .build(
        row()
            .size(Size::Fixed(content_w), Size::Fixed(CONTROL_LARGE))
            .padding(Edges::xy(SPACE_LG, 0.0))
            .radius(RADIUS_MD)
            .border(control_border(), 1.0)
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(
                El::text(
                    format!("{} {source}", tr("settings_a.bot_import.from")),
                    FS_BODY,
                    fg_text(),
                )
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
            )
            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        |s: &mut State| s.bots_cycle_import_source(),
    );
    let mascot = avatar("import-bot", "import", 48.0);
    let label = |text: String| {
        El::text(text, FS_SMALL, fg_text())
            .medium()
            .size(Size::Fixed(content_w), Size::Fixed(LINE_H_SMALL))
    };
    let half = (content_w - 12.0) / 2.0;
    let pair = row()
        .size(Size::Fixed(content_w), Size::Fixed(60.0))
        .gap(SPACE_LG)
        .child(
            col()
                .size(Size::Fixed(half), Size::Fixed(60.0))
                .gap(SPACE_XS)
                .child(label(tr("settings_a.bot_new.host")))
                .child(
                    row()
                        .size(Size::Fixed(half), Size::Fixed(CONTROL_LARGE))
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(
                            tr("settings_a.bot_new.host_this"),
                            FS_SMALL,
                            fg_text(),
                        )),
                ),
        )
        .child(
            col()
                .size(Size::Fixed(half), Size::Fixed(60.0))
                .gap(SPACE_XS)
                .child(label(tr("settings_a.bot_new.agent")))
                .child(
                    row()
                        .size(Size::Fixed(half), Size::Fixed(CONTROL_LARGE))
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(tr("Auto"), FS_SMALL, fg_text())),
                ),
        );
    let body = col()
        .padding(edges(SPACE_XL, pad, 0.0, pad))
        .gap(SPACE_MD)
        .child(source_btn)
        .child(mascot)
        .child(
            col()
                .size(Size::Fixed(content_w), Size::Fixed(60.0))
                .gap(SPACE_XS)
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
                .gap(SPACE_XS)
                .child(label(tr("settings_a.bot_import.from_export")))
                .child(text_field(
                    state,
                    "",
                    SettingsField::BotImportExport,
                    "settings_a.bot_import.export_placeholder",
                    content_w - 2.0,
                )),
        );
    let footer = vec![
        footer_button(
            state,
            "bots.import.cancel",
            &tr("Cancel"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.bots_close_import(),
        ),
        footer_button(
            state,
            "bots.import.confirm",
            &tr("Import"),
            ButtonVariant::Primary,
            true,
            |s: &mut State| {
                s.bots_import_draft();
            },
        ),
    ];
    let panel = bot_dialog(
        state,
        ("bots.import", title),
        header,
        body,
        footer,
        (panel_w, width, height),
    );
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
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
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
        .size_px(panel_w, crate::view::widgets::frame::HEADER_H)
        .padding(crate::view::widgets::frame::header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            El::text(title.clone(), FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_TITLE)),
        )
        .child(close);
    let check = |key: String, label: String, on: bool, press: fn(&mut State)| {
        let text = El::text(label.clone(), FS_BODY, fg_text())
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY));
        crate::view::widgets::press::Pressable::new(key, label).build(
            row()
                .size_px(content_w, CONTROL_LARGE)
                .align(Align::Center)
                .gap(SPACE_MD)
                .radius(RADIUS_MD)
                .child(
                    row()
                        .size_px(LINE_H_SMALL, LINE_H_SMALL)
                        .radius(RADIUS_XS)
                        .border(control_border(), 1.0)
                        .fill(if on { t().selected } else { Color::TRANSPARENT })
                        .center()
                        .then_if(on, |el| {
                            el.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, fg_text()))
                        }),
                )
                .child(text),
            press,
        )
    };
    let info = |label: &str, value: &str| {
        row()
            .size_px(content_w, CONTROL)
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(
                El::text(label.to_owned(), FS_SMALL, muted())
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::text(value.to_owned(), FS_SMALL, fg_text()))
    };
    let active = state.bots_share_active();
    let copied = state.bots_share_copied();
    let link = state.bots_share_link();
    let mut body = col()
        .padding(edges(SPACE_XL, pad, 0.0, pad))
        .gap(SPACE_MD)
        .child(
            El::text(tr("settings_a.bot_share.subtitle"), FS_SMALL, muted())
                .size_px(content_w, LINE_H_SMALL),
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
                .size_px(content_w, CONTROL_LARGE)
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(CONTROL_LARGE))
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .radius(RADIUS_MD)
                        .border(control_border(), 1.0)
                        .align(Align::Center)
                        .child(El::text(
                            fit_text(&link, FS_SMALL, content_w - 110.0, false),
                            FS_SMALL,
                            fg_text(),
                        )),
                )
                .child(footer_button(
                    state,
                    "bots.share.copy",
                    &tr(if copied {
                        "settings_a.bot_share.copied"
                    } else {
                        "settings_a.bot_share.copy_link"
                    }),
                    ButtonVariant::Outline,
                    true,
                    |s: &mut State| s.bots_copy_share_link(),
                )),
        );
    }
    body = body.child(
        El::text(tr("settings_a.bot_share.install_note"), FS_SMALL, muted())
            .size_px(content_w, LINE_H_SMALL),
    );
    let cancel = footer_button(
        state,
        "bots.share.cancel",
        &tr("Cancel"),
        ButtonVariant::Outline,
        true,
        |s: &mut State| s.bots_close_share(),
    );
    let confirm = if active {
        footer_button(
            state,
            "bots.share.stop",
            &tr("settings_a.bot_share.stop"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.bots_stop_share(),
        )
    } else {
        footer_button(
            state,
            "bots.share.confirm",
            &tr("settings_a.bot_share.share"),
            ButtonVariant::Primary,
            true,
            |s: &mut State| s.bots_share_now(),
        )
    };
    let panel = bot_dialog(
        state,
        ("bots.share", title),
        header,
        body,
        vec![cancel, confirm],
        (panel_w, width, height),
    );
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

/// Height of the footer bar of the bot dialogs.
pub(super) const FOOTER_BAR_H: f32 = 64.0;

/// A bot dialog: `header` over a rule, the `body` blocks and the footer buttons, centred. A
/// window too short for it scrolls the body, so the buttons always stay on screen.
pub(super) fn bot_dialog(
    state: &State,
    (name, title): (&str, String),
    header: El,
    body: El,
    footer: Vec<El>,
    (panel_w, width, height): (f32, f32, f32),
) -> El {
    let body_h = content_height(&body);
    let body = body.size(Size::Fixed(panel_w), Size::Fixed(body_h));
    let footer = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(FOOTER_BAR_H))
        .padding(Edges::xy(SPACE_2XL, 0.0))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(SPACE_MD)
        .children(footer);
    let panel_h = 2.0 + crate::view::widgets::frame::HEADER_H + 1.0 + body_h + FOOTER_BAR_H;
    let panel = dialog_surface(format!("{name}.dialog"))
        .role("dialog")
        .label(title)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body)
        .child(footer);
    let Fitted { panel, panel_h, .. } =
        fit_panel(state, name, panel, panel_w, panel_h, height, (2, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    panel
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
}
