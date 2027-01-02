//! Integrations pane: review providers (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea) and task
//! providers (Linear, Jira) as expandable rows with a status chip. Opening a row shows its setup form
//! (URL, account, token), the connection test result with scopes and rate limit, the saved accounts and,
//! where the host supports it, device or browser sign-in.

use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_EMPHASIS, FS_SMALL, ICON_LG, ICON_XL, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, ROW_DETAIL_H, SPACE_LG, SPACE_MD, control_border, dim, fg_text, green,
    reading_height, red,
};
use lumen_integrations::accounts::{FieldKind, Provider, SignIn};

use crate::state::{IntegrationAccountRow, IntegrationChip as Chip, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, control_fill, muted_line, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};
use crate::view::text::fit_text;
use crate::view::widgets::chip::{Chip as StatusChip, ChipTone};

/// Height of a provider row, the divider included.
const ROW_H: f32 = 56.0;

/// The provider's mark; `assets/brand-marks/SOURCES.tsv` records where each one comes from.
fn provider_icon(provider: Provider) -> El {
    crate::view::brand_marks::mark_el(provider.id(), ICON_XL, brand_color(provider))
        .unwrap_or_else(|| row().size(Size::Fixed(ICON_XL), Size::Fixed(ICON_XL)))
}

fn brand_color(provider: Provider) -> Color {
    match provider {
        Provider::GitHub => fg_text(),
        Provider::GitLab => Color::rgba(252, 109, 38, 255), // token-ignore: provider brand mark
        Provider::Bitbucket => Color::rgba(38, 132, 255, 255), // token-ignore: provider brand mark
        Provider::AzureDevOps => Color::rgba(56, 139, 253, 255), // token-ignore: provider brand mark
        Provider::Gitea => Color::rgba(96, 153, 38, 255), // token-ignore: provider brand mark
        Provider::Linear => Color::rgba(94, 106, 210, 255), // token-ignore: provider brand mark
        Provider::Jira => Color::rgba(38, 132, 255, 255), // token-ignore: provider brand mark
    }
}

fn connection_color(chip: Chip) -> Color {
    match chip {
        Chip::Connected => green(),
        Chip::Rejected | Chip::Unreachable => red(),
        // Not set up is a choice, not a fault: amber and red are kept for things that broke.
        _ => crate::view::theme::muted(),
    }
}

/// The widest status chip any provider shows.
fn connection_column_width(state: &State) -> f32 {
    Provider::ALL
        .into_iter()
        .map(|provider| connection_width(&tr(state.integrations().chip(provider).label())))
        .fold(0.0, f32::max)
}

fn connection_width(text: &str) -> f32 {
    crate::view::text::text_width_px_weight(text, FS_SMALL, lumen_framework::FontWeight::Medium)
        + 29.0
}

fn connection_chip(chip: Chip) -> El {
    let text = tr(chip.label());
    StatusChip::new(&text)
        .tone(ChipTone::Tint(connection_color(chip)))
        .width(connection_width(&text))
        .view()
}

fn provider_row(state: &State, kp: &str, cols: SettingsCols, provider: Provider) -> El {
    let ui = state.integrations();
    let open = ui.expanded() == Some(provider);
    let status = ui.chip(provider);
    let name = provider.label();
    let status_label = tr(status.label());
    let description = tr(provider.spec().description);
    let key = format!("{kp}settings.integrations.row.{}", provider.id());
    let w = cols.content_w;
    // Everything left of the status chip and the chevron; the description is cut with an
    // ellipsis only when even that is too narrow.
    // One status column as wide as the longest status, so chips and chevrons line up.
    let chip_w = connection_column_width(state);
    let text_w = (w - ICON_XL - 16.0 - chip_w - 4.0 * 12.0 - 8.0).max(140.0);
    // Two lines at most: the second is cut with an ellipsis, never the first.
    let mut desc_lines = crate::view::text::wrap_help(&description, FS_SMALL, text_w);
    let cut = desc_lines.len() > 2;
    if cut {
        let rest = desc_lines.split_off(1).join(" ");
        desc_lines.push(crate::view::settings::fields::fill_text(
            &rest, FS_SMALL, text_w,
        ));
    }
    row()
        .key(key)
        .role("button")
        .control()
        .label(if cut {
            format!("{name}: {status_label}. {description}")
        } else {
            format!("{name}: {status_label}")
        })
        .focusable(true)
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                ROW_H
                    .max(LINE_H_BODY + 2.0 * SPACE_MD + reading_height(FS_SMALL, desc_lines.len())),
            ),
        )
        .align(Align::Center)
        .gap(SPACE_LG)
        .on_press(move |s: &mut State| s.integrations_toggle(provider))
        .child(provider_icon(provider))
        .child(
            desc_lines.iter().fold(
                col()
                    .size(
                        Size::Fixed(text_w),
                        Size::Fixed(LINE_H_BODY + reading_height(FS_SMALL, desc_lines.len())),
                    )
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(name.to_owned(), FS_EMPHASIS, fg_text())
                            .medium()
                            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY)),
                    ),
                |text_col, line| {
                    text_col.child(
                        El::text(line.clone(), FS_SMALL, dim())
                            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    )
                },
            ),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(CONTROL_COMPACT))
                .justify(Justify::End)
                .child(connection_chip(status)),
        )
        .child(crate::view::widgets::disclosure_chevron(
            format!("integrations.chev.{}", provider.id()),
            open,
            ICON_LG,
            dim(),
        ))
}

