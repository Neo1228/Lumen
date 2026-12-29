//! The slash-command table, suggestions and the `/help` text.

use crate::State;
use crate::status::StatusMessage;

/// One slash command: every routed name (primary first) and its help usage.
pub(crate) struct SlashCommand {
    pub(crate) names: &'static [&'static str],
    pub(crate) usage: &'static str,
    pub(super) run: fn(&mut State, &str),
}

pub(crate) const fn slash(
    names: &'static [&'static str],
    usage: &'static str,
    run: fn(&mut State, &str),
) -> SlashCommand {
    SlashCommand { names, usage, run }
}

/// Single source of truth for `/help` and the router: every name routes to its handler here.
pub(crate) const SLASH_COMMANDS: &[SlashCommand] = &[
    slash(&["/new"], "/new [title]", State::slash_new),
    slash(&["/stop"], "/stop", |s, _| s.stop()),
    slash(&["/retry"], "/retry", |s, _| {
        s.retry_last_turn();
    }),
    slash(&["/clear"], "/clear", |s, _| s.clear_unless_running()),
    slash(&["/undo"], "/undo", |s, _| {
        s.rewind_turns(1);
    }),
    slash(
        &["/rewind"],
        "/rewind [n|restore|files [n]|confirm|cancel]",
        State::slash_rewind,
    ),
    slash(&["/delete"], "/delete", |s, _| s.delete_current()),
    slash(&["/copy"], "/copy", |s, _| s.copy_last()),
    slash(&["/rename"], "/rename <title>", State::slash_rename),
    slash(&["/search"], "/search <query>", |s, rest| {
        s.chats.search = rest.to_owned();
        s.chats.searching = true;
    }),
    slash(&["/sessions"], "/sessions [n|title]", State::slash_sessions),
    slash(&["/fork"], "/fork [title]", State::slash_fork),
    slash(&["/side", "/btw"], "/side <question>", State::slash_side),
    slash(&["/compact"], "/compact [focus]", State::slash_compact),
    slash(
        &["/shake"],
        "/shake [tools|images|blocks|preview|undo]",
        State::slash_shake,
    ),
    slash(&["/goal"], "/goal [objective|clear]", State::slash_goal),
    slash(&["/plan"], "/plan [off]", State::slash_plan),
    slash(&["/tree"], "/tree", |s, _| {
        s.push_system(s.session_tree_text())
    }),
    slash(&["/export"], "/export [--raw] [path]", |s, rest| {
        s.export_markdown(rest)
    }),
    slash(&["/newfile"], "/newfile <path>", State::slash_newfile),
    slash(&["/newdir"], "/newdir <path>", State::slash_newdir),
    slash(&["/mv"], "/mv <from> <to>", State::slash_mv),
    slash(&["/undelete"], "/undelete", |s, _| s.undelete_last()),
    slash(&["/cancel"], "/cancel", |s, _| {
        if !s.cancel_file_jobs() {
            s.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_cancel"));
        }
    }),
    slash(&["/rm"], "/rm [-r] <path>", State::slash_rm),
    slash(
        &["/workspace", "/cd"],
        "/workspace [path]",
        State::slash_workspace,
    ),
    slash(&["/files"], "/files", |s, _| s.show_files()),
    slash(&["/open"], "/open <path>", State::slash_open),
    slash(&["/close"], "/close", |s, _| s.close_viewer()),
    slash(&["/find"], "/find <query>", |s, rest| {
        s.find_in_viewer(rest)
    }),
    slash(&["/grep"], "/grep [-F] <pattern>", State::slash_grep),
    slash(&["/preview"], "/preview", |s, _| s.toggle_viewer_preview()),
    slash(&["/edit"], "/edit", |s, _| s.enter_edit_mode()),
    slash(&["/save", "/save!"], "/save[!]", |s, rest| {
        s.save_editor(rest.trim() == "!")
    }),
    slash(&["/reload", "/discard"], "/reload", |s, _| {
        s.reload_editor()
    }),
    slash(&["/format"], "/format", |s, _| s.format_editor_buffer()),
    slash(
        &["/format-on-save"],
        "/format-on-save [on|off]",
        State::slash_format_on_save,
    ),
    slash(&["/vim"], "/vim [on|off]", State::slash_vim),
    slash(
        &["/lsp"],
        "/lsp <server command>|status|servers|restart|stop|diagnostics|format|refs|impl|type|outline|symbols <query>|actions|signature|rename <name>",
        State::handle_lsp_command,
    ),
    slash(
        &["/diagnostics", "/diag"],
        "/diagnostics [path]",
        State::slash_diagnostics,
    ),
    slash(
        &["/approvals", "/approval"],
        "/approvals [auto|ask|deny|rules|forget <n>]",
        State::slash_approvals,
    ),
    slash(
        &["/keepawake", "/awake"],
        "/keepawake [off|busy|always]",
        State::handle_keepawake_command,
    ),
    slash(
        &["/notify"],
        "/notify [on|off|mute|unmute]",
        State::handle_notify_command,
    ),
    slash(
        &["/terminal", "/term"],
        "/terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab close]",
        State::slash_terminal,
    ),
    slash(&["/chat"], "/chat", |s, _| s.select_center_chat()),
    slash(&["/settings"], "/settings [close]", State::slash_settings),
    slash(
        &["/inbox"],
        "/inbox [read|unread <n>|clear]",
        State::slash_inbox,
    ),
    slash(
        &["/status-note", "/checkpoint"],
        "/status-note [--comment <text>]",
        State::slash_status_note,
    ),
    slash(&["/mcp"], "/mcp [status|trust|untrust]", State::slash_mcp),
    slash(
        &["/debug", "/dbg"],
        "/debug [adapter program args|continue|next|step|out|pause|eval|panel|stop]",
        State::handle_debug_command,
    ),
    slash(
        &["/dap"],
        "/dap [adapter program args|stop]",
        State::handle_dap_command,
    ),
    slash(
        &["/worktree", "/wt"],
        "/worktree new|list|remove|open|board",
        State::handle_worktree_command,
    ),
    slash(&["/diff"], "/diff [staged] [path]", State::open_git_diff),
    slash(
        &["/git"],
        "/git status|stage|commit|push|pr",
        State::handle_git_command,
    ),
    slash(&["/quick"], "/quick <query>", State::handle_quick_open),
    slash(&["/jump"], "/jump", |s, _| s.open_jump_picker()),
    slash(&["/note"], "/note <text>", State::handle_review_note),
    slash(
        &["/browser", "/url"],
        "/browser panel|open <url>|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations",
        State::handle_browser_command,
    ),
    slash(&["/design"], "/design <selector> [-- note]", |s, rest| {
        s.handle_browser_command(&format!("design {rest}"))
    }),
    slash(
        &["/spawn", "/agent"],
        "/spawn <scout|reviewer|worker|tester> <prompt>",
        State::slash_spawn,
    ),
    slash(
        &["/agents"],
        "/agents [show <id>|stop <id>|clear]",
        State::handle_agents_command,
    ),
    slash(&["/models"], "/models", |s, _| s.slash_models()),
    slash(&["/model"], "/model <query>", State::slash_model),
    slash(&["/provider"], "/provider <id>", State::slash_provider),
    slash(&["/effort"], "/effort <level>", State::slash_effort),
    slash(&["/mode"], "/mode <plan|build|full>", State::slash_mode),
    slash(&["/run"], "/run <shell command>", State::slash_run),
    slash(&["/cwd"], "/cwd <path>", State::slash_cwd),
    slash(&["/status"], "/status", |s, _| s.slash_status()),
    slash(&["/usage"], "/usage", |s, _| s.slash_usage()),
    slash(&["/context"], "/context", |s, _| s.open_context_panel()),
    slash(&["/stats"], "/stats [csv]", State::slash_stats),
    slash(&["/evidence"], "/evidence [export]", State::slash_evidence),
    slash(&["/history"], "/history [query]", State::slash_history),
    slash(&["/artifacts"], "/artifacts", |s, _| {
        s.open_artifacts_page()
    }),
    slash(&["/skills"], "/skills [new|command]", State::slash_skills),
    slash(
        &["/save-skill"],
        "/save-skill [name]",
        State::slash_save_skill,
    ),
    slash(
        &["/account", "/accounts", "/profile"],
        "/account [name]",
        State::slash_account,
    ),
    slash(&["/theme"], "/theme [dark|light]", State::slash_theme),
    slash(
        &["/split"],
        "/split [on|off|vertical|horizontal|axis]",
        State::slash_split,
    ),
    slash(&["/layout"], "/layout reset", State::slash_layout),
    slash(
        &["/hooks"],
        "/hooks [status|trust|untrust]",
        State::slash_hooks,
    ),
    slash(
        &["/plugins", "/plugin"],
        "/plugins list|trust|untrust|enable|disable|reload",
        State::handle_plugins_command,
    ),
    slash(
        &["/automate", "/automation", "/automations"],
        "/automate add|list|enable|disable|remove|run|history",
        State::handle_automations_command,
    ),
    slash(
        &["/projects", "/project"],
        "/projects add|member|open|none|status",
        State::handle_projects_command,
    ),
    slash(
        &["/forge", "/gh"],
        "/forge status|prs|pr-view|checks|issues|create-pr|comment|merge",
        State::handle_github_command,
    ),
    slash(&["/tasks"], "/tasks [refresh]", State::handle_tasks_command),
    slash(
        &["/linear"],
        "/linear status|search|create",
        State::handle_linear_command,
    ),
    slash(
        &["/jira"],
        "/jira status|search|create",
        State::handle_jira_command,
    ),
    slash(&["/keys"], "/keys", |s, _| s.slash_keys()),
    slash(&["/help"], "/help", |s, _| s.push_system(help_text())),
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
    crate::i18n::tr_with(
        "korean.msg.commands_cmd_runs_a_shell_command_path_a",
        &[("a1", &(usages.join(" · ")))],
    )
}
