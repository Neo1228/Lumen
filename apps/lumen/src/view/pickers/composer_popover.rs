//! Composer popovers anchored to their chips: the combined model + effort popover over the model
//! pill (`NativeChatSessionOptionPickers`: search, provider groups, effort slider) and the
//! permission-mode menu over the mode chip (`NativeChatPermissionModePicker`).

use crate::icons::{self, AppIcon};
use crate::state::ApprovalMode;
use crate::state::i18n::Arg;
use crate::state::{PickerKind, ProviderFix};
use crate::view::composer_chrome;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_TINT, ICON_LG_PLUS, RADIUS_CARD, RADIUS_XXS};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, dim, edges, fg_text, muted, over, wash, yellow,
};
use crate::view::theme::{ICON_LG, RADIUS_SM};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered, spacer,
};
use lumen_framework::{AccessInfo, Live};
use lumen_provider::{Effort, HarnessMode, ModelSpec};

/// Model popover: wide enough for a model name beside its badge, `rounded-xl` border.
const MODEL_W: f32 = 440.0;
const SEARCH_H: f32 = 48.0;
const ROW_H: f32 = 32.0;
const HEADER_H: f32 = 24.0;
/// A header that carries the button to connect its provider.
const HEADER_FIX_H: f32 = 28.0;
/// `CommandList` cap (`max-h-[233px]`) and the list's `p-1`.
const LIST_MAX_H: f32 = 233.0;
const LIST_PAD: f32 = 4.0;
const FOOTER_H: f32 = 37.0;
const SIDE_OFFSET: f32 = 4.0;
/// Slider geometry (`NativeChatEffortSlider`): `h-7` hit area, `h-4` track, `size-5.5` thumb.
const SLIDER_H: f32 = 28.0;
const TRACK_H: f32 = 16.0;
const THUMB: f32 = 22.0;
const STOP_GAP: f32 = 48.0;
/// Permission menu: `w-72`.
const MODE_W: f32 = 288.0;
const MODE_ROW_H: f32 = 46.0;

/// Where the pill and chip sit, from the composer card's edges (see `composer::composer_row`).
const CARD_PAD: f32 = 7.0;
/// Right of the pill: Send, mic and the context ring with their gaps.
const PILL_RIGHT_FROM_CARD: f32 = CARD_PAD + 38.0 + 6.0 + 32.0 + 6.0 + 28.0 + 6.0;

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

