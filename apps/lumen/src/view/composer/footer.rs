//! The workspace footer under the composer: machine, folder, branch and provider chips.

use crate::icons::{self, AppIcon};
use crate::state::{COMPOSER_FOOTER_CHIP_H, COMPOSER_FOOTER_H, COMPOSER_FOOTER_MT};
use crate::theme_tokens::{SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::text::{fit_mono_text, fit_text, mono_width, text_width_px};
use crate::view::theme::ICON_SM;
use crate::view::theme::{FS_TINY, RADIUS_MD, dim, edges, inline_code};
use crate::view::widgets::{ghost_hover_fill, is_hovered};
use lumen_i18n::Arg;

/// Workspace footer: 12px icon, `gap-1.5`, `px-3`.
const FOOTER_ICON_PX: f32 = ICON_SM;

const FOOTER_GAP_PX: f32 = SPACE_SM;

const FOOTER_PAD_X_PX: f32 = SPACE_XL;

/// A footer chip: glyph, label, copy key and value (none for the machine), monospace label.
type FooterChip = (AppIcon, String, Option<(&'static str, String)>, bool);

/// `NativeChatComposerWorkspace`: `mt-1 flex h-5.5 gap-1.5 px-3 text-2xs` under the card, faint:
/// machine, workspace folder and branch (or detached commit). The folder and branch copy on press.
pub(super) fn workspace_footer(state: &State, chat_w: f32) -> El {
    let folder = state
        .cwd()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| state.cwd_display());
    let branch = state.workspace_branch();
    let size = FS_TINY;
    let icon = FOOTER_ICON_PX;
    let gap = FOOTER_GAP_PX;
    let budget = (chat_w - 24.0).max(60.0);
    let provider_chip = state.provider_headers_chip();
    let provider_tooltip = state.provider_headers_tooltip();
    let provider_w = provider_chip.as_ref().map_or(0.0, |label| {
        (icon + 4.0 + text_width_px(label, size, false) + 12.0)
            .ceil()
            .min(120.0)
    });
    let chips_budget = (budget
        - if provider_chip.is_some() {
            provider_w + gap
        } else {
            0.0
        }
        - gap)
        .max(40.0);
    // Chips `(icon, label, key, mono)`; folder, then branch (host chip only for remote hosts).
    let mut chips: Vec<FooterChip> = Vec::new();
    // A remote chat shows the host and its folder there; the local ones do not apply.
    let remote = state.active_remote_chat();
    let (folder, folder_value) = match remote {
        Some(chat) => (
            chat.workspace
                .rsplit(['/', '\\'])
                .find(|part| !part.is_empty())
                .unwrap_or(&chat.workspace)
                .to_owned(),
            chat.workspace.clone(),
        ),
        None => (folder.clone(), folder),
    };
    if let Some(chat) = remote {
        chips.push((
            AppIcon::Server,
            tr_args(
                "terminal_browser.remote.footer",
                &[("host", Arg::Str(&chat.label))],
            ),
            Some(("composer.footer.host", chat.host.host.clone())),
            false,
        ));
    }
    chips.push((
        AppIcon::Folder,
        folder,
        Some(("composer.footer.folder", folder_value)),
        false,
    ));
    if let Some(label) = branch.filter(|_| remote.is_none()) {
        let detached = crate::state::is_detached_head(&label);
        let shown = if detached {
            tr_args(
                "chat.composer.commit_not_branch",
                &[("label", Arg::Str(&label))],
            )
        } else {
            label.clone()
        };
        chips.push((
            if detached {
                AppIcon::GitCommit
            } else {
                AppIcon::GitBranch
            },
            shown,
            Some(("composer.footer.branch", label)),
            true,
        ));
    }
    let chip_w = |(_, label, copy, mono): &FooterChip| {
        let text = if *mono {
            mono_width(label, size)
        } else {
            text_width_px(label, size, false)
        };
        // Button `xs` with an icon: `px-1.5 gap-1`; the machine is plain text.
        (icon + 4.0 + text + if copy.is_some() { 12.0 } else { 0.0 }).ceil()
    };
    while chips.len() > 1
        && chips.iter().map(chip_w).sum::<f32>() + FOOTER_GAP_PX * (chips.len() - 1) as f32
            > chips_budget
    {
        chips.remove(0);
    }
    let mut line = row()
        .size(Size::Fixed(chat_w), Size::Fixed(COMPOSER_FOOTER_H))
        .padding(edges(
            FOOTER_PAD_X_PX,
            COMPOSER_FOOTER_MT,
            FOOTER_PAD_X_PX,
            0.0,
        ))
        .gap(gap)
        .align(Align::Center);
    for chip in chips {
        let width = chip_w(&chip).min(chips_budget);
        let (glyph, label, copy, mono) = chip;
        let fitted = if mono {
            fit_mono_text(&label, size, (width - icon - 4.0 + 2.0).max(24.0))
        } else {
            fit_text(&label, size, (width - icon - 4.0 + 2.0).max(24.0), false)
        };
        let text = if mono {
            El::mono(fitted.clone(), size, dim())
        } else {
            El::text(fitted.clone(), size, dim())
        }
        .size(
            Size::Fixed(text_width_px(&fitted, size, false).max(mono_width(&fitted, size)) + 1.0),
            Size::Fixed(16.0),
        );
        let mut el = row()
            .size(Size::Fixed(width), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
            .gap(SPACE_XS)
            .align(Align::Center)
            // A chip that copies says so under the pointer: it is not a picker.
            .child(El::icon(
                icons::svg(
                    if copy.as_ref().is_some_and(|(key, _)| is_hovered(state, key)) {
                        AppIcon::Copy
                    } else {
                        glyph
                    },
                ),
                icon,
                dim(),
            ))
            .child(text);
        if let Some((key, value)) = copy {
            let hovered = is_hovered(state, key);
            el = crate::view::widgets::press::Pressable::new(
                key,
                tr_args("chat.composer.copy", &[("value", Arg::Str(&value))]),
            )
            .frame(el)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
            .fill(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.copy_text(&value, "workspace");
            });
        }
        line = line.child(el);
    }
    if let (Some(label), Some(tooltip)) = (provider_chip, provider_tooltip) {
        let fitted = fit_text(&label, size, (provider_w - icon - 8.0).max(20.0), false);
        let mut el = row()
            .key("composer.provider_headers")
            .role("status")
            .label(tooltip)
            .size(Size::Fixed(provider_w), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
            .gap(SPACE_XS)
            .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .fill(inline_code())
            .child(El::icon(icons::svg(AppIcon::Server), icon, dim()));
        el = el.child(El::text(fitted.clone(), size, dim()).size(
            Size::Fixed((text_width_px(&fitted, size, false) + 1.0).ceil()),
            Size::Fixed(16.0),
        ));
        line = line.child(el);
    }
    line
}
