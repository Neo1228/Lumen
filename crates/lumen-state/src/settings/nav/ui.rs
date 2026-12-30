//! What the settings window keeps: selection, open controls and field text.

use super::*;

/// A destructive Settings action that needs a second press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    ForcePush,
    ClearHistory,
    ClearInbox,
    ClearRecents,
    ForgetTrust,
    BotRemove(String),
    /// `<bot id>/<connector slug>`.
    BotConnectorRemove(String),
    BotRoomRemove(String),
    BotItemRemove(String),
    BotScheduleRemove(String),
    VoiceModelRemove(u8),
    BotWebhookRemove(String),
    AccountRemove(String),
    /// `<cli id>/<account id>`.
    CliAccountRemove(String),
    MigrateSecrets,
    PluginRemove(String),
    DeviceRevoke(String),
    ShareRevoke(String),
    MemoryForget(String),
    /// Cookies, or all browsing data when true.
    BrowserClear(bool),
    /// Let phones on the local network reach the companion.
    MobileNetwork,
}

/// Everything the Settings page remembers between frames.
#[derive(Debug)]
pub struct SettingsUi {
    pub(crate) prefs: Prefs,
    pub(crate) workflow: super::super::workflow::WorkflowPrefs,
    pub(super) pane: SettingsPane,
    pub(super) result_index: usize,
    pub(super) nav_open: bool,
    pub(super) focus: Option<SettingsField>,
    pub(super) fields: HashMap<SettingsField, TextField>,
    /// Row anchor the view should scroll to; the view reports its position through `anchor_at`.
    pub(super) pending_anchor: Option<&'static str>,
    /// The typed API keys are shown instead of dots.
    pub(super) reveal_keys: bool,
    /// Where "Install the lumen command" would write, while it asks.
    pub(crate) cli_link: Option<std::path::PathBuf>,
    pub(super) resolved_scroll: Cell<Option<f32>>,
    pub(super) nav_scroll: f32,
    /// Content and visible height of the sidebar list, reported by the view.
    pub(super) nav_extent: Cell<(f32, f32)>,
    pub(super) highlight: Option<(&'static str, Instant)>,
    /// Serial bumped each time a row highlight starts, so the view can restart its flash.
    pub(super) highlight_serial: u64,
    pub(crate) confirm: Option<(Confirm, Instant)>,
    /// Rail control that held keyboard focus when Settings hid the rail; closing returns to it.
    pub(crate) rail_focus: Option<String>,
    pub(crate) mcp: McpUi,
    pub(crate) doctor: DoctorState,
    pub(crate) git: GitFacts,
    pub(crate) mobile: MobileUi,
    pub(crate) emulator: super::super::emulator::EmulatorUi,
    pub(crate) remote: RemoteHostsUi,
    pub(crate) privacy: PrivacyUi,
    pub(crate) integrations: super::super::integrations::IntegrationsUi,
    /// Custom colour themes read from the data dir.
    pub(crate) themes: ThemesUi,
    pub(crate) transfer: super::super::transfer::Transfer,
    /// Cached OS Reduce Motion flag, filled on a background thread.
    pub(crate) os_reduce_motion: Arc<AtomicBool>,
    /// Cached OS High Contrast flag, filled on a background thread.
    pub(crate) os_high_contrast: Arc<AtomicBool>,
    /// Cached OS Reduce Transparency flag, filled on the same background thread.
    pub(crate) os_reduce_transparency: Arc<AtomicBool>,
    /// Last accessibility atomics observed by `tick`; a change repaints the window.
    pub(crate) os_reduce_motion_seen: Cell<bool>,
    pub(crate) os_high_contrast_seen: Cell<bool>,
    pub(crate) os_reduce_transparency_seen: Cell<bool>,
    /// Cached OS dark appearance, refreshed by a poller while `os_follow_theme` is set.
    pub(crate) os_dark: Arc<AtomicBool>,
    /// Whether the poller should read the OS appearance (mirrors `Prefs::follow_system_theme`).
    pub(crate) os_follow_theme: Arc<AtomicBool>,
    /// The OS appearance the last tick saw, to repaint on a change.
    pub(crate) os_dark_seen: Cell<bool>,
    /// Whether the view has a Shortcuts pane to show.
    pub(super) shortcuts_available: bool,
    /// Row dropdown currently expanded (`settings_select_row`).
    pub(super) open_select: Option<&'static str>,
    /// Highlighted choice of the open dropdown (`None`: the selected one).
    pub(in super::super) select_cursor: Option<usize>,
    /// Choices the open dropdown drew last frame, in order (see `select.rs`).
    pub(in super::super) select_choices: std::cell::RefCell<Vec<super::super::select::Choice>>,
    /// Filter chip of the Shortcuts pane (0 all, 1 modified, 2 unassigned, 3 conflicts).
    pub(in super::super) shortcut_filter: usize,
    /// Category filter of the Shortcuts pane (0 all, else 1 + index into `ShortcutCategory::ALL`).
    pub(in super::super) shortcut_category: usize,
    /// Scope filter of the Shortcuts pane (0 all, else 1 + index into `ShortcutScope::ALL`).
    pub(in super::super) shortcut_scope: usize,
    /// Chords of actions the user disabled this run, for one-press Enable.
    pub(crate) shortcut_stash: HashMap<String, Vec<Chord>>,
    /// Runtime state of the General pane's tab order, auto save and confirmations.
    pub(crate) general: super::super::general_prefs::GeneralRuntime,
    /// The General sub-page that is open (`None`: the pane itself).
    pub(crate) sub: Option<super::super::SettingsSub>,
    /// `general.json`: workspace folder, worktree sources and the Open in apps.
    pub(crate) general_file: super::super::GeneralFile,
    pub(crate) general_pages: super::super::general_pages::GeneralPagesRuntime,
    /// Id of a new custom Open in app that is not saved yet.
    pub(crate) custom_draft: Option<String>,
    /// Appearance > Advanced disclosure expanded (view-only state).
    pub(super) appearance_advanced: bool,
    /// Expanded "show more" sections (how-to steps, add forms), by id.
    pub(super) disclosed: std::collections::BTreeSet<&'static str>,
}

impl SettingsUi {
    /// Start following the OS appearance settings. Only a windowed app does: headless snapshots
    /// and tests must not change with the host's settings or with the probe's speed.
    pub(crate) fn watch_os(&self) {
        crate::os::watch_os_settings(
            &self.os_reduce_motion,
            &self.os_high_contrast,
            &self.os_reduce_transparency,
            &self.os_dark,
            &self.os_follow_theme,
        );
    }

    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let os_reduce_motion = Arc::new(AtomicBool::new(false));
        let os_high_contrast = Arc::new(AtomicBool::new(false));
        let os_reduce_transparency = Arc::new(AtomicBool::new(false));
        let prefs = Prefs::load(data_dir);
        let os_dark = Arc::new(AtomicBool::new(false));
        let os_follow_theme = Arc::new(AtomicBool::new(prefs.follow_system_theme));
        let fields: HashMap<SettingsField, TextField> = SettingsField::ALL
            .iter()
            .map(|field| {
                (
                    *field,
                    TextField::new(Lines::Single).with_limit(FIELD_MAX_CHARS),
                )
            })
            .collect();
        let mut ui = Self {
            prefs,
            workflow: Self::load_workflow(data_dir),
            pane: SettingsPane::General,
            result_index: 0,
            nav_open: false,
            focus: None,
            fields,
            pending_anchor: None,
            reveal_keys: false,
            cli_link: None,
            resolved_scroll: Cell::new(None),
            nav_scroll: 0.0,
            nav_extent: Cell::new((0.0, 0.0)),
            highlight: None,
            highlight_serial: 0,
            confirm: None,
            rail_focus: None,
            mcp: McpUi::default(),
            doctor: DoctorState::default(),
            git: GitFacts::default(),
            mobile: MobileUi::default(),
            emulator: super::super::emulator::EmulatorUi::default(),
            remote: RemoteHostsUi::default(),
            privacy: PrivacyUi::default(),
            integrations: super::super::integrations::IntegrationsUi::default(),
            themes: ThemesUi::load(data_dir),
            transfer: super::super::transfer::Transfer::default(),
            os_reduce_motion,
            os_reduce_motion_seen: Cell::new(false),
            os_dark_seen: Cell::new(os_dark.load(std::sync::atomic::Ordering::Relaxed)),
            os_dark,
            os_follow_theme,
            os_high_contrast,
            os_reduce_transparency,
            os_reduce_transparency_seen: Cell::new(false),
            os_high_contrast_seen: Cell::new(false),
            shortcuts_available: true,
            open_select: None,
            select_cursor: None,
            select_choices: std::cell::RefCell::new(Vec::new()),
            shortcut_filter: 0,
            shortcut_category: 0,
            shortcut_scope: 0,
            shortcut_stash: HashMap::new(),
            general: super::super::general_prefs::GeneralRuntime::default(),
            sub: None,
            general_file: super::super::GeneralFile::load(data_dir),
            general_pages: super::super::general_pages::GeneralPagesRuntime::default(),
            custom_draft: None,
            appearance_advanced: true,
            disclosed: std::collections::BTreeSet::new(),
        };
        ui.general_file
            .adopt_worktree_location(&mut ui.workflow, data_dir);
        ui.prefs.adopt_voice_location();
        ui.prefill_dictation_fields();
        ui
    }