const ASTERISK: &str =
    lucide!(r#"<path d="M12 6v12"/><path d="M17.196 9 6.804 15"/><path d="m6.804 9 10.392 6"/>"#);
const HEXAGON: &str = lucide!(
    r#"<path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/>"#
);
const SPARKLES: &str = lucide!(
    r#"<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>"#
);

/// The glyph and tint of an agent / backend (`AgentIcon`): the CLIs keep their own mark.
pub(in crate::view) fn provider_glyph(provider: &str) -> (&'static str, Color) {
    // Neighbours in the rail must not look alike: the direct Anthropic API is the Claude mark
    // without the colour of the Claude Code CLI, and the two gateway entries differ.
    match provider {
        "anthropic" => {
            if let Some((svg, _)) = super::brand::brand_glyph(provider) {
                return (svg, muted());
            }
        }
        "opengateway" => return (icons::svg(AppIcon::Globe), muted()),
        "opengateway-agent" => return (icons::svg(AppIcon::Bot), muted()),
        _ => {}
    }
    if let Some((svg, tint)) = super::brand::brand_glyph(provider) {
        return (svg, tint.unwrap_or_else(fg_text));
    }
    match provider {
        "claude-cli" => (ASTERISK, crate::view::brand::CLAUDE_ORANGE),
        "codex-cli" => (HEXAGON, fg_text()),
        _ => (SPARKLES, muted()),
    }
}

/// Agent rail (`NativeChatHarnessSwitcher`): one tile per provider, narrowing the list.
const RAIL_W: f32 = 44.0;
const TILE: f32 = 28.0;
const TILE_GAP: f32 = 2.0;

fn agent_rail(state: &State, h: f32) -> El {
    let mut rail = col()
        .key("picker.agents")
        .role("group")
        .label(tr("picker.agents"))
        .size(Size::Fixed(RAIL_W), Size::Fixed(h))
        .padding(Edges::all((RAIL_W - TILE) / 2.0))
        .gap(TILE_GAP)
        .clip();
    let current = state.settings().provider.to_owned();
    let only = state.provider_filter().map(str::to_owned);
    for (id, label) in state.model_providers() {
        let key = format!("provider.{id}");
        let active = only.as_deref() == Some(id.as_str()) || (only.is_none() && id == current);
        let hovered = is_hovered(state, &key);
        let (glyph, tint) = provider_glyph(&id);
        let pick = id.clone();
        rail = rail.child(
            row()
                .key(key)
                .role("button")
                .label(label)
                .checked(only.as_deref() == Some(id.as_str()))
                .size(Size::Fixed(TILE), Size::Fixed(TILE))
                .radius(RADIUS_MD)
                .fill(if active || hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .on_press(move |s: &mut State| s.toggle_provider_filter(&pick))
                .child(El::icon(glyph, ICON_LG_PLUS, tint)),
        );
    }
    rail
}

/// One entry of the model list: a provider header or a model (index into `filtered_models`).
enum Item {
    Header {
        label: String,
        /// Set when nothing in the group can answer: the provider to set up.
        missing: Option<(String, Option<ProviderFix>)>,
    },
    Model(usize),
}

pub(in crate::view) fn is_anchored(kind: PickerKind) -> bool {
    matches!(
        kind,
        PickerKind::Models | PickerKind::Efforts | PickerKind::Modes
    )
}

fn items(state: &State, models: &[ModelSpec]) -> Vec<Item> {
    let grouped = models
        .iter()
        .skip(1)
        .any(|model| model.provider != models[0].provider);
    let mut out = Vec::with_capacity(models.len() + 4);
    let mut last: Option<&str> = None;
    for (index, model) in models.iter().enumerate() {
        if grouped && last != Some(model.provider.as_str()) {
            // A provider that cannot answer says so once, here, with the way to fix it beside
            // it; the reason stays in each row's accessible name.
            let missing = (!model.available)
                .then(|| (model.provider.clone(), state.provider_fix(&model.provider)));
            out.push(Item::Header {
                label: model.provider_label.clone(),
                missing,
            });
        }
        last = Some(model.provider.as_str());
        out.push(Item::Model(index));
    }
    out
}

/// Whether the header above model `index` already says the provider is not set up.
fn grouped_missing(items: &[Item], index: usize) -> bool {
    let at = items
        .iter()
        .position(|item| matches!(item, Item::Model(i) if *i == index))
        .unwrap_or(0);
    items[..at]
        .iter()
        .rev()
        .find_map(|item| match item {
            Item::Header { missing, .. } => Some(missing.is_some()),
            Item::Model(_) => None,
        })
        .unwrap_or(false)
}

fn item_h(item: &Item) -> f32 {
    match item {
        Item::Header { missing, .. } => {
            if missing.is_some() {
                HEADER_FIX_H
            } else {
                HEADER_H
            }
        }
        Item::Model(_) => ROW_H,
    }
}

/// The items to draw: the window that keeps `active` in view inside the list cap, and its height.
fn window(items: &[Item], active: usize, cap: f32) -> (usize, usize, f32) {
    let at = items
        .iter()
        .position(|item| matches!(item, Item::Model(i) if *i == active))
        .unwrap_or(0);
    let mut start = 0;
    let mut end = items.len();
    let total: f32 = items.iter().map(item_h).sum();
    if total > cap {
        // Slide so the active row is the last whole row visible, then fill what is left.
        let mut used = 0.0;
        start = at;
        end = at + 1;
        used += items.get(at).map_or(0.0, item_h);
        while start > 0 && used + item_h(&items[start - 1]) <= cap / 2.0 {
            start -= 1;
            used += item_h(&items[start]);
        }
        while end < items.len() && used + item_h(&items[end]) <= cap {
            used += item_h(&items[end]);
            end += 1;
        }
        while start > 0 && used + item_h(&items[start - 1]) <= cap {
            start -= 1;
            used += item_h(&items[start]);
        }
    }
    // A header whose models were cut off the end is left out.
    while end > start + 1 && matches!(items[end - 1], Item::Header { .. }) {
        end -= 1;
    }
    let h = items[start..end].iter().map(item_h).sum();
    (start, end, h)
}

/// The popover for the open composer picker, with its click-away scrim; `None` for other pickers.
pub(in crate::view) fn composer_popover(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    body_h: f32,
    composer_h: f32,
) -> Option<El> {
    let kind = state.picker().kind;
    if !is_anchored(kind) {
        return None;
    }
    let paint = state.composer_paint(chat_w, body_h);
    let card_top = body_h - composer_h + 8.0;
    let card_bottom = card_top + paint.geometry.card_h();
    // The 32 px control row sits 7 px above the card's bottom edge.
    let row_center = card_bottom - CARD_PAD - 16.0;
    let lane_left = ((pane_w - chat_w) / 2.0).max(0.0);
    let (panel, w, h, anchor_x, anchor_top) = if kind == PickerKind::Modes {
        let (panel, h) = mode_panel(state);
        let chip_left = lane_left + CARD_PAD + composer_chrome::ICON_BTN_PX + 2.0;
        (panel, MODE_W, h, chip_left, row_center - 14.0)
    } else {
        let model_w = MODEL_W.min(pane_w - 16.0);
        let (panel, h) = model_panel(state, model_w);
        let pill_right =
            lane_left + chat_w - PILL_RIGHT_FROM_CARD - composer_chrome::draft_mark_width(state);
        (panel, model_w, h, pill_right - model_w, row_center - 12.0)
    };
    let x = anchor_x.clamp(8.0, (pane_w - w - 8.0).max(8.0));
    let y = (anchor_top - SIDE_OFFSET - h).max(8.0);
    let scrim = row()
        .key("picker.scrim")
        .role("button")
        .label(tr("picker.close"))
        .size(Size::Fixed(pane_w), Size::Fixed(body_h))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.set_picker(PickerKind::None));
    let mut layers = vec![scrim];
    layers.extend(crate::view::widgets::drop_shadow(
        x,
        y,
        w,
        h,
        12.0,
        8.0,
        24.0,
        (0.5, 0.18),
    ));
    layers.push(panel.absolute(x, y));
    Some(
        row()
            .size(Size::Fixed(pane_w), Size::Fixed(body_h))
            .absolute(0.0, 0.0)
            .layer(1)
            .children(layers),
    )
}

fn surface(key: &str, label: String, w: f32, h: f32) -> El {
    col()
        .key(key)
        .enter(crate::view::widgets::enter::popover(
            key,
            crate::view::widgets::enter::Side::Top,
        ))
        .role("dialog")
        .label(label)
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(t().popover)
        .border(over(t().menu_border, t().popover), 1.0)
        .radius(RADIUS_CARD)
        .clip()
        .gap(0.0)
}

fn model_panel(state: &State, width: f32) -> (El, f32) {
    let models = state.filtered_models();
    let list = items(state, &models);
    let active = state.picker().index.min(models.len().saturating_sub(1));
    let connected = state.has_connection();
    let (start, end, rows_h) = if !connected {
        (0, 0, super::rows::CONNECT_EMPTY_H)
    } else if models.is_empty() {
        (0, 0, 56.0)
    } else {
        window(&list, active, LIST_MAX_H - 2.0 * LIST_PAD)
    };
    let providers = if connected {
        state.model_providers().len()
    } else {
        0
    };
    let rail_need = if providers > 1 {
        providers as f32 * (TILE + TILE_GAP) + (RAIL_W - TILE) - TILE_GAP
    } else {
        0.0
    };
    let list_h = (rows_h + 2.0 * LIST_PAD).max(rail_need.min(LIST_MAX_H + 8.0));
    let stops = state.effort_stops();
    let footer_h = if stops.len() > 1 { FOOTER_H } else { 0.0 };
    // Border 1 + search + rule + list + footer.
    let h = 2.0 + SEARCH_H + 1.0 + list_h + footer_h;
    let inner_w = width - 2.0;
    let rail = providers > 1;
    let list_w = if rail {
        inner_w - RAIL_W - 1.0
    } else {
        inner_w
    };
    let mut panel = surface("picker.panel", tr("picker.title.models"), width, h)
        .child(search_row(state, inner_w))
        .child(hairline(t().menu_border, 1.0));
    let mut listbox = col()
        .key("picker.list")
        .role("listbox")
        .label(tr("picker.title.models"))
        .access(AccessInfo::default().with_live(Live::Polite))
        .size(Size::Fixed(list_w), Size::Fixed(list_h))
        .padding(Edges::all(LIST_PAD))
        .gap(0.0);
    if !connected {
        listbox = listbox.child(super::rows::connect_empty(state, list_w - 2.0 * LIST_PAD));
    } else if models.is_empty() {
        listbox = listbox.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(rows_h))
                .center()
                .child(fixed_label(
                    &fit_text(&tr("picker.empty.models"), FS_BODY, list_w - 16.0, false),
                    FS_BODY,
                    muted(),
                    20.0,
                )),
        );
    }
    let row_w = list_w - 2.0 * LIST_PAD;
    for item in &list[start..end] {
        listbox = listbox.child(match item {
            Item::Header { label, missing } => header_row(state, label, missing.as_ref(), row_w),
            Item::Model(i) => {
                let listed = grouped_missing(&list, *i);
                model_item(state, &models[*i], *i, *i == active, listed, row_w)
            }
        });
    }
    if rail {
        panel = panel.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(list_h))
                .child(agent_rail(state, list_h))
                .child(
                    row()
                        .size(Size::Fixed(1.0), Size::Fixed(list_h))
                        .fill(t().menu_border),
                )
                .child(listbox),
        );
    } else {
        panel = panel.child(listbox);
    }
    if footer_h > 0.0 {
        panel = panel
            .child(hairline(t().menu_border, 1.0))
            .child(effort_footer(state, &stops, inner_w, footer_h - 1.0));
    }
    (panel, h)
}