/// The settings input behind one form field.
const fn input(kind: FieldKind) -> SettingsField {
    match kind {
        FieldKind::Url => SettingsField::IntegrationUrl,
        FieldKind::Token => SettingsField::IntegrationToken,
        FieldKind::ClientId => SettingsField::IntegrationClientId,
        FieldKind::Workspace => SettingsField::IntegrationWorkspace,
        FieldKind::User => SettingsField::IntegrationUser,
        FieldKind::Project => SettingsField::IntegrationProject,
    }
}

fn secret_field(
    state: &State,
    kp: &str,
    field: SettingsField,
    placeholder: &str,
    width: f32,
) -> El {
    let ui = state.settings_ui();
    if ui.focus() == Some(field) || ui.text(field).is_empty() {
        return text_field(state, kp, field, placeholder, width);
    }
    // Not focused: show dots, never the token.
    let dots = "•".repeat(ui.text(field).chars().count().min(24));
    let key = format!("{kp}settings.field.{}", field.slug());
    row()
        .key(key)
        .role("text")
        .label(tr(placeholder))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
        .fill(control_fill())
        .border(control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .align(Align::Center)
        .on_press(move |s: &mut State| s.settings_focus_field(field))
        .child(El::text(dots, FS_EMPHASIS, fg_text()))
}

fn account_row(
    state: &State,
    kp: &str,
    cols: SettingsCols,
    provider: Provider,
    account: &IntegrationAccountRow,
) -> El {
    let id = account.id.clone();
    let detail = if account.detail.is_empty() {
        String::new()
    } else {
        format!(" — {}", account.detail)
    };
    let title = format!("{}{detail}", account.label);
    let text_w = (cols.content_w - 140.0).max(120.0);
    let control = if account.selected {
        El::text(tr("Selected"), FS_BODY, green()).size(Size::Fixed(72.0), Size::Fixed(LINE_H_BODY))
    } else {
        action_button(
            state,
            kp,
            &format!("integrations.use.{}.{}", provider.id(), account.id),
            "Use",
            move |s: &mut State| s.integrations_select(provider, &id),
        )
        .label(crate::view::i18n::tr_args(
            "korean.settings.use",
            &[("account", lumen_i18n::Arg::Str(&account.label))],
        ))
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            El::text(
                fit_text(&title, FS_EMPHASIS, text_w, false),
                FS_EMPHASIS,
                fg_text(),
            )
            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY)),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(control)
}

fn status_text(state: &State, provider: Provider) -> String {
    let info = state.integrations().provider(provider);
    let mut parts: Vec<String> = Vec::new();
    if !info.user.is_empty() {
        parts.push(format!("{} {}", tr("Signed in as"), info.user));
    } else if info.cli_authed {
        parts.push(tr("Signed in through the CLI"));
    }
    if !info.scopes.is_empty() {
        parts.push(format!("{}: {}", tr("Scopes"), info.scopes.join(", ")));
    } else if let Some(note) = provider.spec().unreported_scopes
        && !info.user.is_empty()
    {
        parts.push(tr(note));
    }
    if !info.rate.is_empty() {
        parts.push(format!("{}: {}", tr("Rate limit"), info.rate));
    }
    if !info.detail.is_empty() {
        parts.push(info.detail);
    }
    parts.join(" · ")
}

/// Applies the "Show in Tasks" switch of one provider.
type SetShown = fn(&mut State, bool);

