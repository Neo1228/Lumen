//! The remote host dialog: find files and text, stage, commit and switch branches, open and
//! create worktrees, choose a remote chat's model, and test or set up the host.

use crate::icons::{self, AppIcon};
use crate::state::{RemoteChange, RemotePanel, RemoteTab, ScmKind, State};
use crate::view::dialog_scroll::{DIALOG_MARGIN, scroll_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{
    BUTTON_H, FIELD_BLOCK_H, PAD, button, field, footer, frame, surface,
};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_EMPHASIS, FS_SMALL, FS_CAPTION, fg_text, muted, red};
use crate::view::widgets::controls::{IconButtonSpec, icon_button};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, segment_group, segment_group_height, spacer,
};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL, SPACE_MD};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_LARGE, SPACE_XS};

const PANEL_W: f32 = 640.0;
const PANEL_H: f32 = 560.0;
/// A result or file row: a name and a detail line.
const ROW_H: f32 = CONTROL_LARGE;
/// A single line of text in the body.
const LINE_H: f32 = LINE_H_BODY;
const GAP: f32 = SPACE_MD;
/// A changed-file row and its group heading.
const CHANGE_H: f32 = CONTROL;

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
            LINE_H_SMALL,
        ));
    if !detail.is_empty() {
        text = text.child(fixed_label(
            &fit_text(detail, FS_CAPTION, text_w, false),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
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

fn tabs(state: &State, panel: &RemotePanel, width: f32) -> (El, f32) {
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
    let names: Vec<String> = pages.iter().map(|(_, _, id)| label(id)).collect();
    let options: Vec<(&str, &str, bool, RemoteTab)> = pages
        .iter()
        .zip(&names)
        .map(|(&(tab, key, _), name)| (name.as_str(), key, panel.tab == tab, tab))
        .collect();
    let height = segment_group_height(&options, width, false);
    let group = segment_group(
        state,
        &panel.label,
        &options,
        width,
        "remote.panel.tab.",
        false,
        State::remote_panel_select,
    );
    (group, height)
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
                buttons.push(
                    button(
                        state,
                        "remote.panel.word",
                        &tr("inspector.search.match_whole_word"),
                        panel.whole_word,
                        true,
                        |s: &mut State| s.remote_panel_toggle_word(),
                    )
                    .checked(panel.whole_word),
                );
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
    for (staged, heading_id, key, all_id) in [
        (true, "group_staged", "unstage", "unstage_all"),
        (false, "group_changes", "stage", "stage_all"),
    ] {
        let group = |file: &RemoteChange| {
            if staged {
                file.staged()
            } else {
                file.unstaged()
            }
        };
        let count = repo.files.iter().filter(|file| group(file)).count();
        if count == 0 {
            continue;
        }
        let glyph = icons::svg(if staged {
            AppIcon::Minus
        } else {
            AppIcon::Plus
        });
        let all_key = format!("remote.panel.{all_id}");
        let all_name = label(all_id);
        let all = icon_button(
            state,
            IconButtonSpec::new(&all_key, &all_name, glyph).enabled(idle),
            move |s: &mut State| s.remote_panel_stage(None, staged),
        );
        let title = format!("{}  {count}", label(heading_id)); // i18n-ignore
        rows.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(CHANGE_H))
                .align(Align::Center)
                .child(heading(&title, width - 32.0))
                .child(spacer())
                .child(all),
        );
        for (at, file) in repo
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| group(file))
        {
            rows.push(change_row(state, file, at, (staged, key), width, glyph));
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

/// One changed file: status letter, name, folder, and its stage or unstage button. Pressing the
/// name opens the file.
fn change_row(
    state: &State,
    file: &RemoteChange,
    at: usize,
    (staged, key): (bool, &str),
    width: f32,
    glyph: &'static str,
) -> El {
    let code = file.code.chars().nth(usize::from(!staged)).unwrap_or(' ');
    let kind = match code {
        'A' => ScmKind::Added,
        'D' => ScmKind::Deleted,
        'R' => ScmKind::Renamed,
        'C' => ScmKind::Copied,
        'T' => ScmKind::TypeChanged,
        // Git's porcelain prints `?` for untracked; Source Control reads `U`.
        '?' => ScmKind::Untracked,
        'U' => ScmKind::Conflict,
        _ => ScmKind::Modified,
    };
    let (folder, name) = file
        .path
        .rsplit_once('/')
        .unwrap_or(("", file.path.as_str()));
    let text_w = (width - 16.0 - 24.0 - 3.0 * GAP).max(40.0);
    let name = fit_text(name, FS_SMALL, text_w, false);
    let folder_w = text_w - text_width_px(&name, FS_SMALL, false) - GAP;
    let mut text = row()
        .size(Size::Fixed(text_w), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(GAP)
        .child(fixed_label(&name, FS_SMALL, fg_text(), LINE_H));
    if !folder.is_empty() && folder_w > 24.0 {
        text = text.child(fixed_label(
            &fit_text(folder, FS_CAPTION, folder_w, false),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    let open = crate::view::widgets::press::Pressable::new(
        format!("remote.panel.change.{key}.{at}.open"),
        format!("{} {}", kind.letter(), file.path),
    )
    .build(text, move |s: &mut State| s.remote_panel_open_change(at));
    let button_key = format!("remote.panel.{key}.{at}");
    let button_name = format!("{} {}", label(key), file.path); // i18n-ignore
    let button = icon_button(
        state,
        IconButtonSpec::new(&button_key, &button_name, glyph).enabled(!panel_busy(state)),
        move |s: &mut State| s.remote_panel_stage(Some(at), staged),
    );
    row()
        .key(format!("remote.panel.change.{key}.{at}"))
        .size(Size::Fixed(width), Size::Fixed(CHANGE_H))
        .align(Align::Center)
        .gap(GAP)
        .child(
            row()
                .size(Size::Fixed(LINE_H_SMALL), Size::Fixed(LINE_H_SMALL))
                .center()
                .child(fixed_label_medium(
                    &kind.letter().to_string(),
                    FS_SMALL,
                    git_color(kind),
                    LINE_H_SMALL,
                )),
        )
        .child(open)
        .child(spacer())
        .child(button)
}

fn panel_busy(state: &State) -> bool {
    state.remote_panel().is_some_and(|panel| panel.busy)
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
            fixed_label(&label("open_now"), FS_CAPTION, muted(), LINE_H_SMALL).size(
                Size::Fixed(text_width_px(&label("open_now"), FS_CAPTION, false) + 2.0),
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
                        &lumen_i18n::tr_source(effort.label()),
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
    let line_h = LINE_H_SMALL;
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
                &fit_text(&title, FS_EMPHASIS, inner, true),
                FS_EMPHASIS,
                fg_text(),
                LINE_H_BODY,
            ),
            20.0,
        ),
        tabs(state, panel, inner),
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
    let body = col().gap(SPACE_XS).children(rows);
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