fn search_row(state: &State, w: f32) -> El {
    let query = state.picker().query;
    let preedit = state.picker().preedit;
    let empty = query.is_empty() && preedit.is_empty();
    let font = FS_BODY + 1.0;
    let chip = account_chip(state);
    let chip_w = chip.as_ref().map_or(0.0, |_| ACCOUNT_W + 10.0);
    let budget = (w - 32.0 - 16.0 - 12.0 - chip_w).max(20.0);
    let (shown, color, preedit_shown) = if preedit.is_empty() {
        let text = if query.is_empty() {
            tr("picker.placeholder.models")
        } else {
            query.to_owned()
        };
        (
            fit_text(&text, font, budget, false),
            if query.is_empty() { dim() } else { fg_text() },
            String::new(),
        )
    } else {
        let pre = fit_text(preedit, font, (budget - 2.0).max(1.0), false);
        let pre_w = text_width_px(&pre, font, false) + 1.0;
        let room = (budget - pre_w - 1.0).max(0.0);
        let q = if room > 4.0 && !query.is_empty() {
            fit_text(query, font, room - 1.0, false)
        } else {
            String::new()
        };
        (q, fg_text(), pre)
    };
    let access = if preedit.is_empty() {
        AccessInfo::default()
            .with_value(query)
            .with_selection(query.len(), query.len())
    } else {
        let mut value = String::with_capacity(query.len() + preedit.len());
        value.push_str(query);
        value.push_str(preedit);
        AccessInfo::default()
            .with_value(value.clone())
            .with_selection(value.len(), value.len())
    };
    let mut bar = row()
        .key("picker.query")
        .role("text")
        .focusable(true)
        .label(tr("picker.placeholder.models"))
        .access(access)
        .size(Size::Fixed(w), Size::Fixed(SEARCH_H))
        .padding(edges(16.0, 0.0, 16.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_LG, muted()));
    if !shown.is_empty() {
        bar = bar.child(fixed_label(&shown, font, color, 20.0));
    }
    if !preedit_shown.is_empty() {
        let pre_w = (text_width_px(&preedit_shown, font, false) + 1.0).ceil();
        bar = bar.child(
            El::text(preedit_shown, font, t().primary).size(Size::Fixed(pre_w), Size::Fixed(20.0)),
        );
    }
    bar = bar
        .child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(16.0))
                .fill(if empty { dim() } else { fg_text() })
                .radius(RADIUS_XXS),
        )
        .child(spacer());
    if let Some(chip) = chip {
        bar = bar.child(chip);
    }
    bar
}

