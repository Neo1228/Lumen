//! The remote host dialog: find files and text, stage, commit and switch branches, open and
//! create worktrees, choose a remote chat's model, and test or set up the host.

use crate::state::i18n::Arg;
use crate::state::{RemoteChange, RemotePanel, RemoteTab, State};
use crate::view::dialog_scroll::{DIALOG_MARGIN, scroll_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::terminal_browser_parts::dialog_kit::{
    BUTTON_H, FIELD_BLOCK_H, PAD, button, field, footer, frame, surface,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_MD, FS_SMALL, FS_TINY, fg_text, muted, red};
use crate::view::widgets::{fixed_label, fixed_label_medium, spacer};

const PANEL_W: f32 = 640.0;
const PANEL_H: f32 = 560.0;
/// A result or file row: a name and a detail line.
const ROW_H: f32 = 38.0;
/// A single line of text in the body.
const LINE_H: f32 = 18.0;
const GAP: f32 = 8.0;

/// What pressing a row does, and the name it is read as.
type Press = (String, Box<dyn Fn(&mut State)>);

fn label(id: &str) -> String {
    tr(&format!("terminal_browser.remote.{id}"))
}

fn label_with(id: &str, args: &[(&str, &str)]) -> String {
    let args: Vec<(&str, Arg<'_>)> = args
        .iter()
        .map(|(key, value)| (*key, Arg::Str(value)))
        .collect();
    tr_args(&format!("terminal_browser.remote.{id}"), &args)
}

/// A line of body text.
fn line(text: &str, color: Color, width: f32) -> El {
    fixed_label(
        &fit_text(text, FS_SMALL, width, false),
        FS_SMALL,
        color,
        LINE_H,
    )
}

/// A heading inside the body.
fn heading(text: &str, width: f32) -> El {
    fixed_label_medium(
        &fit_text(text, FS_SMALL, width, true),
        FS_SMALL,
        fg_text(),
        LINE_H,
    )
}

/// A row: title and detail on the left (pressable when `open` gives an accessible name and an
/// action), buttons on the right.
fn item(
    key: &str,
    title: &str,
    detail: &str,
    width: f32,
    actions: Vec<El>,
    open: Option<Press>,
) -> El {
    let actions_w: f32 = actions
        .iter()
        .map(|el| match el.style.width {
            Size::Fixed(w) => w + GAP,
            _ => 0.0,
        })
        .sum();
    let text_w = (width - actions_w - 16.0).max(40.0);
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(ROW_H - 4.0))
        .justify(Justify::Center)
        .child(fixed_label_medium(
            &fit_text(title, FS_SMALL, text_w, true),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
    if !detail.is_empty() {
        text = text.child(fixed_label(
            &fit_text(detail, FS_TINY, text_w, false),
            FS_TINY,
            muted(),
            15.0,
        ));
    }
    if let Some((name, open)) = open {
        text = crate::view::widgets::press::Pressable::new(format!("{key}.open"), name)
            .build(text, open);
    }
    let mut row_el = row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(GAP)
        .child(text)
        .child(spacer());
    for action in actions {
        row_el = row_el.child(action);
    }
    row_el
}

fn action(
    state: &State,
    key: String,
    text: &str,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    button(state, &key, text, false, enabled, press)
}

fn button_row(width: f32, buttons: Vec<El>) -> El {
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .align(Align::Center)
        .gap(GAP);
    for one in buttons {
        line = line.child(one);
    }
    line
}

fn tabs(state: &State, panel: &RemotePanel, width: f32) -> El {
    let connected = !panel.workspace.is_empty();
    let mut pages = Vec::new();
    if connected {
        pages.extend([
            (RemoteTab::Files, "files", "tab_files"),
            (RemoteTab::Text, "text", "tab_text"),
            (RemoteTab::Changes, "changes", "tab_changes"),
            (RemoteTab::Worktrees, "worktrees", "tab_worktrees"),
            (RemoteTab::Folders, "folders", "tab_folders"),
        ]);
    }
    if state.remote_panel_has_chat() {
        pages.push((RemoteTab::Model, "model", "tab_model"));
    }
    pages.push((RemoteTab::Setup, "setup", "tab_setup"));
    let buttons = pages
        .into_iter()
        .map(|(tab, key, id)| {
            button(
                state,
                &format!("remote.panel.tab.{key}"),
                &label(id),
                panel.tab == tab,
                true,
                move |s: &mut State| s.remote_panel_select(tab),
            )
        })
        .collect();
    button_row(width, buttons)
}

/// The fields and buttons above the list of one page, with their height.
fn controls(state: &State, panel: &RemotePanel, width: f32) -> Vec<(El, f32)> {
    let idle = !panel.busy;
    match panel.tab {
        RemoteTab::Files | RemoteTab::Text => {
            let text = panel.tab == RemoteTab::Text;
            let name = label(if text { "search_text" } else { "search_files" });
            let input = field(
                state,
                "remote.panel.query",
                &name,
                &panel.query,
                "",
                width,
                |s, value| s.remote_panel_set_query(value),
                |s| s.remote_panel_search(),
            );
            let mut buttons = vec![button(
                state,
                "remote.panel.search",
                &label("search"),
                true,
                idle && !panel.query.trim().is_empty(),
                |s: &mut State| s.remote_panel_search(),
            )];
            if text {
                for (regex, key, id, on) in [
                    (false, "case", "match_case", panel.case_sensitive),
                    (true, "regex", "regex", panel.regex),
                ] {
                    buttons.push(
                        button(
                            state,
                            &format!("remote.panel.{key}"),
                            &label(id),
                            on,
                            true,
                            move |s: &mut State| s.remote_panel_toggle_option(regex),
                        )
                        .checked(on),
                    );
                }
            }
            vec![
                (input, FIELD_BLOCK_H),
                (button_row(width, buttons), BUTTON_H),
            ]
        }
        RemoteTab::Changes if panel.repo.as_ref().is_some_and(|repo| repo.is_repo) => {
            let staged = panel
                .repo
                .as_ref()
                .is_some_and(|repo| repo.files.iter().any(|file| file.staged()));
            let input = field(
                state,
                "remote.panel.message",
                &label("commit_message"),
                &panel.message,
                "",
                width,
                |s, value| s.remote_panel_set_message(value),
                |s| s.remote_panel_commit(),
            );
            let buttons = vec![
                button(
                    state,
                    "remote.panel.commit",
                    &label("commit"),
                    true,
                    idle && staged && !panel.message.trim().is_empty(),
                    |s: &mut State| s.remote_panel_commit(),
                ),
                button(
                    state,
                    "remote.panel.stage_all",
                    &label("stage_all"),
                    false,
                    idle,
                    |s: &mut State| s.remote_panel_stage(None, false),
                ),
                button(
                    state,
                    "remote.panel.unstage_all",
                    &label("unstage_all"),
                    false,
                    idle && staged,
                    |s: &mut State| s.remote_panel_stage(None, true),
                ),
                button(
                    state,
                    "remote.panel.diff",
                    &label("view_diff"),
                    false,
                    true,
                    |s: &mut State| s.remote_panel_show_diff(),
                ),
            ];
            vec![
                (input, FIELD_BLOCK_H),
                (button_row(width, buttons), BUTTON_H),
            ]
        }
        RemoteTab::Folders => {
            let input = field(
                state,
                "remote.panel.folder_path",
                &label("folder_path"),
                &panel.query,
                "",
                width,
                |s, value| s.remote_panel_set_query(value),
                |s| s.remote_panel_browse_typed(),
            );
            let at = panel.folder.clone();
            let buttons = vec![
                button(
                    state,
                    "remote.panel.folder.go",
                    &label("folder_go"),
                    true,
                    idle && !panel.query.trim().is_empty(),
                    |s: &mut State| s.remote_panel_browse_typed(),
                ),
                button(
                    state,
                    "remote.panel.folder.up",
                    &label("folder_up"),
                    false,
                    idle && panel.folder != "/",
                    |s: &mut State| s.remote_panel_browse_up(),
                ),
                button(
                    state,
                    "remote.panel.folder.open_this",
                    &label("folder_open_this"),
                    false,
                    idle && !panel.folder.is_empty(),
                    move |s: &mut State| s.remote_panel_open_folder(&at),
                ),
            ];
            vec![
                (input, FIELD_BLOCK_H),
                (button_row(width, buttons), BUTTON_H),
            ]
        }
        RemoteTab::Worktrees => {
            let input = field(
                state,
                "remote.panel.branch",
                &label("worktree_branch"),
                &panel.branch,
                "",
                width,
                |s, value| s.remote_panel_set_branch(value),
                |s| s.remote_panel_create_worktree(),
            );
            let create = button(
                state,
                "remote.panel.worktree.create",
                &label("create_worktree"),
                true,
                idle && !panel.branch.trim().is_empty(),
                |s: &mut State| s.remote_panel_create_worktree(),
            );
            vec![
                (input, FIELD_BLOCK_H),
                (button_row(width, vec![create]), BUTTON_H),
            ]
        }
        _ => Vec::new(),
    }
}

fn search_rows(panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    if panel.searched && panel.found.is_empty() {
        rows.push(line(&label("no_results"), muted(), width));
    }
    for (at, found) in panel.found.iter().enumerate() {
        let (title, detail) = if found.line == 0 {
            let (folder, name) = found
                .path
                .rsplit_once('/')
                .unwrap_or(("", found.path.as_str()));
            (name.to_owned(), folder.to_owned())
        } else {
            (
                found.text.trim().to_owned(),
                format!("{}:{}", found.path, found.line),
            )
        };
        // Read as the place it opens.
        let place = if found.line == 0 {
            found.path.clone()
        } else {
            detail.clone()
        };
        rows.push(item(
            &format!("remote.panel.found.{at}"),
            &title,
            &detail,
            width,
            Vec::new(),
            Some((
                place,
                Box::new(move |s: &mut State| s.remote_panel_open_found(at)),
            )),
        ));
    }
    if panel.truncated && panel.searched {
        rows.push(line(&label("more_results"), muted(), width));
    }
}

fn change_rows(state: &State, panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    let Some(repo) = &panel.repo else {
        return;
    };
    if !repo.is_repo {
        rows.push(line(
            &label_with("not_a_repository", &[("host", &panel.label)]),
            muted(),
            width,
        ));
        return;
    }
    let idle = !panel.busy;
    if repo.files.is_empty() {
        rows.push(line(
            &label_with("no_changes", &[("host", &panel.label)]),
            muted(),
            width,
        ));
    }
    for (staged, heading_id, key) in [
        (true, "group_staged", "unstage"),
        (false, "group_changes", "stage"),
    ] {
        let group = |file: &RemoteChange| {
            if staged {
                file.staged()
            } else {
                file.unstaged()
            }
        };
        if !repo.files.iter().any(group) {
            continue;
        }
        rows.push(heading(&label(heading_id), width));
        for (at, file) in repo
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| group(file))
        {
            let letter = file
                .code
                .chars()
                .nth(usize::from(!staged))
                // Untracked reads `U`, as in Source Control; git's porcelain prints `?`.
                .map(|code| if code == '?' { 'U' } else { code }.to_string())
                .unwrap_or_default();
            rows.push(item(
                &format!("remote.panel.change.{key}.{at}"),
                &file.path,
                &letter,
                width,
                vec![action(
                    state,
                    format!("remote.panel.{key}.{at}"),
                    &label(key),
                    idle,
                    move |s| s.remote_panel_stage(Some(at), staged),
                )],
                Some((
                    file.path.clone(),
                    Box::new(move |s: &mut State| s.remote_panel_open_change(at)),
                )),
            ));
        }
    }
    if repo.truncated {
        rows.push(line(&label("more_results"), muted(), width));
    }
    let current = if repo.current.is_empty() {
        label("detached")
    } else {
        repo.current.clone()
    };
    rows.push(heading(
        &label_with("on_branch", &[("branch", &current)]),
        width,
    ));
    for (at, branch) in repo.branches.iter().enumerate() {
        if *branch == repo.current {
            continue;
        }
        let name = branch.clone();
        rows.push(item(
            &format!("remote.panel.branch_row.{at}"),
            branch,
            "",
            width,
            vec![action(
                state,
                format!("remote.panel.switch.{at}"),
                &label("switch"),
                idle,
                move |s| s.remote_panel_switch(&name, false),
            )],
            None,
        ));
    }
    rows.push(field(
        state,
        "remote.panel.branch",
        &label("new_branch"),
        &panel.branch,
        "",
        width,
        |s, value| s.remote_panel_set_branch(value),
        |s| {
            let name = s.remote_panel().map(|panel| panel.branch.clone());
            s.remote_panel_switch(&name.unwrap_or_default(), true);
        },
    ));
    let name = panel.branch.clone();
    rows.push(button_row(
        width,
        vec![action(
            state,
            "remote.panel.create_branch".to_owned(),
            &label("create_branch"),
            idle && !panel.branch.trim().is_empty(),
            move |s| s.remote_panel_switch(&name, true),
        )],
    ));
}

fn folder_rows(state: &State, panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    let Some(folders) = &panel.folders else {
        return;
    };
    if folders.is_empty() {
        rows.push(line(&label("no_folders"), muted(), width));
    }
    for (at, path) in folders.iter().enumerate() {
        let name = path.rsplit('/').next().unwrap_or(path);
        let open = path.clone();
        let enter = path.clone();
        rows.push(item(
            &format!("remote.panel.folder.{at}"),
            name,
            "",
            width,
            vec![action(
                state,
                format!("remote.panel.folder.open.{at}"),
                &label("open"),
                !panel.busy,
                move |s| s.remote_panel_open_folder(&open),
            )],
            Some((
                path.clone(),
                Box::new(move |s: &mut State| s.remote_panel_browse(Some(enter.clone()))),
            )),
        ));
    }
}

fn worktree_rows(state: &State, panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    for (at, worktree) in panel.worktrees.iter().flatten().enumerate() {
        let branch = if worktree.branch.is_empty() {
            format!("{} {}", label("detached"), worktree.head)
        } else {
            worktree.branch.clone()
        };
        let title = if worktree.main {
            format!("{branch} · {}", label("main_checkout"))
        } else {
            branch
        };
        let trailing = if worktree.active {
            fixed_label(&label("open_now"), FS_TINY, muted(), 16.0).size(
                Size::Fixed(
                    crate::view::text::text_width_px(&label("open_now"), FS_TINY, false) + 2.0,
                ),
                Size::Fixed(16.0),
            )
        } else {
            action(
                state,
                format!("remote.panel.worktree.{at}"),
                &label("open"),
                !panel.busy,
                move |s| s.remote_panel_open_worktree(at),
            )
        };
        rows.push(item(
            &format!("remote.panel.worktree_row.{at}"),
            &title,
            &worktree.path,
            width,
            vec![trailing],
            None,
        ));
    }
}

fn model_rows(state: &State, panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    let chosen = state.remote_chat_model();
    rows.push(line(&label("model_desc"), muted(), width));
    let radio = |key: String, title: &str, detail: &str, on: bool, at: Option<usize>| {
        let shown = if on {
            format!("✓ {title}") // i18n-ignore
        } else {
            title.to_owned()
        };
        item(
            &key,
            &shown,
            detail,
            width,
            Vec::new(),
            Some((
                title.to_owned(),
                Box::new(move |s: &mut State| s.remote_panel_pick_model(at)),
            )),
        )
        .checked(on)
    };
    rows.push(radio(
        "remote.panel.model.host".to_owned(),
        &label("host_model"),
        "",
        chosen.is_none(),
        None,
    ));
    let Some(models) = &panel.models else {
        return;
    };
    let mut any = false;
    for (at, model) in models.iter().enumerate() {
        if !model.available {
            continue;
        }
        any = true;
        let on =
            chosen.is_some_and(|chosen| chosen.provider == model.provider && chosen.id == model.id);
        rows.push(radio(
            format!("remote.panel.model.{at}"),
            &model.label,
            &model.provider_label,
            on,
            Some(at),
        ));
        if on && model.efforts.len() > 1 {
            let picked = chosen.and_then(|chosen| chosen.effort);
            let buttons = model
                .efforts
                .iter()
                .map(|effort| {
                    let effort = *effort;
                    button(
                        state,
                        &format!("remote.panel.effort.{}", effort.as_str()),
                        &crate::state::i18n::tr_source(effort.label()),
                        picked == Some(effort),
                        true,
                        move |s: &mut State| s.remote_panel_pick_effort(effort),
                    )
                })
                .collect();
            rows.push(heading(&label("effort"), width));
            rows.push(button_row(width, buttons));
        }
    }
    if !any {
        rows.push(line(&label("no_models"), muted(), width));
    }
}

fn setup_rows(state: &State, panel: &RemotePanel, width: f32, rows: &mut Vec<El>) {
    let index = panel.index;
    let mut buttons = vec![button(
        state,
        "remote.panel.test",
        &label("test"),
        false,
        !panel.busy,
        |s: &mut State| s.remote_test_connection(),
    )];
    let Some(setup) = &panel.setup else {
        if panel.busy {
            rows.push(line(&label("testing"), muted(), width));
        }
        rows.push(button_row(width, buttons));
        return;
    };
    let mut check = |ok: bool, text: String| {
        let mark = if ok { "✓" } else { "✗" };
        rows.push(line(
            &format!("{mark} {text}"), // i18n-ignore
            if ok { fg_text() } else { red() },
            width,
        ));
    };
    if setup.reachable {
        check(true, label_with("check_ssh", &[("system", &setup.system)]));
        match (&setup.lumen, setup.answers) {
            (Some(path), true) => check(
                true,
                label_with(
                    "check_lumen",
                    &[("version", &setup.version), ("path", path)],
                ),
            ),
            (None, true) => check(
                true,
                label_with("check_server", &[("version", &setup.version)]),
            ),
            (Some(_), false) => check(false, label("check_lumen_silent")),
            (None, false) => check(false, label("check_lumen_missing")),
        }
        let (tmux, git) = (setup.tmux, setup.git);
        check(
            tmux,
            label(if tmux {
                "check_tmux"
            } else {
                "check_tmux_missing"
            }),
        );
        check(
            git,
            label(if git {
                "check_git"
            } else {
                "check_git_missing"
            }),
        );
    } else {
        check(false, label("not_answering"));
    }
    if let Some(error) = &setup.error {
        rows.push(wrapped(error, red(), width));
    }
    if setup.reachable && !setup.answers {
        rows.push(wrapped(
            &label_with("install_desc", &[("version", env!("CARGO_PKG_VERSION"))]),
            muted(),
            width,
        ));
        buttons.insert(
            0,
            button(
                state,
                "remote.panel.install",
                &label("install"),
                true,
                !panel.busy,
                move |s: &mut State| s.remote_install_lumen(index),
            ),
        );
        buttons.push(action(
            state,
            "remote.panel.copy_script".to_owned(),
            &label("copy_script"),
            true,
            |s| s.remote_copy_install_script(),
        ));
    }
    rows.push(button_row(width, buttons));
}

/// Text on as many lines as it needs.
fn wrapped(text: &str, color: Color, width: f32) -> El {
    let count = crate::view::text::wrap_to_width(text, FS_SMALL, width, false)
        .len()
        .clamp(1, 8);
    let line_h = (FS_SMALL * 1.35).ceil();
    El::text(text.to_owned(), FS_SMALL, color)
        .wrap()
        .max_lines(count as u16)
        .size(Size::Fixed(width), Size::Fixed(line_h * count as f32))
}

/// The dialog, when one is open.
pub(in crate::view) fn remote_panel_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let panel = state.remote_panel()?;
    let panel_w = PANEL_W.min(width - 2.0 * DIALOG_MARGIN);
    let panel_h = PANEL_H.min(height - 2.0 * DIALOG_MARGIN);
    let inner = panel_w - 2.0 * PAD - 2.0;
    let folder = panel
        .workspace
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or("");
    let title = if folder.is_empty() {
        panel.label.clone()
    } else {
        format!("{} · {folder}", panel.label) // i18n-ignore
    };

    let mut blocks: Vec<(El, f32)> = vec![
        (
            fixed_label_medium(
                &fit_text(&title, FS_MD, inner, true),
                FS_MD,
                fg_text(),
                20.0,
            ),
            20.0,
        ),
        (tabs(state, panel, inner), BUTTON_H),
    ];
    blocks.extend(controls(state, panel, inner));
    let status = if let Some(error) = &panel.error {
        Some(wrapped(error, red(), inner))
    } else if panel.busy {
        Some(line(&label("working"), muted(), inner))
    } else {
        panel.note.as_ref().map(|note| line(note, muted(), inner))
    };
    if let Some(status) = status {
        let height = match status.style.height {
            Size::Fixed(h) => h,
            _ => LINE_H,
        };
        blocks.push((status, height));
    }

    let mut rows = Vec::new();
    match panel.tab {
        RemoteTab::Files | RemoteTab::Text => search_rows(panel, inner, &mut rows),
        RemoteTab::Changes => change_rows(state, panel, inner, &mut rows),
        RemoteTab::Folders => folder_rows(state, panel, inner, &mut rows),
        RemoteTab::Worktrees => worktree_rows(state, panel, inner, &mut rows),
        RemoteTab::Model => model_rows(state, panel, inner, &mut rows),
        RemoteTab::Setup => setup_rows(state, panel, inner, &mut rows),
    }
    let gap = GAP + 2.0;
    let used: f32 = blocks.iter().map(|(_, h)| h + gap).sum::<f32>() + BUTTON_H;
    let view_h = (panel_h - used - 2.0 * PAD - 2.0).max(40.0);
    let body = col().gap(2.0).children(rows);
    let (body, _, _) = scroll_body(state, "remote.panel.body", body, inner, view_h);

    let mut dialog = surface("remote.panel").gap(gap);
    for (block, _) in blocks {
        dialog = dialog.child(block);
    }
    let (close, _) = footer(
        vec![button(
            state,
            "remote.panel.close",
            &tr("terminal_browser.ports.close"),
            false,
            true,
            |s: &mut State| s.remote_panel_close(),
        )],
        inner,
    );
    let dialog = dialog.child(body).child(close);
    Some(frame(
        "remote.panel.scrim",
        &title,
        dialog,
        (panel_w, panel_h),
        (width, height),
        |s: &mut State| s.remote_panel_close(),
    ))
}