    pub(crate) fn prefill_dictation_fields(&mut self) {
        let endpoint = self.prefs.dictation_endpoint.clone();
        let model = self.prefs.dictation_model.clone();
        let whisper = self.prefs.dictation_whisper_model.clone();
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationEndpoint) {
            field.set_text(&endpoint);
            field.move_doc_end(false);
        }
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationModel) {
            field.set_text(&model);
            field.move_doc_end(false);
        }
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationWhisperModel) {
            field.set_text(&whisper);
            field.move_doc_end(false);
        }
    }

    pub const fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub const fn pane(&self) -> SettingsPane {
        self.pane
    }

    /// The General sub-page that is open.
    pub const fn sub(&self) -> Option<super::super::SettingsSub> {
        self.sub
    }

    /// The row dropdown currently expanded, keyed by its id.
    pub const fn open_select(&self) -> Option<&'static str> {
        self.open_select
    }

    pub(crate) fn toggle_select(&mut self, id: &'static str) {
        self.select_cursor = None;
        self.open_select = if self.open_select == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    pub(crate) fn close_select(&mut self) {
        self.select_cursor = None;
        self.open_select = None;
    }

    pub fn query(&self) -> &str {
        self.text(SettingsField::Search)
    }

    pub const fn result_index(&self) -> usize {
        self.result_index
    }

    /// True while the navigation list replaces the page (narrow panes).
    pub const fn nav_open(&self) -> bool {
        self.nav_open
    }

    pub const fn focus(&self) -> Option<SettingsField> {
        self.focus
    }

    pub fn text(&self, field: SettingsField) -> &str {
        self.fields.get(&field).map_or("", TextField::text)
    }

    /// The editing state of `field` (caret, selection, preedit, undo).
    pub fn field(&self, field: SettingsField) -> Option<&TextField> {
        self.fields.get(&field)
    }

    pub(crate) fn field_mut(&mut self, field: SettingsField) -> Option<&mut TextField> {
        self.fields.get_mut(&field)
    }

    /// IME composition in the focused field, drawn at its caret.
    pub fn preedit(&self) -> &str {
        self.focus
            .and_then(|field| self.fields.get(&field))
            .map_or("", TextField::preedit)
    }

    pub const fn keys_revealed(&self) -> bool {
        self.reveal_keys
    }

    #[must_use]
    pub const fn pending_anchor(&self) -> Option<&'static str> {
        self.pending_anchor
    }

    /// The view found the pending anchor's row `y` pixels down the page.
    pub fn anchor_at(&self, y: f32) {
        self.resolved_scroll.set(Some(y));
    }

    pub const fn nav_scroll(&self) -> f32 {
        self.nav_scroll
    }

    /// The view reports the sidebar list's content and visible height.
    pub fn report_nav_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() {
            self.nav_extent.set((content_h, view_h));
        }
    }

    pub fn highlighted(&self, anchor: &str) -> bool {
        self.highlight.is_some_and(|(shown, _)| shown == anchor)
    }

    /// Serial of the current target highlight, stable while it lasts.
    pub const fn highlight_serial(&self) -> u64 {
        self.highlight_serial
    }

    pub fn confirm_armed(&self, action: &Confirm) -> bool {
        self.confirm
            .as_ref()
            .is_some_and(|(armed, _)| armed == action)
    }

    pub const fn mcp(&self) -> &McpUi {
        &self.mcp
    }

    pub const fn doctor(&self) -> &DoctorState {
        &self.doctor
    }

    pub const fn git(&self) -> &GitFacts {
        &self.git
    }

    pub const fn mobile(&self) -> &MobileUi {
        &self.mobile
    }

    pub const fn remote(&self) -> &RemoteHostsUi {
        &self.remote
    }

    pub const fn privacy(&self) -> &PrivacyUi {
        &self.privacy
    }

    pub fn results(&self) -> Vec<SettingsHit> {
        let mut hits = search_settings(self.query(), self.shortcuts_available);
        hits.truncate(SEARCH_RESULT_LIMIT);
        hits
    }

    /// Matches past the shown limit.
    pub fn hidden_results(&self) -> usize {
        search_settings(self.query(), self.shortcuts_available)
            .len()
            .saturating_sub(SEARCH_RESULT_LIMIT)
    }

    pub const fn shortcuts_available(&self) -> bool {
        self.shortcuts_available
    }
}