/// What the button of a provider that cannot answer says and does.
pub(super) fn connect_action(fix: Option<ProviderFix>) -> (String, ProviderFix) {
    fix.map_or_else(
        || (tr("surfaces.picker.connect"), ProviderFix::AddKey),
        |fix| (tr(fix.label_id()), fix),
    )
}

const ACCOUNT_W: f32 = 150.0;

/// The account the models are listed for; pressing it cycles the saved profiles.
fn account_chip(state: &State) -> Option<El> {
    let name = state.account_active_name();
    let count = state.accounts_profile_count();
    let shown = fit_text(&name, FS_TINY, 96.0, false);
    let label = if count > 1 {
        tr_args(
            "picker.account.label_count",
            &[("name", Arg::Str(&shown)), ("count", Arg::Usize(count))],
        )
    } else {
        tr_args("picker.account.label", &[("name", Arg::Str(&shown))])
    };
    let key = "picker.account";
    let hovered = is_hovered(state, key);
    Some(
        crate::view::widgets::press::Pressable::new(
            key,
            tr_args("picker.account.switch_aria", &[("name", Arg::Str(&name))]),
        )
        .rest(if hovered {
            crate::theme_tokens::fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(ACCOUNT_W), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .padding(Edges::xy(6.0, 0.0))
                .align(Align::Center)
                .child(fixed_label_medium(
                    &fit_text(&label, FS_TINY, ACCOUNT_W - 12.0, false),
                    FS_TINY,
                    if hovered { fg_text() } else { muted() },
                    15.0,
                )),
            |s: &mut State| s.accounts_cycle_profile(),
        ),
    )
}

fn header_row(
    state: &State,
    label: &str,
    missing: Option<&(String, Option<ProviderFix>)>,
    w: f32,
) -> El {
    let text = if missing.is_some() {
        format!("{label} · {}", tr("bots.not_connected"))
    } else {
        label.to_owned()
    };
    // Every provider that cannot answer offers a way to set it up: its own step (add a key, sign
    // in, install) or, without one, its account setup.
    let fix = missing.map(|(provider, fix)| {
        let (title, fix) = connect_action(*fix);
        (provider.clone(), title, fix)
    });
    let button_w = fix.as_ref().map_or(0.0, |(_, title, _)| {
        text_width_px(title, FS_SMALL, true) + 17.0
    });
    let height = if fix.is_some() {
        HEADER_FIX_H
    } else {
        HEADER_H
    };
    let mut line = row()
        .size(Size::Fixed(w), Size::Fixed(height))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::End)
        .gap(8.0)
        .child(fixed_label_semibold(
            &fit_text(&text, FS_TINY, w - 24.0 - button_w, true),
            FS_TINY,
            dim(),
            16.0,
        ));
    if let Some((provider, title, fix)) = fix {
        let key = format!("pick.group.fix.{provider}");
        line = line.child(spacer()).child(
            crate::view::widgets::press::Pressable::new(
                key.clone(),
                format!("{title}: {label}"), // i18n-ignore
            )
            .rest(if is_hovered(state, &key) {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(button_w), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .center()
                    .child(fixed_label_medium(&title, FS_SMALL, fg_text(), 16.0)),
                move |s: &mut State| s.apply_provider_fix(&provider, fix),
            ),
        );
    }
    line
}

fn model_item(
    state: &State,
    model: &ModelSpec,
    index: usize,
    active: bool,
    under_header: bool,
    w: f32,
) -> El {
    let key = format!("pick.{}::{}", model.provider, model.id);
    let hovered = is_hovered(state, &key);
    let selected =
        state.settings().provider == model.provider && state.settings().model == model.id;
    // The row of a model that cannot answer runs the fix; a CLI without a login keeps its row
    // selectable and offers "Sign in" beside the name.
    let fix = state.provider_fix(&model.provider);
    // Without a step of its own, an unusable provider is set up under AI Accounts.
    let connect = (!model.available && fix.is_none()).then(|| model.provider.clone());
    let note = match fix {
        // The group header already says it, once.
        _ if under_header && !model.available => String::new(),
        Some(fix) => tr(fix.label_id()),
        None if !model.available => tr("surfaces.picker.connect"),
        None => String::new(),
    };
    let note_w = if note.is_empty() {
        0.0
    } else {
        text_width_px(&note, FS_SMALL, false) + 13.0
    };
    let label = fit_text(
        &model.label,
        FS_BODY + 1.0,
        w - 16.0 - 24.0 - note_w - 8.0,
        false,
    );
    let mut item = row()
        .key(key)
        .role("option")
        .label(if model.available {
            model.label.clone()
        } else {
            format!(
                "{} ({})",
                model.label,
                fix.map_or_else(
                    // No step of its own: the reason, then the way in.
                    || format!(
                        "{} · {}",
                        crate::state::localized_error(&model.note),
                        tr("surfaces.picker.connect")
                    ),
                    |fix| tr(fix.label_id())
                )
            )
        })
        .checked(selected)
        .focusable(active)
        .size(Size::Fixed(w), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| match &connect {
            Some(provider) => s.apply_provider_fix(provider, ProviderFix::AddKey),
            None => s.picker_pick(index),
        })
        .child(fixed_label(
            &label,
            FS_BODY + 1.0,
            if model.available { fg_text() } else { dim() },
            20.0,
        ))
        .child(spacer());
    if !note.is_empty() {
        let text = fixed_label(&note, FS_SMALL, yellow(), 16.0);
        let chip_key = format!("pick.fix.{}::{}", model.provider, model.id);
        let chip = row()
            .size(Size::Fixed(note_w), Size::Fixed(22.0))
            .radius(RADIUS_SM)
            .center()
            .fill(if is_hovered(state, &chip_key) {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .child(text);
        item = item.child(match fix {
            // The whole row of an unusable model runs the fix, so only a usable one needs a
            // separate target.
            Some(fix) if model.available => {
                let provider = model.provider.clone();
                crate::view::widgets::press::Pressable::new(
                    chip_key,
                    format!("{note}: {}", model.provider_label),
                )
                .build(chip, move |s: &mut State| {
                    s.apply_provider_fix(&provider, fix)
                })
            }
            _ => chip,
        });
    }
    item = item.child(if selected {
        // Dimmed for a model that cannot answer: it is the chosen one, not a usable one.
        let ink = if model.available { fg_text() } else { dim() };
        El::icon(icons::svg(AppIcon::Check), ICON_LG, ink)
    } else {
        row().size(Size::Fixed(16.0), Size::Fixed(16.0))
    });
    if active || hovered {
        item = item.fill(t().accent);
    }
    item
}

/// Label column, then the slider: `[High] (====o---)`.
fn effort_footer(state: &State, stops: &[Effort], w: f32, h: f32) -> El {
    let current = state.settings().effort;
    // The word alone ("High") did not say what the slider sets.
    let named = |effort: Effort| {
        tr_args(
            "ui_polish.effort_value",
            &[(
                "level",
                Arg::Str(&crate::state::i18n::tr_source(effort.label())),
            )],
        )
    };
    let label_w = stops
        .iter()
        .map(|&e| text_width_px(&named(e), FS_BODY + 1.0, true))
        .fold(0.0_f32, f32::max)
        .ceil()
        + 1.0;
    let room = (w - 12.0 - label_w - 8.0 - 12.0).max(THUMB * 2.0);
    let spacing = STOP_GAP.min((room - THUMB) / (stops.len() - 1).max(1) as f32);
    let track_w = THUMB + spacing * (stops.len() - 1) as f32;
    row()
        .key("effort.footer")
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            El::text(named(current), FS_BODY + 1.0, fg_text())
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(20.0)),
        )
        .child(slider(state, stops, current, track_w, spacing))
}

fn slider(state: &State, stops: &[Effort], current: Effort, track_w: f32, spacing: f32) -> El {
    let at = stops.iter().position(|e| *e == current).unwrap_or(0);
    let thumb_x = spacing * at as f32;
    let primary = t().primary;
    let a = |alpha: f32| wash(primary, (alpha * 255.0) as u8);
    let hovered = stops
        .iter()
        .any(|effort| is_hovered(state, &format!("effort.{effort:?}")));
    let track_top = (SLIDER_H - TRACK_H) / 2.0;
    let mut slider = row()
        .key("effort.slider")
        .role("slider")
        .label(tr("picker.title.efforts"))
        .focusable(true)
        .access(
            AccessInfo::default()
                .with_value(current.label())
                .with_numeric(at as f64, 0.0, stops.len().saturating_sub(1) as f64, 1.0),
        )
        .size(Size::Fixed(track_w), Size::Fixed(SLIDER_H))
        .child(
            row()
                .size(Size::Fixed(track_w), Size::Fixed(TRACK_H))
                .fill(a(if hovered { 0.28 } else { 0.20 }))
                .radius(TRACK_H / 2.0)
                .absolute(0.0, track_top),
        )
        .child(
            row()
                .size(
                    Size::Fixed(thumb_x + THUMB / 2.0 + 1.0),
                    Size::Fixed(TRACK_H),
                )
                .fill(primary)
                .radius(TRACK_H / 2.0)
                .absolute(0.0, track_top),
        );
    for index in 0..stops.len() {
        if index == at {
            continue;
        }
        let on = index < at;
        let dot = if on {
            let f = t().primary_foreground;
            wash(f, 178)
        } else {
            a(0.45)
        };
        slider = slider.child(
            row()
                .size(Size::Fixed(4.0), Size::Fixed(4.0))
                .radius(RADIUS_XXS)
                .fill(dot)
                .absolute(
                    spacing * index as f32 + THUMB / 2.0 - 2.0,
                    SLIDER_H / 2.0 - 2.0,
                ),
        );
    }
    slider = slider.child(
        row()
            .size(Size::Fixed(THUMB), Size::Fixed(THUMB))
            .radius(THUMB / 2.0)
            .fill(t().primary_foreground)
            .border(a(0.40), 1.0)
            .absolute(thumb_x, (SLIDER_H - THUMB) / 2.0),
    );
    // Hit areas centred on each stop (a press jumps to it).
    let hit_w = spacing.max(24.0);
    for (index, effort) in stops.iter().copied().enumerate() {
        let centre = THUMB / 2.0 + spacing * index as f32;
        let left = (centre - hit_w / 2.0).max(0.0);
        let right = (centre + hit_w / 2.0).min(track_w);
        slider = slider.child(
            row()
                .key(format!("effort.{effort:?}"))
                .role("radio")
                .label(crate::state::i18n::tr_source(effort.label()))
                .checked(effort == current)
                .size(Size::Fixed(right - left), Size::Fixed(SLIDER_H))
                .absolute(left, 0.0)
                .on_press(move |s: &mut State| s.set_effort_stop(effort)),
        );
    }
    slider
}

/// `PermissionChoiceRadioItem`: glyph, name over a faint description, check on the current one.
fn mode_panel(state: &State) -> (El, f32) {
    let modes = HarnessMode::ALL;
    let inner = MODE_W - 2.0 - 8.0;
    // Glyph, check, gaps and padding leave this much for the words.
    let text_w = inner - 20.0 - 16.0 - 20.0 - 16.0;
    let lines = |mode| {
        let words = state
            .mode_lock(mode)
            .unwrap_or_else(|| mode_text(state, mode).1);
        crate::view::text::wrap_to_width(&words, FS_SMALL, text_w, false)
    };
    let row_h = |mode| MODE_ROW_H + 16.0 * lines(mode).len().saturating_sub(1) as f32;
    let h = 2.0 + 8.0 + modes.into_iter().map(row_h).sum::<f32>();
    let mut panel = surface("picker.panel", tr("picker.title.modes"), MODE_W, h)
        .padding(Edges::all(4.0))
        .role("menu");
    for (index, mode) in modes.into_iter().enumerate() {
        let key = format!("mode.{mode:?}");
        let current = state.settings().mode == mode;
        let hovered = is_hovered(state, &key) || state.picker().index == index;
        let (name, _) = mode_text(state, mode);
        let desc = lines(mode);
        // A mode the administrator does not allow is dimmed and takes no press.
        let lock = state.mode_lock(mode);
        let mut item = row()
            .key(key)
            .role("menuitemradio")
            .label(name.clone())
            .checked(current)
            .focusable(state.picker().index == index)
            .size(Size::Fixed(inner), Size::Fixed(row_h(mode)))
            .radius(RADIUS_MD)
            .padding(edges(10.0, 0.0, 10.0, 0.0))
            .gap(10.0)
            .align(Align::Center)
            .child(El::icon(
                composer_chrome::mode_glyph(mode),
                ICON_LG,
                if lock.is_some() {
                    dim()
                } else if mode == HarnessMode::Full {
                    yellow()
                } else {
                    muted()
                },
            ))
            .child(
                desc.iter().fold(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(row_h(mode) - 12.0))
                        .gap(2.0)
                        .child(fixed_label_medium(
                            &name,
                            FS_BODY,
                            if lock.is_some() { dim() } else { fg_text() },
                            18.0,
                        )),
                    |words, line| words.child(fixed_label(line, FS_SMALL, dim(), 16.0)),
                ),
            );
        item = item.child(if current {
            El::icon(icons::svg(AppIcon::Check), ICON_LG, fg_text())
        } else {
            row().size(Size::Fixed(16.0), Size::Fixed(16.0))
        });
        if let Some(reason) = lock {
            item = item.access(
                AccessInfo::default()
                    .with_disabled(true)
                    .with_description(reason),
            );
        } else {
            if hovered {
                item = item.fill(t().accent);
            }
            item = item.on_press(move |s: &mut State| s.select_mode(mode));
        }
        panel = panel.child(item);
    }
    (panel, h)
}