fn form_rows(state: &State, cols: SettingsCols, kp: &str, provider: Provider) -> Vec<El> {
    let mut out = Vec::new();
    let field_w = 280.0_f32.min((cols.content_w - 24.0).max(120.0));
    let ui = state.integrations();
    let spec = provider.spec();
    for part in spec.fields {
        let (field, placeholder) = (input(part.kind), part.placeholder);
        let control = if part.kind == FieldKind::Token {
            secret_field(state, kp, field, placeholder, field_w)
        } else {
            text_field(state, kp, field, placeholder, field_w)
        };
        out.push(settings_action_row(
            cols,
            part.label,
            part.help,
            vec![control],
        ));
    }
    let id = provider.id();
    let mut buttons: Vec<El> = vec![action_button(
        state,
        kp,
        &format!("integrations.save.{id}"),
        "Save and test",
        move |s: &mut State| s.integrations_save(provider),
    )];
    if !ui.accounts(provider).is_empty() {
        buttons.push(action_button(
            state,
            kp,
            &format!("integrations.test.{id}"),
            "Test",
            move |s: &mut State| s.integrations_test(provider),
        ));
        buttons.push(action_button(
            state,
            kp,
            &format!("integrations.add.{id}"),
            "Add another",
            move |s: &mut State| s.integrations_add_another(provider),
        ));
        buttons.push(action_button(
            state,
            kp,
            &format!("integrations.disconnect.{id}"),
            "Disconnect",
            move |s: &mut State| s.integrations_disconnect(provider),
        ));
    }
    for sign_in in spec.sign_in {
        buttons.push(match sign_in {
            SignIn::CliToken => action_button(
                state,
                kp,
                &format!("integrations.cli.{id}"),
                "Use gh token",
                move |s: &mut State| s.integrations_use_cli(provider),
            ),
            SignIn::DeviceCode => action_button(
                state,
                kp,
                &format!("integrations.device.{id}"),
                "Sign in with device code",
                move |s: &mut State| s.integrations_device_start(provider),
            ),
            SignIn::LinearOAuth => action_button(
                state,
                kp,
                "integrations.oauth.linear",
                "Sign in with Linear",
                |s: &mut State| s.integrations_linear_oauth(),
            ),
        });
    }
    let prefs = state.pane_prefs();
    let shown_in_tasks: Option<(bool, SetShown)> = match provider {
        Provider::GitHub => Some((prefs.task_show_github, |s, on| {
            s.set_task_provider_shown("github", on);
        })),
        Provider::GitLab => Some((prefs.task_show_gitlab, |s, on| {
            s.set_task_provider_shown("gitlab", on);
        })),
        Provider::Linear => Some((prefs.task_show_linear, |s, on| {
            s.set_task_provider_shown("linear", on);
        })),
        Provider::Jira => Some((prefs.task_show_jira, |s, on| {
            s.set_task_provider_shown("jira", on);
        })),
        Provider::Bitbucket | Provider::AzureDevOps | Provider::Gitea => None,
    };
    if let Some((on, set)) = shown_in_tasks {
        out.push(settings_switch_row(
            state,
            cols,
            "ui_polish.integrations.show_in_tasks",
            "ui_polish.integrations.show_in_tasks_desc",
            on,
            &format!("{kp}settings.integrations.tasks.{id}"),
            set,
        ));
    }
    out.push(settings_action_row(
        cols,
        "Connection",
        provider.scopes_hint(),
        buttons,
    ));
    if let Some(device) = ui.device().filter(|d| d.provider == provider) {
        let code = if device.user_code.is_empty() {
            tr("Waiting for the browser")
        } else {
            format!("{} {}", tr("Enter this code:"), device.user_code)
        };
        out.push(settings_action_row(
            cols,
            "Sign-in in progress",
            &code,
            vec![
                action_button(
                    state,
                    kp,
                    "integrations.signin.open",
                    "Open page",
                    |s: &mut State| {
                        s.integrations_open_verification();
                    },
                ),
                action_button(
                    state,
                    kp,
                    "integrations.signin.cancel",
                    "Cancel",
                    |s: &mut State| {
                        s.integrations_cancel_signin();
                    },
                ),
            ],
        ));
    }
    let accounts = ui.accounts(provider);
    if accounts.len() > 1 || (accounts.len() == 1 && spec.lone_account_row) {
        for account in &accounts {
            out.push(account_row(state, kp, cols, provider, account));
        }
    }
    let status = status_text(state, provider);
    if !status.is_empty() {
        out.push(settings_info_row("Status", status));
    }
    if !ui.note().is_empty() {
        out.push(muted_line(ui.note().to_owned(), cols.content_w - 40.0));
    }
    out
}

pub(in crate::view) fn integrations_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    for (title, desc, review) in [
        (
            "Review providers",
            "Sign in to a code host to see its pull requests, checks and reviews here.",
            true,
        ),
        (
            "Task providers",
            "Read your issues here and open a workspace that already knows the issue.",
            false,
        ),
    ] {
        rows.push(settings_group_marker_desc(title, desc));
        for provider in Provider::ALL
            .into_iter()
            .filter(|p| p.is_review() == review)
        {
            rows.push(anchored(
                state,
                kp,
                &format!("integrations-{}", provider.id()),
                provider_row(state, kp, cols, provider),
            ));
            if state.integrations().expanded() == Some(provider) {
                rows.extend(form_rows(state, cols, kp, provider));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use lumen_integrations::accounts::Provider;

    #[test]
    fn every_integrations_provider_has_a_brand_mark() {
        for provider in Provider::ALL {
            assert!(
                crate::view::brand_marks::mark(provider.id()).is_some(),
                "{}",
                provider.id()
            );
        }
    }
}
