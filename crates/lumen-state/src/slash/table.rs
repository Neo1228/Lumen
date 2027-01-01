//! The slash-command table, suggestions and the `/help` text.

use crate::State;
use crate::status::StatusMessage;

/// What running a command can do, which decides who may send it unasked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Only shows or finds something.
    Shows,
    /// Runs a program, changes files, chats or settings, approves, spends or sends.
    Acts,
}

/// One slash command: every routed name (primary first) and its help usage.
pub(crate) struct SlashCommand {
    pub(crate) names: &'static [&'static str],
    pub(crate) usage: &'static str,
    pub(crate) effect: Effect,
    pub(super) run: fn(&mut State, &str),
}

const fn shows(
    names: &'static [&'static str],
    usage: &'static str,
    run: fn(&mut State, &str),
) -> SlashCommand {
    SlashCommand {
        names,
        usage,
        effect: Effect::Shows,
        run,
    }
}

const fn acts(
    names: &'static [&'static str],
    usage: &'static str,
    run: fn(&mut State, &str),
) -> SlashCommand {
    SlashCommand {
        names,
        usage,
        effect: Effect::Acts,
        run,
    }
}

/// Single source of truth for `/help` and the router: every name routes to its handler here.
pub(crate) const SLASH_COMMANDS: &[SlashCommand] = &[
    acts(&["/new"], "/new [title]", State::slash_new),
    acts(&["/stop"], "/stop", |s, _| s.stop()),
    acts(&["/retry"], "/retry", |s, _| {
        s.retry_last_turn();
    }),
    acts(&["/clear"], "/clear", |s, _| s.clear_unless_running()),
    acts(&["/undo"], "/undo", |s, _| {
        s.rewind_turns(1);
    }),
    acts(
        &["/rewind"],
        "/rewind [n|restore|files [n]|confirm|cancel]",
        State::slash_rewind,
    ),
    acts(&["/delete"], "/delete", |s, _| s.delete_current()),
    acts(&["/copy"], "/copy", |s, _| s.copy_last()),
    acts(&["/rename"], "/rename <title>", State::slash_rename),
    shows(&["/search"], "/search <query>", |s, rest| {
        s.chats.search = rest.to_owned();
        s.chats.searching = true;
    }),
    shows(&["/sessions"], "/sessions [n|title]", State::slash_sessions),
    acts(&["/fork"], "/fork [title]", State::slash_fork),
    acts(&["/side", "/btw"], "/side <question>", State::slash_side),
    acts(&["/compact"], "/compact [focus]", State::slash_compact),
    acts(
        &["/shake"],
        "/shake [tools|images|blocks|preview|undo]",
        State::slash_shake,
    ),
    acts(
        &["/goal"],
        "/goal [objective|clear] [--check <command>]",
        State::slash_goal,
    ),
    acts(&["/review"], "/review [focus]", State::slash_review),
    acts(&["/plan"], "/plan [off]", State::slash_plan),
    shows(&["/tree"], "/tree", |s, _| {
        s.push_system(s.session_tree_text())
    }),
    acts(&["/export"], "/export [--raw] [path]", |s, rest| {
        s.export_markdown(rest)
    }),
    acts(&["/newfile"], "/newfile <path>", State::slash_newfile),
    acts(&["/newdir"], "/newdir <path>", State::slash_newdir),
    acts(&["/mv"], "/mv <from> <to>", State::slash_mv),
    acts(&["/undelete"], "/undelete", |s, _| s.undelete_last()),
    acts(&["/cancel"], "/cancel", |s, _| {
        if !s.scm_cancel_running() && !s.cancel_file_jobs() {
            s.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_cancel"));
        }
    }),
    acts(&["/rm"], "/rm [-r] <path>", State::slash_rm),
    acts(
        &["/workspace", "/cd"],
        "/workspace [path]",
        State::slash_workspace,
    ),
    shows(&["/files"], "/files", |s, _| s.show_files()),
    shows(&["/open"], "/open <path>", State::slash_open),
    shows(&["/close"], "/close", |s, _| s.close_viewer()),
    shows(&["/find"], "/find <query>", |s, rest| {
        s.find_in_viewer(rest)
    }),
    shows(&["/grep"], "/grep [-F] <pattern>", State::slash_grep),
    shows(&["/preview"], "/preview", |s, _| s.toggle_viewer_preview()),
    acts(&["/edit"], "/edit", |s, _| s.enter_edit_mode()),
    acts(&["/save", "/save!"], "/save[!]", |s, rest| {
        s.save_editor(rest.trim() == "!")
    }),
    acts(&["/reload", "/discard"], "/reload", |s, _| {
        s.reload_editor()
    }),
    acts(&["/format"], "/format", |s, _| s.format_editor_buffer()),
    acts(
        &["/format-on-save"],
        "/format-on-save [on|off]",
        State::slash_format_on_save,
    ),
    acts(&["/vim"], "/vim [on|off]", State::slash_vim),
    acts(
        &["/lsp"],
        "/lsp <server command>|status|servers|restart|stop|diagnostics|format|refs|impl|type|outline|symbols <query>|actions|signature|rename <name>",
        State::handle_lsp_command,
    ),
    shows(
        &["/diagnostics", "/diag"],
        "/diagnostics [path]",
        State::slash_diagnostics,
    ),
    acts(
        &["/approvals", "/approval"],
        "/approvals [auto|ask|deny|rules|forget <n>]",
        State::slash_approvals,
    ),
    acts(
        &["/keepawake", "/awake"],
        "/keepawake [off|busy|always]",
        State::handle_keepawake_command,
    ),
    acts(
        &["/notify"],
        "/notify [on|off|mute|unmute]",
        State::handle_notify_command,
    ),
    acts(
        &["/terminal", "/term"],
        "/terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab close]",
        State::slash_terminal,
    ),
    shows(&["/chat"], "/chat", |s, _| s.select_center_chat()),
    shows(&["/settings"], "/settings [close]", State::slash_settings),
    acts(
        &["/inbox"],
        "/inbox [read|unread <n>|clear]",
        State::slash_inbox,
    ),
    acts(
        &["/status-note", "/checkpoint"],
        "/status-note [--comment <text>]",
        State::slash_status_note,
    ),
    acts(&["/mcp"], "/mcp [status|trust|untrust]", State::slash_mcp),
    acts(
        &["/debug", "/dbg"],
        "/debug [adapter program args|continue|next|step|out|pause|eval|panel|stop]",
        State::handle_debug_command,
    ),
    // Removed in favour of `/debug`; kept for one release to say so.
    acts(&["/dap"], "/dap", |s, _| {
        s.status = StatusMessage::info(lumen_i18n::tr("state.msg.dap_moved_to_debug"));
    }),
    acts(
        &["/worktree", "/wt"],
        "/worktree new|list|remove|open|board",
        State::handle_worktree_command,
    ),
    shows(&["/diff"], "/diff [staged] [path]", State::open_git_diff),
    acts(
        &["/git"],
        "/git status|stage|commit|push|pr",
        State::handle_git_command,
    ),
    shows(&["/quick"], "/quick <query>", State::handle_quick_open),
    shows(&["/jump"], "/jump", |s, _| s.open_jump_picker()),
    acts(&["/note"], "/note <text>", State::handle_review_note),
    acts(
        &["/browser", "/url"],
        "/browser panel|open <url>|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations",
        State::handle_browser_command,
    ),
    acts(&["/design"], "/design <selector> [-- note]", |s, rest| {
        s.handle_browser_command(&format!("design {rest}"))
    }),
    acts(
        &["/spawn", "/agent"],
        "/spawn <scout|reviewer|worker|tester> <prompt>",
        State::slash_spawn,
    ),
    acts(
        &["/agents"],
        "/agents [show <id>|stop <id>|clear]",
        State::handle_agents_command,
    ),
    shows(&["/models"], "/models", |s, _| s.slash_models()),
    acts(&["/model"], "/model <query>", State::slash_model),
    acts(&["/provider"], "/provider <id>", State::slash_provider),
    acts(&["/effort"], "/effort <level>", State::slash_effort),
    acts(&["/mode"], "/mode <plan|build|full>", State::slash_mode),
    acts(
        &["/permission", "/permissions"],
        "/permission <plan|ask|edit|auto|full>",
        State::slash_permission,
    ),
    acts(&["/run"], "/run <shell command>", State::slash_run),
    acts(&["/cwd"], "/cwd <path>", State::slash_cwd),
    shows(&["/status"], "/status", |s, _| s.slash_status()),
    shows(&["/usage"], "/usage", |s, _| s.slash_usage()),
    shows(&["/context"], "/context", |s, _| s.open_context_panel()),
    acts(&["/stats"], "/stats [csv]", State::slash_stats),
    acts(&["/evidence"], "/evidence [export]", State::slash_evidence),
    shows(&["/history"], "/history [query]", State::slash_history),
    shows(&["/artifacts"], "/artifacts", |s, _| {
        s.open_artifacts_page()
    }),
    acts(&["/skills"], "/skills [new|command]", State::slash_skills),
    acts(
        &["/save-skill"],
        "/save-skill [name]",
        State::slash_save_skill,
    ),
    acts(
        &["/account", "/accounts", "/profile"],
        "/account [name]",
        State::slash_account,
    ),
    acts(&["/theme"], "/theme [dark|light]", State::slash_theme),
    acts(
        &["/split"],
        "/split [on|off|vertical|horizontal|axis]",
        State::slash_split,
    ),
    acts(&["/layout"], "/layout reset", State::slash_layout),
    acts(
        &["/hooks"],
        "/hooks [status|trust|untrust]",
        State::slash_hooks,
    ),
    acts(
        &["/plugins", "/plugin"],
        "/plugins list|trust|untrust|enable|disable|reload",
        State::handle_plugins_command,
    ),
    acts(
        &["/automate", "/automation", "/automations"],
        "/automate add|list|enable|disable|remove|run|history",
        State::handle_automations_command,
    ),
    acts(
        &["/projects", "/project"],
        "/projects add|member|open|none|status",
        State::handle_projects_command,
    ),
    acts(
        &["/forge", "/gh"],
        "/forge status|prs|pr-view|checks|issues|create-pr|comment|merge",
        State::handle_github_command,
    ),
    acts(&["/tasks"], "/tasks [refresh]", State::handle_tasks_command),
    acts(
        &["/linear"],
        "/linear status|search|create",
        State::handle_linear_command,
    ),
    acts(
        &["/jira"],
        "/jira status|search|create",
        State::handle_jira_command,
    ),
    shows(&["/keys"], "/keys", |s, _| s.slash_keys()),
    shows(&["/help"], "/help", |s, _| s.push_system(help_text())),
];

/// The single routed command that `typed` is an unambiguous prefix of, if any.
pub(crate) fn suggest_command(typed: &str) -> Option<&'static str> {
    if typed.chars().count() < 3 {
        return None;
    }
    let mut matches = SLASH_COMMANDS
        .iter()
        .flat_map(|cmd| cmd.names.iter().copied())
        .filter(|name| name.starts_with(typed));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// `on`/`off` set the flag, an empty argument flips `current`, anything else is a usage error.
pub(super) fn parse_toggle(rest: &str, current: bool) -> Option<bool> {
    match rest.trim() {
        "on" => Some(true),
        "off" => Some(false),
        "" => Some(!current),
        _ => None,
    }
}

pub(crate) fn help_text() -> String {
    let usages: Vec<&str> = SLASH_COMMANDS.iter().map(|cmd| cmd.usage).collect();
    lumen_i18n::tr_with(
        "korean.msg.commands_cmd_runs_a_shell_command_path_a",
        &[("a1", &(usages.join(" · ")))],
    )
}
