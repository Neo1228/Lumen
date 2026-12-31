//! The preferences record and its defaults.

use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub lang: Lang,
    pub notify_turn: bool,
    pub notify_agent: bool,
    /// Approval requests waiting on a tool call.
    pub notify_approval: bool,
    /// Errors: failed turns, failed file jobs and lost background commands.
    pub notify_error: bool,
    /// Long file operations finishing off the UI thread.
    pub notify_job: bool,
    /// A terminal bell in an unfocused pane.
    pub notify_terminal_bell: bool,
    /// Manual do-not-disturb switch.
    pub dnd: bool,
    /// Notifications for hidden workspaces; unread badge on the Dock icon.
    pub notify_hidden_workspaces: bool,
    pub dock_unread: bool,
    pub perf_disk_notice: bool,
    pub perf_tabs_notice: bool,
    pub perf_history_notice: bool,
    /// Scheduled quiet hours in local time (silences banners and sound, not the inbox).
    pub quiet_hours: bool,
    pub quiet_start: u16,
    pub quiet_end: u16,
    /// Indent width for files that show none (2, 4 or 8); 0 keeps each language's own default.
    pub indent_width: u8,
    /// Shell the terminal starts instead of the account's; empty means the account's shell.
    pub terminal_shell: String,
    /// New shells report their prompts, commands and directory to the terminal.
    pub terminal_shell_integration: bool,
    /// Vertical density of the Settings page.
    pub density: Density,
    /// Editor and viewer text size in pixels.
    pub editor_font_size: f32,
    /// Terminal grid text size in pixels.
    pub terminal_font_size: f32,
    /// Named monospace family for the terminal grid.
    pub terminal_font_family: TerminalFontFamily,
    /// Terminal row height as a multiple of the font size.
    pub terminal_line_height: f32,
    /// Wrap long lines in the file viewer and editor; off scrolls sideways instead.
    pub word_wrap: bool,
    /// Draw the compressed code minimap beside the editor.
    pub editor_minimap: bool,
    /// Show inline git blame annotations beside editor lines.
    pub editor_inline_blame: bool,
    /// Id of the bundled terminal colour scheme in use; empty means the named palette.
    pub terminal_scheme: String,
    /// External formatter command per language id or extension (`{file}` and `{relative}` placeholders).
    pub editor_formatters: std::collections::BTreeMap<String, String>,
    /// History rows the terminal keeps (at the session's width).
    pub terminal_scrollback: u32,
    /// Copy a terminal mouse selection to the clipboard as soon as it is released.
    pub terminal_copy_on_select: bool,
    /// Named terminal colour scheme (foreground, background and ANSI palette).
    pub terminal_palette: TerminalPalette,
    /// Suppress desktop banners while the window is focused.
    pub suppress_when_focused: bool,
    /// Play a system sound with desktop notifications (macOS).
    pub notify_sound: bool,
    /// Sound for a finished turn.
    pub sound_turn: NotifySound,
    /// Sound for a finished agent.
    pub sound_agent: NotifySound,
    /// Motion preference: follow the OS, or force reduced/full motion.
    pub reduce_motion: ReduceMotion,
    /// Follow the OS light/dark appearance live instead of the stored dark/light choice.
    pub follow_system_theme: bool,
    /// Active custom theme file id; empty uses the built-in dark/light theme.
    pub theme_id: String,
    /// Where the File, Edit, View, Go, Window and Help menus live (system bar, window or none).
    /// Files written before this setting stored `menu_bar: false` to hide the bar.
    pub menu_bar_mode: MenuBarMode,
    /// Blur the desktop behind the window chrome (macOS); chat, editor and terminal stay opaque.
    pub window_translucency: bool,
    /// Dictation transcription engine: automatic, local whisper-cli or an endpoint.
    pub dictation_engine: crate::dictation::DictationEngine,
    /// Voice model location (0 local, 1 cloud) and vocabulary terms.
    pub voice_model_location: u8,
    pub voice_vocabulary: String,
    /// Notification sound volume (0-100) and custom sound file path.
    pub notification_volume: u8,
    pub notification_custom_file: String,
    /// Spoken language sent to the transcriber.
    pub dictation_language: crate::dictation::DictationLanguage,
    /// OpenAI-compatible transcription endpoint; empty derives it from the active provider.
    pub dictation_endpoint: String,
    /// Transcription model name for the endpoint (`whisper-1` when empty).
    pub dictation_model: String,
    /// Path to a whisper.cpp ggml model file for local transcription.
    pub dictation_whisper_model: String,
    /// Stop recording after a pause once speech was heard (energy VAD).
    pub dictation_silence_stop: bool,
    /// Tokens (input plus output) each subagent may spend before it stops; 0 is no cap.
    pub subagent_token_budget: u64,
    /// Most subagents the built-in agent runs at once.
    pub subagent_parallel: usize,
    /// Which tab the tab-cycling shortcuts move to.
    pub tab_order: super::super::TabOrder,
    /// Single-clicking a file opens it in a reusable preview tab (italic title).
    pub preview_tabs: bool,
    /// Keep files, Markdown previews and diffs in the right inspector instead of centre tabs.
    pub open_files_in_side_panel: bool,
    /// Save the open file after a short pause in typing.
    pub auto_save: bool,
    /// Pause after the last edit before auto save writes, in milliseconds.
    pub auto_save_delay_ms: u32,
    /// Named monospace family of the code editor; Default follows the terminal font.
    pub editor_font_family: TerminalFontFamily,
    /// Code editor font weight (100..900; 400 regular).
    pub editor_font_weight: u16,
    /// Code editor line height: 0 automatic, 1..3 font-size multiplier, or >= 8 pixels.
    pub editor_line_height: f32,
    /// Shape code editor ligatures off, automatically for known families, or on.
    pub editor_ligatures: EditorLigatures,
    /// Line endings the editor writes on save.
    pub editor_end_of_line: EditorEndOfLine,
    /// Diff layout new diffs open in.
    pub diff_default_view: DiffDefaultView,
    /// Wrap long lines in new diffs.
    pub diff_wrap_lines: bool,
    /// Show the whole file with unchanged regions folded in new diffs.
    pub diff_collapse_unchanged: bool,
    /// Record who wrote each line and mark it in diffs.
    pub diff_authorship: bool,
    /// View Markdown files open in.
    pub markdown_default_view: MarkdownDefaultView,
    /// Let the terminal palette follow the app light/dark theme (Paper / Midnight).
    pub terminal_follows_app_theme: bool,
    /// Ask before closing a chat with a running turn or a terminal with a running command.
    pub confirm_close_running: bool,
    /// Ask before closing a pinned tab.
    pub confirm_close_pinned: bool,
    /// Ask before removing an automation.
    pub confirm_delete_automation: bool,
    pub confirm_force_push: bool,
    /// Managed agent status hooks installed in each CLI config (opt-in, after consent).
    pub agent_status_hooks: bool,
    /// The user accepted the agent status hooks consent dialog.
    pub agent_status_hooks_consented: bool,
    /// The file as this window last saw it; other windows write it too.
    #[serde(skip)]
    pub(crate) file: lumen_core::fsutil::SharedFile,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: lumen_core::lenient::Extra,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            lang: Lang::System,
            notify_turn: true,
            notify_agent: true,
            notify_approval: true,
            notify_error: true,
            notify_job: true,
            notify_terminal_bell: false,
            dnd: false,
            notify_hidden_workspaces: true,
            dock_unread: false,
            perf_disk_notice: true,
            perf_tabs_notice: true,
            perf_history_notice: true,
            quiet_hours: false,
            quiet_start: crate::notify::QUIET_HOURS_DEFAULT_START,
            quiet_end: crate::notify::QUIET_HOURS_DEFAULT_END,
            indent_width: 0,
            terminal_shell: String::new(),
            terminal_shell_integration: true,
            density: Density::Comfortable,
            editor_font_size: EDITOR_FONT_DEFAULT,
            terminal_font_size: TERMINAL_FONT_DEFAULT,
            terminal_font_family: TerminalFontFamily::Default,
            terminal_line_height: TERMINAL_LINE_HEIGHT_DEFAULT,
            word_wrap: true,
            editor_minimap: false,
            editor_inline_blame: false,
            terminal_scheme: String::new(),
            editor_formatters: std::collections::BTreeMap::new(),
            terminal_scrollback: 5_000,
            terminal_copy_on_select: false,
            terminal_palette: TerminalPalette::Midnight,
            suppress_when_focused: true,
            notify_sound: true,
            sound_turn: NotifySound::Glass,
            sound_agent: NotifySound::Hero,
            reduce_motion: ReduceMotion::System,
            follow_system_theme: true,
            theme_id: String::new(),
            menu_bar_mode: MenuBarMode::default(),
            window_translucency: false,
            dictation_engine: crate::dictation::DictationEngine::Auto,
            voice_model_location: 0,
            voice_vocabulary: String::new(),
            notification_volume: 70,
            notification_custom_file: String::new(),
            dictation_language: crate::dictation::DictationLanguage::Auto,
            dictation_endpoint: String::new(),
            dictation_model: String::new(),
            dictation_whisper_model: String::new(),
            dictation_silence_stop: false,
            subagent_token_budget: 0,
            subagent_parallel: lumen_provider::SUBAGENT_PARALLEL_DEFAULT,
            tab_order: super::super::TabOrder::MostRecent,
            preview_tabs: true,
            open_files_in_side_panel: false,
            auto_save: false,
            auto_save_delay_ms: AUTO_SAVE_DELAY_DEFAULT,
            editor_font_family: TerminalFontFamily::Default,
            editor_font_weight: EDITOR_WEIGHT_DEFAULT,
            editor_line_height: 0.0,
            editor_ligatures: EditorLigatures::Off,
            editor_end_of_line: EditorEndOfLine::Auto,
            diff_default_view: DiffDefaultView::Inline,
            diff_wrap_lines: false,
            diff_collapse_unchanged: false,
            diff_authorship: true,
            markdown_default_view: MarkdownDefaultView::Preview,
            terminal_follows_app_theme: true,
            confirm_close_running: true,
            confirm_close_pinned: true,
            confirm_delete_automation: true,
            confirm_force_push: true,
            agent_status_hooks: false,
            agent_status_hooks_consented: false,
            file: Default::default(),
        }
    }
}
