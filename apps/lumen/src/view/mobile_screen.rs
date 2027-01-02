//! The Mobile page's device screen: pick a simulator or AVD, watch it, click to tap and type to
//! send text.

use crate::view::theme::{
    CONTROL, FS_BODY, FS_SMALL, LINE_H_BODY, RADIUS_MD, SPACE_MD, SPACE_SM, SPACE_XL, divider,
    fg_text, muted, reading_line, red,
};
use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;
use lumen_platform::emulator::Backend;
use lumen_state::ScreenFrame;

use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::widgets::small_button;
use lumen_i18n::Arg;

/// The element whose place on screen turns a click into a point of the device.
pub(in crate::view) const SCREEN_KEY: &str = "emulator.screen";
const MAX_SCREEN_H: f32 = 620.0;
const ROW_H: f32 = CONTROL;
const GAP: f32 = SPACE_MD;
const LINE_H: f32 = LINE_H_BODY;
/// Devices offered; a longer list is narrowed in Settings.
const MAX_DEVICES: usize = 12;

thread_local! {
    static PICTURE: RefCell<Option<(u64, Option<Arc<Image>>)>> = const { RefCell::new(None) };
}

fn picture(frame: &ScreenFrame) -> Option<Arc<Image>> {
    PICTURE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((sequence, image)) = cache.as_ref()
            && *sequence == frame.sequence
        {
            return image.clone();
        }
        let image = Image::new(frame.width, frame.height, frame.rgba.as_ref().clone());
        *cache = Some((frame.sequence, image.clone()));
        image
    })
}

fn button(
    state: &State,
    label: &str,
    key: &str,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let width = (text_width_px(label, FS_SMALL, true).ceil() + 20.0).max(56.0);
    (
        small_button(state, label, key, width).on_press(press),
        width,
    )
}

fn text_line(text: &str, color: Color, width: f32) -> El {
    El::text(fit_text(text, FS_SMALL, width, false), FS_SMALL, color)
        .size(Size::Fixed(width), Size::Fixed(LINE_H))
}

struct Column {
    body: El,
    height: f32,
    width: f32,
}

impl Column {
    fn add(&mut self, height: f32, el: El) {
        let body = std::mem::replace(&mut self.body, col());
        self.body = body.child(
            row()
                .size(Size::Fixed(self.width), Size::Fixed(height))
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(el),
        );
        self.height += height + GAP;
    }

    /// Wrapped explanation text.
    fn paragraph(&mut self, text: &str, color: Color) {
        let lines = wrap_to_width(text, FS_SMALL, self.width, false);
        let line_h = reading_line(FS_SMALL, lines.len());
        for line in lines {
            self.add(line_h, text_line(&line, color, self.width));
        }
    }
}

/// The screen view and its height.
pub(in crate::view) fn screen_body(state: &State, width: f32) -> (El, f32) {
    let width = (width - 32.0).clamp(240.0, 720.0);
    let screen = state.emulator_screen();
    let mut column = Column {
        body: col(),
        height: 0.0,
        width,
    };

    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(SPACE_SM);
    let (back, _) = button(
        state,
        &tr("settings_b.emulator.phone_pairing"),
        "emulator.back",
        |s| s.show_emulator_screen(false),
    );
    bar = bar.child(back);
    let (again, _) = button(
        state,
        &tr("settings_b.emulator.refresh"),
        "emulator.refresh",
        State::emulator_refresh,
    );
    bar = bar.child(again);
    if screen.device.is_some() {
        if screen.input {
            for (name, label) in [
                ("back", "settings_b.emulator.key_back"),
                ("home", "settings_b.emulator.key_home"),
                ("recents", "settings_b.emulator.key_recents"),
            ] {
                let (el, _) = button(
                    state,
                    &tr(label),
                    &format!("emulator.key.{name}"),
                    move |s| s.emulator_screen_button(name),
                );
                bar = bar.child(el);
            }
        }
        let (stop, _) = button(
            state,
            &tr("settings_b.emulator.stop_viewing"),
            "emulator.stop",
            State::emulator_screen_disconnect,
        );
        bar = bar.child(stop);
    }
    column.add(ROW_H, bar);

    if screen.devices.is_empty() {
        column.paragraph(&state.emulator_status_text(), muted());
    }
    for (index, device) in screen.devices.iter().take(MAX_DEVICES).enumerate() {
        let shown = screen.device == Some(device.name.as_str());
        let label = if shown {
            tr("settings_b.emulator.showing")
        } else {
            tr("settings_b.emulator.show")
        };
        let (pick, pick_w) = button(
            state,
            &label,
            &format!("emulator.device.{index}"),
            move |s| {
                s.emulator_screen_connect(index);
            },
        );
        // A simulator's runtime names its system; an AVD's detail ("avd") does not.
        let system = match device.backend {
            Backend::Ios => device.detail.clone(),
            Backend::Android => device.backend.label().to_owned(),
        };
        let system_w = (text_width_px(&system, FS_BODY, false).ceil() + 2.0).min(width / 3.0);
        let name_w = (width - pick_w - system_w - 16.0).max(40.0);
        let line = row()
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(
                El::text(
                    fit_text(&device.name, FS_BODY, name_w, false),
                    FS_BODY,
                    if shown { fg_text() } else { muted() },
                )
                .size(Size::Fixed(name_w), Size::Fixed(LINE_H)),
            )
            .child(
                El::text(system, FS_BODY, muted()).size(Size::Fixed(system_w), Size::Fixed(LINE_H)),
            )
            .child(pick);
        column.add(ROW_H, line);
    }

    if let Some(problem) = screen.problem {
        column.paragraph(problem, red());
    }
    if let Some(device) = screen.device {
        if screen.connecting {
            column.paragraph(
                &tr_args(
                    "settings_b.emulator.starting",
                    &[("name", Arg::Str(device))],
                ),
                muted(),
            );
        } else if screen.input {
            column.paragraph(&tr("settings_b.emulator.input_hint"), muted());
        } else {
            column.paragraph(&tr("settings_b.emulator.view_only_hint"), muted());
        }
    }
    if let Some(frame) = screen.frame
        && let Some(image) = picture(frame)
    {
        let (w, h) = (frame.width as f32, frame.height as f32);
        let scale = (width / w.max(1.0)).min(MAX_SCREEN_H / h.max(1.0));
        let (w, h) = ((w * scale).floor().max(1.0), (h * scale).floor().max(1.0));
        let label = tr("settings_b.emulator.screen_label");
        let surface = crate::view::widgets::press::Pressable::new(SCREEN_KEY, label).build(
            row()
                .size(Size::Fixed(w), Size::Fixed(h))
                .radius(RADIUS_MD)
                .border(divider(), 1.0)
                .child(El::image(image).size(Size::Fixed(w), Size::Fixed(h))),
            State::emulator_screen_click,
        );
        column.add(h, surface);
    }

    let height = column.height + 24.0;
    let body = col()
        .key("emulator.page")
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(crate::view::theme::edges(0.0, SPACE_XL, 0.0, 0.0))
        .gap(0.0)
        .child(column.body.gap(GAP));
    (body, height)
}
