//! The resource usage popover.

use super::*;
use crate::theme_tokens::SPACE_MD;
use crate::view::theme::{
    FS_BODY, FS_CAPTION, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, fg_text, muted, red,
};

pub(super) fn resources_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = crate::view::widgets::frame::POPOVER_W;
    let snap = state.status_resources();
    let inner = PANEL_W - 2.0 * PAD;
    let memory = format!("{:.1} MB", snap.rss_kib as f64 / 1024.0);
    let rows: [(&str, &str, String); 5] = [
        ("resources.memory", "shell.status.memory", memory),
        (
            "resources.sessions",
            "shell.status.sessions_count",
            snap.sessions.to_string(),
        ),
        (
            "resources.agents",
            "shell.status.agents_count",
            snap.agents.to_string(),
        ),
        (
            "resources.terminals",
            "shell.status.terminals_count",
            snap.terminals.to_string(),
        ),
        (
            "resources.tokens",
            "shell.status.tokens",
            format_tokens(snap.tokens),
        ),
    ];
    let mut children = Vec::new();
    for (id, label_key, value) in rows {
        let label = tr(label_key);
        let value_w = text_width_px(&value, FS_CAPTION, true) + 1.0;
        children.push(
            row()
                .key(id.to_string())
                .size(Size::Fixed(inner), Size::Fixed(ROW_H))
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .align(Align::Center)
                .child(fixed_label(&label, FS_BODY, muted(), LINE_H_BODY))
                .child(spacer())
                .child(
                    El::text(value, FS_CAPTION, fg_text())
                        .size(Size::Fixed(value_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    let usage = state.status_resource_usage();
    let mb = |kib: u64| format!("{:.1} MB", kib as f64 / 1024.0);
    for terminal in &usage.terminals {
        let detail = tr_args(
            "sidebar_home.resources.usage",
            &[
                ("size", Arg::Str(&mb(terminal.rss_kib))),
                ("n", Arg::Usize(terminal.processes)),
            ],
        );
        let pid = terminal.pid;
        let stop = tr("sidebar_home.resources.stop");
        let stop_w = text_width_px(&stop, FS_CAPTION, true) + 12.0;
        let key = format!("resources.stop.{pid}");
        children.push(
            status_text_row(
                format!("resources.shell.{pid}"),
                &terminal.title,
                &detail,
                inner - stop_w - 8.0,
                false,
            )
            .size(Size::Fixed(inner), Size::Fixed(ROW_H))
            .child(
                El::text(stop.clone(), FS_CAPTION, red())
                    .key(key)
                    .role("button")
                    .control()
                    .label(stop)
                    .focusable(true)
                    .on_press(move |s: &mut State| s.stop_terminal_process(pid))
                    .size(Size::Fixed(stop_w), Size::Fixed(LINE_H_SMALL)),
            ),
        );
    }
    for (name, kib) in usage.disk.iter().take(5) {
        children.push(status_text_row(
            format!("resources.disk.{name}"),
            name,
            &mb(*kib),
            inner,
            false,
        ));
    }
    status_popover(
        state,
        None,
        "resources.panel",
        &tr("shell.status.resources_title"),
        "",
        PANEL_W,
        children.len() as f32 * ROW_H,
        width,
        height,
        children,
    )
}
