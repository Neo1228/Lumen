//! Webhook rows.

use super::*;

pub(super) fn webhook_rows(
    state: &State,
    bot: &Bot,
    cols: SettingsCols,
    kp: &str,
    field_w: f32,
) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Webhooks",
        &crate::view::i18n::tr("korean.bots.signed_deliveries_from_github_or_linear_start_th"),
    )];
    for hook in &bot.webhooks {
        let id = hook.id.clone();
        let url = state.bots_webhook_url(bot, hook);
        let copied = url.clone();
        rows.push(settings_action_row(
            cols,
            &if hook.provider == WebhookProvider::Generic {
                crate::view::i18n::tr("phone.webhook_other").to_string()
            } else {
                format!("{} webhook", hook.provider.title())
            },
            &url,
            vec![
                action_button(
                    state,
                    kp,
                    &format!("bots.webhook.copy.{}", hook.id),
                    "settings.copy",
                    move |s| s.bots_copy_webhook_url(&copied),
                ),
                danger_button(
                    state,
                    kp,
                    &format!("bots.webhook.remove.{}", hook.id),
                    "Remove",
                    state
                        .settings_ui()
                        .confirm_armed(&crate::state::Confirm::BotWebhookRemove(hook.id.clone())),
                    move |s| s.bots_remove_webhook(&id),
                )
                .label(format!(
                    "{} {} webhook",
                    tr("Remove"),
                    hook.provider.title()
                )),
            ],
        ));
    }
    if !bot.webhooks.is_empty() {
        // A webhook sender is on the internet; this computer's address is not.
        rows.push(settings_info_row(
            "phone.webhook_reach_title",
            tr_args(
                "phone.webhook_not_public",
                &[(
                    "port",
                    Arg::Str(&state.settings_ui().mobile().port().to_string()),
                )],
            ),
        ));
    }
    let secret_ready = state
        .settings_ui()
        .text(SettingsField::BotWebhookSecret)
        .trim()
        .len()
        >= 8;
    rows.push(settings_action_row(
        cols,
        "Signing secret",
        &crate::view::i18n::tr("korean.bots.at_least_8_characters_stored_apart_from_the_bot"),
        vec![text_field(
            state,
            kp,
            SettingsField::BotWebhookSecret,
            "••••••••",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "Add a webhook",
        "Uses the signing secret above.",
        vec![
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.github",
                "GitHub",
                Some(tr_args(
                    "korean.settings.github_webhook",
                    &[("action", Arg::Str(&tr("Add")))],
                )),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::GitHub),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.linear",
                "Linear",
                Some(tr_args(
                    "korean.settings.linear_webhook",
                    &[("action", Arg::Str(&tr("Add")))],
                )),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::Linear),
            ),
            bots_controls::gated_button(
                state,
                kp,
                "bots.webhook.add.generic",
                "phone.webhook_other",
                Some(crate::view::i18n::tr("phone.webhook_add_other").to_string()),
                secret_ready,
                |s| s.bots_add_webhook(WebhookProvider::Generic),
            ),
        ],
    ));
    if bot
        .webhooks
        .iter()
        .any(|hook| hook.provider == WebhookProvider::Generic)
    {
        rows.push(settings_info_row(
            "phone.webhook_other",
            crate::view::i18n::tr("phone.webhook_other_how").to_string(),
        ));
    }
    rows
}
