//! A bar of page tabs. The selected tab is the one in the Tab order; Left, Right, Home and End
//! on a focused tab select a neighbor and move focus with the selection.
#![allow(dead_code, reason = "the conversion groups add the call sites")]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use lumen_framework::{AccessInfo, KeyInput};

use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    CONTROL_LARGE, FS_BODY, FS_CAPTION, LINE_H_BODY, LINE_H_SMALL, RADIUS_XS, SPACE_2XS, SPACE_MD,
    SPACE_XS, TARGET_MIN, disabled, fg_text, muted,
};
use crate::view::widgets::is_hovered;
use crate::view::widgets::press::Pressable;

/// One tab of a [`tab_bar`].
#[derive(Clone, Debug)]
pub(in crate::view) struct TabItem<'a> {
    pub key: String,
    pub label: &'a str,
    pub count: Option<usize>,
    pub selected: bool,
    pub enabled: bool,
}

type Select = Rc<dyn Fn(&mut State, usize)>;

/// A tab bar as last drawn, for the keys that arrive between frames.
struct Bar {
    folder: PathBuf,
    /// Each tab's key and whether it can be selected.
    tabs: Vec<(String, bool)>,
    select: Select,
}

thread_local! {
    static BARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
}

fn remember(state: &State, tabs: Vec<(String, bool)>, select: Select) {
    let folder = state.data_folder_mark().to_path_buf();
    BARS.with_borrow_mut(|bars| {
        bars.retain(|bar| {
            bar.folder != folder || bar.tabs.first().map(|t| &t.0) != tabs.first().map(|t| &t.0)
        });
        bars.push(Bar {
            folder,
            tabs,
            select,
        });
    });
}

/// The arrow, Home and End keys of a focused tab. True when the key was taken.
pub(crate) fn tab_keys(state: &mut State, key: &KeyInput) -> bool {
    if !matches!(
        key,
        KeyInput::Left | KeyInput::Right | KeyInput::Home | KeyInput::End
    ) {
        return false;
    }
    let Some(focused) = state.keyboard_focused_key() else {
        return false;
    };
    let found = BARS.with_borrow(|bars| {
        let folder = state.data_folder_mark();
        let bar = bars
            .iter()
            .rev()
            .filter(|bar| bar.folder == folder)
            .find(|bar| bar.tabs.iter().any(|tab| tab.0 == focused))?;
        let open: Vec<usize> = (0..bar.tabs.len()).filter(|&i| bar.tabs[i].1).collect();
        let at = open.iter().position(|&i| bar.tabs[i].0 == focused)?;
        let next = open[match key {
            KeyInput::Left => (at + open.len() - 1) % open.len(),
            KeyInput::Right => (at + 1) % open.len(),
            KeyInput::Home => 0,
            _ => open.len() - 1,
        }];
        Some((next, bar.tabs[next].0.clone(), Rc::clone(&bar.select)))
    });
    let Some((next, next_key, select)) = found else {
        return false;
    };
    select(state, next);
    state.request_focus_key(&next_key);
    true
}

/// The tabs of one page, `width` wide, named `label` for assistive technology. Each item comes
/// with the value `action` receives when it is chosen. Labels are cut when they do not fit.
pub(in crate::view) fn tab_bar<T: Copy + 'static>(
    state: &State,
    label: &str,
    items: &[(TabItem<'_>, T)],
    width: f32,
    action: fn(&mut State, T),
) -> El {
    // The one stop of the group in the Tab order: the selected tab, else the first usable one.
    let stop = items
        .iter()
        .find(|(item, _)| item.selected && item.enabled)
        .or_else(|| items.iter().find(|(item, _)| item.enabled))
        .map(|(item, _)| item.key.clone());
    let values: Vec<T> = items.iter().map(|(_, value)| *value).collect();
    remember(
        state,
        items
            .iter()
            .map(|(item, _)| (item.key.clone(), item.enabled))
            .collect(),
        Rc::new(move |state, at| {
            if let Some(value) = values.get(at) {
                action(state, *value);
            }
        }),
    );
    let group_key = items
        .first()
        .map_or_else(String::new, |(item, _)| format!("{}.tabs", item.key));
    let count_w = |count: Option<usize>| {
        count.map_or(0.0, |count| {
            text_width_px(&count.to_string(), FS_CAPTION, false).ceil() + 1.0 + SPACE_XS
        })
    };
    let gaps = SPACE_XS * items.len().saturating_sub(1) as f32;
    let share = ((width - gaps) / items.len().max(1) as f32).max(TARGET_MIN);
    let natural: Vec<f32> = items
        .iter()
        .map(|(item, _)| {
            text_width_px(item.label, FS_BODY, true).ceil()
                + 1.0
                + count_w(item.count)
                + 2.0 * SPACE_MD
        })
        .collect();
    let fits = natural.iter().sum::<f32>() + gaps <= width;
    let mut bar = row()
        .key(group_key)
        .role("tablist")
        .label(label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
        .gap(SPACE_XS);
    for ((item, value), natural) in items.iter().zip(natural) {
        let tab_w = if fits { natural } else { natural.min(share) };
        let budget = (tab_w - count_w(item.count) - 2.0 * SPACE_MD).max(0.0);
        let shown = fit_text(item.label, FS_BODY, budget, false);
        let mut ink = if item.selected || (item.enabled && is_hovered(state, &item.key)) {
            fg_text()
        } else {
            muted()
        };
        if !item.enabled {
            ink = disabled(ink);
        }
        let text_w = text_width_px(&shown, FS_BODY, true).ceil() + 1.0;
        let text = El::text(shown, FS_BODY, ink);
        let text = if item.selected {
            text.semibold()
        } else {
            text.medium()
        };
        let mut words = row()
            .size(Size::Fixed(tab_w), Size::Fixed(CONTROL_LARGE - SPACE_2XS))
            .center()
            .gap(SPACE_XS)
            .child(text.size(Size::Fixed(text_w.min(budget)), Size::Fixed(LINE_H_BODY)));
        if let Some(count) = item.count {
            words = words.child(
                El::text(count.to_string(), FS_CAPTION, muted())
                    .fit_content()
                    .height(Size::Fixed(LINE_H_SMALL)),
            );
        }
        let line = row()
            .size(Size::Fixed(tab_w), Size::Fixed(SPACE_2XS))
            .fill(if item.selected {
                fg_text()
            } else {
                Color::TRANSPARENT
            });
        let body = col()
            .size(Size::Fixed(tab_w), Size::Fixed(CONTROL_LARGE))
            .radius(RADIUS_XS)
            .gap(0.0)
            .child(words)
            .child(line);
        let name = item.count.map_or_else(
            || item.label.to_owned(),
            |count| format!("{} · {count}", item.label),
        );
        let value = *value;
        bar = bar.child(
            Pressable::new(item.key.clone(), name)
                .enabled(item.enabled)
                .focusable(stop.as_deref() == Some(item.key.as_str()))
                .access(AccessInfo::default().with_selected(item.selected))
                .build(body, move |state: &mut State| action(state, value))
                .role("tab")
                .checked(item.selected),
        );
    }
    bar
}
