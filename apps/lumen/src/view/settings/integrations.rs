//! Integrations pane: review providers (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea) and task
//! providers (Linear, Jira) as expandable rows with a status chip. Opening a row shows its setup form
//! (URL, account, token), the connection test result with scopes and rate limit, the saved accounts and,
//! where the host supports it, device or browser sign-in.

use crate::view::theme::{FS_BODY, FS_LABEL, FS_MD, FS_SMALL, ICON_XL, RADIUS_MD, RADIUS_PILL};
use lumen_integrations::accounts::Provider;

use crate::state::{IntegrationAccountRow, IntegrationChip as Chip, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, control_fill, muted_line, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{control_border, dim, fg_text, green, over, red, wash};

/// Height of a provider row (reference: 57px pitch including the divider).
const ROW_H: f32 = 57.0;

macro_rules! mark {
    ($name:literal) => {
        include_str!(concat!("../../../../../assets/brand-marks/", $name, ".svg"))
    };
}

/// `(glyph, height / width)` of a provider row; `assets/brand-marks/SOURCES.tsv` records where each
/// mark comes from. Files with their own colours ignore the row tint, so the theme picks the file.
fn icon_for(provider: Provider, dark: bool) -> (&'static str, f32) {
    let source = match provider {
        // The GitHub file is 98 x 96; the box keeps that ratio so the mark is not stretched.
        Provider::GitHub if dark => return (mark!("github-white"), 96.0 / 98.0),
        Provider::GitHub => return (mark!("github-black"), 96.0 / 98.0),
        Provider::Linear if dark => mark!("linear-white"),
        Provider::Linear => mark!("linear-ink"),
        Provider::GitLab => mark!("gitlab"),
        Provider::Bitbucket => mark!("bitbucket"),
        Provider::AzureDevOps => mark!("azure-devops"),
        Provider::Gitea => mark!("gitea"),
        Provider::Jira => mark!("jira"),
    };
    (source, 1.0)
}

fn provider_icon(provider: Provider) -> El {
    let (source, ratio) = icon_for(provider, crate::theme_tokens::is_dark());
    El::icon(source, ICON_XL, brand_color(provider))
        .size(Size::Fixed(ICON_XL), Size::Fixed(ICON_XL * ratio))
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

fn chip_color(chip: Chip) -> Color {
    match chip {
        Chip::Connected => green(),
        Chip::Rejected | Chip::Unreachable => red(),
        // Not set up is a choice, not a fault: amber and red are kept for things that broke.
        _ => crate::view::theme::muted(),
    }
}

/// The widest status chip any provider shows.
fn chip_column_width(state: &State) -> f32 {
    Provider::ALL
        .into_iter()
        .map(|provider| chip_width(&tr(state.integrations().chip(provider).label())))
        .fold(0.0, f32::max)
}

fn chip_width(text: &str) -> f32 {
    crate::view::text::text_width_px_weight(text, FS_SMALL, lumen_framework::FontWeight::Medium)
        + 29.0
}

fn chip(chip: Chip) -> El {
    let text = tr(chip.label());
    let color = chip_color(chip);
    let text_w = crate::view::text::text_width_px_weight(
        &text,
        FS_SMALL,
        lumen_framework::FontWeight::Medium,
    ) + 1.0;
    row()
        .size(Size::Fixed(text_w + 28.0), Size::Fixed(24.0))
        .radius(RADIUS_PILL)
        .border(over(color, t().card), 1.0)
        .fill(wash(color, 24))
        .center()
        .child(
            El::text(text, FS_SMALL, color)
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
        )
}

fn provider_description(provider: Provider) -> &'static str {
    match provider {
        Provider::GitHub => "GitHub authentication via the gh CLI.",
        Provider::GitLab => "GitLab authentication via the glab CLI.",
        Provider::Bitbucket => {
            "Bitbucket Cloud authentication with a saved API token or environment variables."
        }
        Provider::AzureDevOps => {
            "Azure DevOps Repos authentication via token environment variables."
        }
        Provider::Gitea => "Gitea authentication via API token environment variables.",
        Provider::Linear => "Connect Linear to browse and link issues.",
        Provider::Jira => "Connect Jira Cloud or update Jira API token credentials.",
    }
}

fn provider_row(state: &State, kp: &str, cols: SettingsCols, provider: Provider) -> El {
    let ui = state.integrations();
    let open = ui.expanded() == Some(provider);
    let status = ui.chip(provider);
    let name = provider.label();
    let status_label = tr(status.label());
    let description = tr(provider_description(provider));
    let key = format!("{kp}settings.integrations.row.{}", provider.id());
    let w = cols.content_w;
    // Everything left of the status chip and the chevron; the description is cut with an
    // ellipsis only when even that is too narrow.
    // One status column as wide as the longest status, so chips and chevrons line up.
    let chip_w = chip_column_width(state);
    let text_w = (w - ICON_XL - 16.0 - chip_w - 4.0 * 12.0 - 8.0).max(140.0);
    // Two lines at most: the second is cut with an ellipsis, never the first.
    let mut desc_lines = crate::view::text::wrap_to_width(&description, 12.5, text_w, false);
    if desc_lines.len() > 2 {
        let rest = desc_lines.split_off(1).join(" ");
        desc_lines.push(fit_text(&rest, 12.5, text_w, false));
    }
    row()
        .key(key)
        .role("button")
        .label(format!("{name}: {status_label}"))
        .focusable(true)
        .size(
            Size::Grow(1.0),
            Size::Fixed(ROW_H.max(37.0 + 17.0 * desc_lines.len() as f32)),
        )
        .align(Align::Center)
        .gap(12.0)
        .on_press(move |s: &mut State| s.integrations_toggle(provider))
        .child(provider_icon(provider))
        .child(
            desc_lines.iter().fold(
                col()
                    .size(
                        Size::Fixed(text_w),
                        Size::Fixed(21.0 + 17.0 * desc_lines.len() as f32),
                    )
                    .justify(Justify::Center)
                    .gap(1.0)
                    .child(
                        El::text(name.to_owned(), FS_MD, fg_text())
                            .medium()
                            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                    ),
                |text_col, line| {
                    text_col.child(
                        El::text(line.clone(), FS_LABEL, dim())
                            .size(Size::Fixed(text_w), Size::Fixed(17.0)),
                    )
                },
            ),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(24.0))
                .justify(Justify::End)
                .child(chip(status)),
        )
        .child(crate::view::widgets::disclosure_chevron(
            format!("integrations.chev.{}", provider.id()),
            open,
            16.0,
            dim(),
        ))
}

