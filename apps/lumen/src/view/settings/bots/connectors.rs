//! Connector rows and the connector form.

use super::*;
use crate::view::theme::{ICON_LG, SPACE_MD, fg_text, muted};

pub(super) fn connector_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Connectors",
        &crate::view::i18n::tr("korean.bots.chat_services_the_bot_listens_on_tokens_are_stor"),
    )];
    for kind in ConnectorKind::ALL {
        let config = bot.connector(kind);
        let status = state.bots_connector_status(&bot.id, kind);
        let text = connector_status_text(&status, config.is_some(), state.bots_hosted_elsewhere());
        let open = state.bots_connector_open() == Some(kind);
        let mut controls = Vec::new();
        if config.is_some() {
            controls.push(named_button(
                state,
                kp,
                &format!("bots.connector.who.{}", kind.slug()),
                "settings_a.bots_ui.who_button",
                format!("{} {}", tr("settings_a.bots_ui.who_button"), kind.title()),
                move |s| s.bots_go(BotPage::WhoCanAsk(kind)),
            ));
        }
        controls.push(action_button(
            state,
            kp,
            &format!("bots.connector.{}", kind.slug()),
            if open {
                "Close"
            } else if config.is_some() {
                "Edit"
            } else {
                "Set up"
            },
            move |s| s.bots_toggle_connector_form(kind),
        ));
        let mut beside = cols;
        beside.content_w -= ICON_LG + 10.0;
        let line = settings_action_row(beside, kind.title(), &text, controls);
        let mark = crate::view::brand_marks::mark_el(kind.slug(), ICON_LG, fg_text())
            .unwrap_or_else(|| El::icon(icons::svg(AppIcon::MessageSquare), ICON_LG, muted()));
        let height = line.style.height;
        rows.push(
            row()
                .size(Size::Grow(1.0), height)
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(mark)
                .child(line),
        );
        if open {
            rows.extend(connector_form(state, bot, kind, cols, kp, field_w));
        }
    }
    for request in state.bots_access_requests(&bot.id) {
        rows.push(bots_access::access_row(state, &request, cols, kp));
    }
    rows
}

pub(super) fn connector_form(
    state: &State,
    bot: &Bot,
    kind: ConnectorKind,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let mut rows = Vec::new();
    let token_fields = [
        SettingsField::BotTokenA,
        SettingsField::BotTokenB,
        SettingsField::BotTokenC,
    ];
    let form = kind.form();
    for (index, (field, (name, label))) in token_fields
        .into_iter()
        .zip(kind.secret_fields())
        .enumerate()
    {
        let saved = state.bots_has_secret(&bot.id, kind, name);
        let hint = if saved {
            "Saved. Type to replace it."
        } else if let Some(&Some(help)) = form.secret_hints.get(index) {
            help
        } else {
            &crate::view::i18n::tr("korean.bots.paste_it_here_it_is_stored_apart_from_the_bot_s")
        };
        rows.push(settings_action_row(
            cols,
            label,
            hint,
            vec![text_field(
                state,
                kp,
                field,
                if saved {
                    "••••••••"
                } else {
                    "Token"
                },
                field_w,
            )],
        ));
    }
    if let Some(setup) = &form.setup {
        let step = setup.kind;
        rows.push(settings_action_row(
            cols,
            setup.title,
            &crate::view::i18n::tr(setup.hint),
            vec![action_button(
                state,
                kp,
                setup.key,
                setup.title,
                move |state: &mut State| {
                    state.bots_run_connector_setup(step);
                },
            )],
        ));
    }
    if form.chats {
        rows.push(settings_action_row(
            cols,
            "Allowed chats",
            "Chat or channel ids, separated by commas. Everyone in them may ask.",
            vec![text_field(
                state,
                kp,
                SettingsField::BotChats,
                "123456789, -100200300",
                field_w,
            )],
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Allowed people",
        form.people_hint,
        vec![text_field(
            state,
            kp,
            SettingsField::BotUsers,
            form.people_placeholder,
            field_w,
        )],
    ));
    if form.pairing_code
        && let Some(code) = state.bots_telegram_claim_code()
    {
        rows.push(settings_info_row(
            &tr_args(
                "settings_a.bots.pairing_code_title",
                &[("name", Arg::Str(kind.title()))],
            ),
            tr_args(
                "settings_a.bots.pairing_code_send",
                &[("code", Arg::Str(&code)), ("name", Arg::Str(kind.title()))],
            ),
        ));
    }
    let ready = kind
        .secret_fields()
        .iter()
        .enumerate()
        .any(|(index, (name, _))| {
            state.bots_has_secret(&bot.id, kind, name)
                || !state
                    .settings_ui()
                    .text(
                        [
                            SettingsField::BotTokenA,
                            SettingsField::BotTokenB,
                            SettingsField::BotTokenC,
                        ][index.min(2)],
                    )
                    .trim()
                    .is_empty()
        })
        || kind.secret_fields().is_empty();
    let mut controls = vec![bots_controls::gated_button(
        state,
        kp,
        "bots.connector.save",
        "Save and connect",
        None,
        ready,
        move |s| {
            s.bots_save_connector(kind);
        },
    )];
    if bot.connector(kind).is_some() {
        let armed = state
            .settings_ui()
            .confirm_armed(&crate::state::Confirm::BotConnectorRemove(format!(
                "{}/{}",
                bot.id,
                kind.slug()
            )));
        controls.push(destructive_action(
            state,
            kp,
            "bots.connector.remove",
            "Remove",
            armed,
            move |s| {
                s.bots_remove_connector(kind);
            },
        ));
    }
    rows.push(settings_action_row(
        cols,
        "Apply",
        form.apply_hint,
        controls,
    ));
    rows
}
