//! What the plugin UI keeps.

use super::*;

pub(super) const PUBLISH_EVERY: Duration = Duration::from_secs(1);

pub(super) const SYNC_EVERY: Duration = Duration::from_millis(500);

/// Most plugin commands offered in the palette.
pub(super) const MAX_PALETTE_ENTRIES: usize = 256;

/// Prefix of the palette ids of plugin commands: `plugin:<plugin>:<command>`.
pub(crate) const PALETTE_PREFIX: &str = "plugin:";

/// Marks a palette entry that opens a plugin terminal profile instead of running a command.
pub(super) const TERMINAL_PREFIX: &str = "@terminal/";

/// What one declared setting looks like in the detail rows.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailSettingKind {
    Switch(bool),
    /// A choice cycled by pressing; the label of the current value.
    Choice(String),
    /// Free text or a number, edited in the shared field; the current value as text.
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DetailCapability {
    pub title: String,
    pub description: String,
    pub scope: String,
    pub sensitive: bool,
    pub granted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DetailSetting {
    pub key: String,
    pub title: String,
    pub description: String,
    pub kind: DetailSettingKind,
}

/// Everything the Plugins pane shows for one expanded format-2 plugin, in the current language.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginDetail {
    pub id: String,
    pub profile_line: String,
    pub source: Option<String>,
    pub capabilities: Vec<DetailCapability>,
    pub contributions: Vec<String>,
    pub warnings: Vec<String>,
    pub settings: Vec<DetailSetting>,
    pub activity: Vec<String>,
    /// Running, idle or the reason it stopped (command plugins only).
    pub process: Option<String>,
    pub update_note: Option<String>,
    pub surfaces: Vec<(Surface, String)>,
    pub installed: bool,
    pub trusted: bool,
    pub stale: bool,
}

/// A panel or page a plugin draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surface {
    pub plugin: String,
    pub page: bool,
    pub id: String,
}

/// What the single plugin text field is editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Editing {
    Setting { plugin: String, key: String },
    FormField { surface: Surface, key: String },
}

/// A panel listed by the inspector's Plugins tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockPanel {
    pub surface: Surface,
    pub title: String,
    pub plugin_name: String,
    pub selected: bool,
}

/// One status bar item, manifest defaults merged with what the plugin last pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginStatusItem {
    pub plugin: String,
    pub id: String,
    pub text: String,
    pub icon: Option<String>,
    pub tone: String,
    pub tooltip: String,
    pub right: bool,
    pub command: Option<String>,
}

/// An open panel or page, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceView {
    pub surface: Surface,
    pub title: String,
    pub plugin_name: String,
    /// `None` while a `command` plugin has not drawn anything yet.
    pub tree: Option<UiNode>,
}

/// One running call of a plugin command.
pub(super) struct Call {
    pub(super) plugin: String,
    pub(super) command: String,
    pub(super) job: Job<Result<Value, String>>,
}

pub(crate) struct PluginHost {
    pub(crate) runtime: Arc<PluginRuntime>,
    pub(super) bridge: Arc<SharedBridge>,
    pub(super) sync_key: String,
    pub(super) last_sync: Option<Instant>,
    pub(super) last_publish: Option<Instant>,
    pub(super) calls: Vec<Call>,
    pub(crate) selected: Option<String>,
    /// An effect of a plugin is being performed: what follows is not the person's act.
    pub(crate) acting: bool,
    pub(crate) surface: Option<Surface>,
    /// The panel the inspector's Plugins tab shows; `None` shows the first one.
    pub(crate) dock: Option<Surface>,
    pub(crate) dock_scroll: f32,
    /// Content and viewport height the dock reported last frame, for wheel clamping.
    pub(crate) dock_extent: std::cell::Cell<(f32, f32)>,
    pub(crate) editing: Option<Editing>,
    /// Text typed into a form field of an open plugin page: caret, selection, IME and undo come
    /// from the shared text field.
    pub(crate) edit_field: TextField,
    /// Form values the user is composing, keyed `<plugin>/<surface id>/<field>`.
    pub(crate) form_values: BTreeMap<String, Value>,
    /// Hidden by the user until the next load: results of a background action to show once.
    pub(super) notes: Arc<Mutex<Vec<String>>>,
    /// What the inbox already says about plugins that were passed over, until the user changes
    /// something about the plugins.
    pub(crate) told: HashSet<(String, lumen_workspace::hook_gate::Cause)>,
    /// Last update check per plugin id.
    pub(crate) update_status: BTreeMap<String, String>,
    /// Shell the next terminal tab starts instead of the configured one (set around one spawn).
    pub(crate) terminal_override: Mutex<Option<crate::plugin_actions::TerminalOverride>>,
    pub(crate) catalog: crate::plugin_catalog::CatalogUi,
}

impl std::fmt::Debug for PluginHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHost")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl PluginHost {
    #[allow(
        clippy::clone_on_ref_ptr,
        reason = "the clone coerces to a trait object"
    )]
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        install_plugin_net();
        let bridge = Arc::new(SharedBridge::new());
        let runtime = Arc::new(PluginRuntime::new(
            data_dir,
            bridge.clone(),
            Arc::new(UreqNet),
        ));
        Self {
            runtime,
            bridge,
            sync_key: String::new(),
            last_sync: None,
            last_publish: None,
            calls: Vec::new(),
            selected: None,
            acting: false,
            surface: None,
            dock: None,
            dock_scroll: 0.0,
            dock_extent: std::cell::Cell::new((0.0, 0.0)),
            editing: None,
            edit_field: TextField::new(Lines::Single).with_limit(4096),
            form_values: BTreeMap::new(),
            notes: Arc::default(),
            told: HashSet::new(),
            update_status: BTreeMap::new(),
            terminal_override: Mutex::new(None),
            catalog: crate::plugin_catalog::CatalogUi::default(),
        }
    }
}