/// Setup form of one provider: (field, label, description, placeholder).
type FormField = (SettingsField, &'static str, &'static str, &'static str);

fn form_fields(provider: Provider) -> Vec<FormField> {
    let url = |label, desc, placeholder| (SettingsField::IntegrationUrl, label, desc, placeholder);
    let token = |label, desc| {
        (
            SettingsField::IntegrationToken,
            label,
            desc,
            "Paste the token",
        )
    };
    match provider {
        Provider::GitHub => vec![
            url(
                "Enterprise URL",
                "Leave empty for github.com, or enter your enterprise host.",
                "https://github.internal",
            ),
            token(
                "Personal access token",
                "Stored in the secret store. Optional when the gh CLI is signed in.",
            ),
            (
                SettingsField::IntegrationClientId,
                "OAuth app client id",
                "For device sign-in without a token: your OAuth app (device flow enabled).",
                "Iv1.…",
            ),
        ],
        Provider::GitLab => vec![
            url(
                "GitLab URL",
                "Leave empty for gitlab.com, or enter your self-managed host.",
                "https://gitlab.internal",
            ),
            token(
                "Personal access token",
                "Scope api. Stored in the secret store. The glab CLI keeps working on its own.",
            ),
            (
                SettingsField::IntegrationClientId,
                "OAuth application id",
                "For device sign-in (GitLab 17.2+): an application with the device flow enabled.",
                "application id",
            ),
        ],
        Provider::Bitbucket => vec![
            (
                SettingsField::IntegrationWorkspace,
                "Workspace",
                "The workspace slug in bitbucket.org/<workspace>/<repository>.",
                "my-workspace",
            ),
            (
                SettingsField::IntegrationUser,
                "Email or username",
                "Needed for an API token or app password. Leave empty for a bearer access token.",
                "you@company.internal",
            ),
            token(
                "API token or access token",
                "Needs read and write access to pull requests.",
            ),
        ],
        Provider::AzureDevOps => vec![
            (
                SettingsField::IntegrationWorkspace,
                "Organization",
                "The organization in dev.azure.com/<organization>.",
                "my-org",
            ),
            (
                SettingsField::IntegrationProject,
                "Project",
                "Default project when a remote does not name one.",
                "my-project",
            ),
            token(
                "Personal access token",
                "Needs Code (read and write). The API version is negotiated automatically.",
            ),
        ],
        Provider::Gitea => vec![
            url(
                "Server URL",
                "Your Gitea or Forgejo host. Remotes on this host use it for pull requests.",
                "https://git.internal",
            ),
            token(
                "Access token",
                "Needs repository read and write. Sent only to this host.",
            ),
        ],
        Provider::Linear => vec![
            token(
                "API key",
                "Create one under Linear settings, API. Stored in the secret store.",
            ),
            (
                SettingsField::IntegrationClientId,
                "OAuth client id",
                "Optional: sign in through the browser with your own Linear OAuth app instead.",
                "client id",
            ),
        ],
        Provider::Jira => vec![
            url(
                "Site URL",
                "Jira Cloud (https://you.atlassian.net) or your own server.",
                "https://you.atlassian.net",
            ),
            (
                SettingsField::IntegrationUser,
                "Email",
                "Atlassian account email. Leave empty on Server/Data Center, which uses a personal access token.",
                "you@company.internal",
            ),
            token("API token", "From id.atlassian.com, security, API tokens."),
        ],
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
        .size(Size::Fixed(width), Size::Fixed(36.0))
        .fill(control_fill())
        .border(control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .on_press(move |s: &mut State| s.settings_focus_field(field))
        .child(El::text(dots, FS_MD, fg_text()))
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
        El::text(tr("Selected"), FS_BODY, green()).size(Size::Fixed(72.0), Size::Fixed(20.0))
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
            &[("account", crate::state::i18n::Arg::Str(&account.label))],
        ))
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(8.0)
        .child(
            El::text(
                fit_text(&title, 14.0, text_w, false).to_string(),
                FS_MD,
                fg_text(),
            )
            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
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
        parts.push(tr("Signed in through the CLI").to_string());
    }
    if !info.scopes.is_empty() {
        parts.push(format!("{}: {}", tr("Scopes"), info.scopes.join(", ")));
    } else if provider == Provider::GitHub && !info.user.is_empty() {
        parts.push(tr("Scopes: not reported (fine-grained token)").to_string());
    }
    if !info.rate.is_empty() {
        parts.push(format!("{}: {}", tr("Rate limit"), info.rate));
    }
    if !info.detail.is_empty() {
        parts.push(info.detail.clone());
    }
    parts.join(" · ")
}

/// Applies the "Show in Tasks" switch of one provider.
type SetShown = fn(&mut State, bool);

fn form_rows(state: &State, cols: SettingsCols, kp: &str, provider: Provider) -> Vec<El> {
    let mut out = Vec::new();
    let field_w = 280.0_f32.min((cols.content_w - 24.0).max(120.0));
    let ui = state.integrations();
    for (field, label, desc, placeholder) in form_fields(provider) {
        let control = if field == SettingsField::IntegrationToken {
            secret_field(state, kp, field, placeholder, field_w)
        } else {
            text_field(state, kp, field, placeholder, field_w)
        };
        out.push(settings_action_row(cols, label, desc, vec![control]));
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
    if provider == Provider::GitHub {
        buttons.push(action_button(
            state,
            kp,
            "integrations.cli.github",
            "Use gh token",
            |s: &mut State| s.integrations_use_cli(Provider::GitHub),
        ));
    }
    if matches!(provider, Provider::GitHub | Provider::GitLab) {
        buttons.push(action_button(
            state,
            kp,
            &format!("integrations.device.{id}"),
            "Sign in with device code",
            move |s: &mut State| s.integrations_device_start(provider),
        ));
    }
    if provider == Provider::Linear {
        buttons.push(action_button(
            state,
            kp,
            "integrations.oauth.linear",
            "Sign in with Linear",
            |s: &mut State| s.integrations_linear_oauth(),
        ));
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
            tr("Waiting for the browser").to_string()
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
    if accounts.len() > 1 || (accounts.len() == 1 && provider != Provider::GitHub) {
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

pub(super) fn integrations_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    for (title, desc, review) in [
        (
            "Review providers",
            "Connect hosts for pull and merge requests, checks and reviews.",
            true,
        ),
        (
            "Task providers",
            "Browse tasks and start workspaces with linked issue details.",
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

    use super::icon_for;

    const SOURCES: &str = include_str!("../../../../../assets/brand-marks/SOURCES.tsv");

    fn decisions(provider: Provider) -> Vec<&'static str> {
        SOURCES
            .lines()
            .skip(1)
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|cells| cells.first() == Some(&provider.id()))
            .filter_map(|cells| cells.get(6).copied())
            .collect()
    }

    #[test]
    fn integrations_with_a_recorded_mark_load_it() {
        for provider in Provider::ALL {
            let rows = decisions(provider);
            assert!(!rows.is_empty(), "{}: no row", provider.id());
            assert!(
                rows.iter()
                    .all(|decision| matches!(*decision, "allowed" | "non-official")),
                "{}: {rows:?}",
                provider.id()
            );
            for dark in [false, true] {
                let (svg, _) = icon_for(provider, dark);
                // The Gitea file keeps its XML declaration, as published.
                assert!(
                    svg.starts_with("<svg") || svg.starts_with("<?xml"),
                    "{}",
                    provider.id()
                );
                assert!(svg.contains("<svg"), "{}", provider.id());
            }
        }
    }
}