fn mode_text(state: &State, mode: HarnessMode) -> (String, String) {
    let build_desc = match state.approval_policy() {
        ApprovalMode::Ask => "picker.mode.build_desc",
        ApprovalMode::Auto => "picker.mode.build_desc_auto",
        ApprovalMode::Deny => "picker.mode.build_desc_deny",
    };
    match mode {
        HarnessMode::Plan => (tr("picker.mode.plan"), tr("picker.mode.plan_desc")),
        HarnessMode::Build => (tr("picker.mode.build"), tr(build_desc)),
        HarnessMode::AcceptEdits => (
            tr("picker.mode.accept_edits"),
            tr("picker.mode.accept_edits_desc"),
        ),
        HarnessMode::Full => (tr("picker.mode.full"), tr("picker.mode.full_desc")),
    }
}

#[cfg(test)]
mod connect_tests {
    use lumen_core::testutil::TestDir;
    use lumen_framework::{Env, KeyInput, Runtime};

    use super::*;
    use crate::view::view;

    /// Open the model list on the one unusable model of `provider` and press its row.
    fn press_unusable(provider: &str) -> (TestDir, Runtime<State>) {
        let dir = TestDir::with_prefix("lumen-view-picker", provider);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        // The list opens only with a usable connection; do not depend on the machine's CLIs.
        assert!(state.add_fake_model("fake-ready", "ready", |_, _| {}));
        assert!(state.add_unavailable_model(provider, "zz-unreachable"));
        state.set_picker(PickerKind::Models);
        state.handle_key(KeyInput::Text("zz-unreachable".into()));
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, (1568.0, 1005.0), Env::default());
        runtime.frame(0.0);
        let key = format!("key=pick.{provider}::zz-unreachable ");
        let line = runtime
            .tree_text()
            .lines()
            .find(|line| line.contains(&key))
            .unwrap_or_else(|| panic!("missing {key}: {}", runtime.tree_text()))
            .to_owned();
        let rect = &line[line.find('[').unwrap_or(0) + 1..line.find(']').unwrap_or(0)];
        let mut numbers = rect
            .split([' ', ',', 'x'])
            .filter_map(|part| part.parse::<f32>().ok());
        let mut next = || numbers.next().unwrap_or_default();
        let (x, y, w, h) = (next(), next(), next(), next());
        let (cx, cy) = (x + w * 0.5, y + h * 0.5);
        runtime.pointer_move(cx, cy);
        runtime.pointer_down(cx, cy);
        runtime.pointer_up(cx, cy);
        (dir, runtime)
    }

    #[test]
    fn connect_opens_the_account_setup_of_the_provider() {
        for (provider, form) in [("opengateway", "opengateway"), ("ollama", "ollama")] {
            let (_dir, runtime) = press_unusable(provider);
            let state = runtime.state();
            assert_eq!(state.picker().kind, PickerKind::None, "{provider}");
            assert_eq!(state.accounts_form_provider(), form, "{provider}");
        }
    }
}
