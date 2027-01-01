//! Running the agent for a bot: the runner trait, the provider-backed runner, the prompt a bot
//! runs with and the folder it works in.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use lumen_provider::record::{self, Recording};
use lumen_provider::{
    ApprovalHook, ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, McpServerConfig,
    ProviderRegistry, Role,
};

use crate::home::{self, MEMORY_FILE, SOUL_FILE};
use crate::memory::{self, Memory};
use crate::model::{Bot, BotMode, BotScope};
use crate::store::BotStore;

/// Turns of history sent with a prompt.
pub(crate) const HISTORY_TURNS: usize = 20;

/// One earlier message of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub assistant: bool,
    pub text: String,
}

/// Asks the person behind a run whether a tool call may go ahead. A run without one denies
/// every tool call that needs approval.
#[derive(Clone)]
pub struct BotApproval(pub ApprovalHook);

impl std::fmt::Debug for BotApproval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BotApproval")
    }
}

/// Adds what a chat in `cwd` sends (instructions files, skills) to `system`; `data_dir` holds
/// what the user approved.
pub type InstructionComposer = fn(data_dir: &Path, system: &str, cwd: &Path) -> String;

static COMPOSER: OnceLock<InstructionComposer> = OnceLock::new();

/// Install how bots with [`Bot::project_instructions`] compose their prompt. The first one
/// installed stays.
pub fn set_instruction_composer(composer: InstructionComposer) {
    let _ = COMPOSER.set(composer);
}

/// The system prompt of `request`, with the project's instructions when the bot asks for them.
fn composed_system(request: &RunRequest) -> String {
    let in_project = !matches!(request.bot.scope, BotScope::Home);
    match (COMPOSER.get(), &request.record.data_dir) {
        (Some(compose), Some(data_dir)) if request.bot.project_instructions && in_project => {
            compose(data_dir, &request.system, &request.cwd)
        }
        _ => request.system.clone(),
    }
}

/// How a bot's turns are recorded: a ledger and restore points under the data folder that
/// holds the bots folder.
#[must_use]
pub fn recording(store: &BotStore, bot: &Bot, conversation: &str) -> Recording {
    Recording {
        data_dir: store.root().parent().map(Path::to_path_buf),
        session: format!("bot-{}-{conversation}", bot.folder),
        restore_point: true,
    }
}

/// A conversation that was forgotten takes the restore copies of its turns with it.
pub(crate) fn forget_restore_points(store: &BotStore, bot: &Bot, conversation: &str) {
    let recording = recording(store, bot, conversation);
    if let Some(data_dir) = &recording.data_dir {
        let session = record::restore_dir_name(&recording.session);
        record::purge_restore_points(data_dir, |name| name == session);
    }
}

/// Everything one agent run needs.
#[derive(Clone, Debug)]
pub struct RunRequest {
    pub bot: Bot,
    pub system: String,
    pub history: Vec<Turn>,
    pub prompt: String,
    pub cwd: PathBuf,
    pub cancel: Arc<AtomicBool>,
    /// MCP servers selected for this bot and run.
    pub mcp_servers: Vec<McpServerConfig>,
    /// Routes tool approvals to the owner; `None` denies every tool that needs one.
    pub approval: Option<BotApproval>,
    /// Where the turn's ledger records and restore point go.
    pub record: Recording,
}

/// Runs one agent turn.
pub trait AgentRunner: Send + Sync + std::fmt::Debug {
    /// Run the request, calling `on_text` with each streamed piece of the answer, and return the
    /// full answer.
    ///
    /// # Errors
    /// The failure text shown to the person who asked.
    fn run(&self, request: &RunRequest, on_text: &mut dyn FnMut(&str)) -> Result<String, String>;
}

/// Runs bot turns through a provider registry (native harness, CLI agents, API models).
#[derive(Clone, Debug)]
pub struct ProviderRunner {
    /// `None` discovers the registry for every run, so a key or account added since the bot
    /// started is picked up and no other owner has to share its registry.
    registry: Option<Arc<ProviderRegistry>>,
    /// `(provider, model)` used when the bot sets none.
    default_model: Option<(String, String)>,
}

impl ProviderRunner {
    /// A runner over `registry`; `default_model` fills in a bot's empty agent.
    #[must_use]
    pub fn new(registry: Arc<ProviderRegistry>, default_model: Option<(String, String)>) -> Self {
        Self {
            registry: Some(registry),
            default_model,
        }
    }

    /// A runner that discovers the providers anew for each run.
    #[must_use]
    pub const fn discovering() -> Self {
        Self {
            registry: None,
            default_model: None,
        }
    }

    fn resolve(&self, registry: &ProviderRegistry, bot: &Bot) -> Result<(String, String), String> {
        let (provider, model) = (bot.agent.provider.trim(), bot.agent.model.trim());
        if !provider.is_empty() && !model.is_empty() {
            return Ok((provider.to_owned(), model.to_owned()));
        }
        if let Some((provider, model)) = &self.default_model {
            return Ok((provider.clone(), model.clone()));
        }
        registry
            .default_model()
            .map(|spec| (spec.provider.clone(), spec.id.clone()))
            .ok_or_else(|| "no model is available for this bot".to_owned())
    }
}

const fn harness_mode(mode: BotMode) -> HarnessMode {
    match mode {
        BotMode::Plan => HarnessMode::Plan,
        BotMode::Build => HarnessMode::Build,
        BotMode::Full => HarnessMode::Full,
    }
}

fn effort_of(name: &str) -> Effort {
    Effort::ALL
        .into_iter()
        .find(|effort| effort.as_str().eq_ignore_ascii_case(name.trim()))
        .unwrap_or(Effort::Medium)
}

impl AgentRunner for ProviderRunner {
    fn run(&self, request: &RunRequest, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
        let discovered;
        let registry = match &self.registry {
            Some(shared) => shared.as_ref(),
            None => {
                discovered = ProviderRegistry::discover();
                &discovered
            }
        };
        let (provider, model) = self.resolve(registry, &request.bot)?;
        let mut messages: Vec<ChatMessage> = request
            .history
            .iter()
            .map(|turn| ChatMessage {
                role: if turn.assistant {
                    Role::Assistant
                } else {
                    Role::User
                },
                content: turn.text.clone(),
                images: Vec::new(),
                rounds: Vec::new(),
            })
            .collect();
        messages.push(ChatMessage {
            role: Role::User,
            content: request.prompt.clone(),
            images: Vec::new(),
            rounds: Vec::new(),
        });
        let chat = ChatRequest {
            provider,
            model,
            effort: effort_of(&request.bot.agent.effort),
            mode: harness_mode(request.bot.agent.mode),
            cwd: request.cwd.clone(),
            // A bot works in the one folder it is bound to.
            extra_roots: Vec::new(),
            system: composed_system(request),
            messages,
            cancel: request.cancel.clone(),
            approval: Some(
                request
                    .approval
                    .as_ref()
                    .map_or_else(lumen_provider::deny_all_hook, |ask| ask.0.clone()),
            ),
            mcp_servers: request.mcp_servers.clone(),
            budget: Default::default(),
            agent_session: None,
            diagnostics: None,
            side: false,
            env: Default::default(),
        };
        let mut streamed = String::new();
        let mut done: Option<String> = None;
        let mut failure: Option<String> = None;
        let (result, _) =
            registry.send_recorded(&chat, &request.record, &mut |event| match event {
                ChatEvent::Delta(text) => {
                    on_text(&text);
                    streamed.push_str(&text);
                }
                ChatEvent::Done { text } => done = Some(text),
                ChatEvent::Error(error) => failure = Some(error.message),
                _ => {}
            });
        if request.cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_owned());
        }
        if let Err(err) = result {
            return Err(failure.unwrap_or_else(|| err.to_string()));
        }
        if let Some(message) = failure {
            return Err(message);
        }
        Ok(done.filter(|text| !text.is_empty()).unwrap_or(streamed))
    }
}

/// The system prompt a bot runs with: soul, instructions, memory and the channel it speaks in.
#[must_use]
pub fn system_prompt(bot: &Bot, soul: &str, memory: &Memory, channel: &str) -> String {
    let mut out = String::new();
    out.push_str(soul.trim());
    if !bot.instructions.trim().is_empty() {
        out.push_str("\n\n## Standing instructions\n\n");
        out.push_str(bot.instructions.trim());
    }
    let block = memory::prompt_block(memory);
    if !block.is_empty() {
        out.push_str("\n\n");
        out.push_str(&block);
    }
    if let Some(hint) = crate::mcp::tools_hint(bot) {
        out.push_str("\n\n");
        out.push_str(&hint);
    }
    if let Some(hint) = crate::mcp::mcp_hint(bot) {
        out.push_str("\n\n");
        out.push_str(&hint);
    }
    out.push_str(&format!(
        "\n\nYou are {name}. You are talking through {channel}. Reply in plain text, short and direct. \
         Your home folder holds {SOUL_FILE} and {MEMORY_FILE}.",
        name = bot.name
    ));
    out
}

/// Load a bot's soul and memory and build its system prompt.
#[must_use]
pub fn load_system(store: &BotStore, bot: &Bot, channel: &str) -> String {
    let dir = store.home_dir(bot);
    let soul = home::read_text(&dir.join(SOUL_FILE)).unwrap_or_default();
    let memory = Memory::parse(&home::read_text(&dir.join(MEMORY_FILE)).unwrap_or_default());
    system_prompt(bot, &soul, &memory, channel)
}

/// Tell the plugins about the worktree `path` of `repo`. The bot does not wait for them, and what
/// they report goes to their own log.
fn tell_plugins(store: &BotStore, repo: PathBuf, path: PathBuf, branch: String) {
    use lumen_workspace::plugins::v2::standalone;
    let Some(data) = store.root().parent().map(Path::to_path_buf) else {
        return;
    };
    std::thread::spawn(move || standalone::worktree_created(&data, &repo, &path, &branch));
}

/// The folder a bot's agent runs in. A worktree scope creates its worktree on first use.
///
/// # Errors
/// The reason the folder cannot be used.
pub fn resolve_cwd(store: &BotStore, bot: &Bot) -> Result<PathBuf, String> {
    match &bot.scope {
        BotScope::Home => Ok(store.home_dir(bot)),
        BotScope::Project { path } => {
            let dir = PathBuf::from(path);
            if dir.is_dir() {
                Ok(dir)
            } else {
                Err(format!("the project folder {path} does not exist"))
            }
        }
        BotScope::Worktree { repo, base } => {
            let root = PathBuf::from(repo);
            if !root.is_dir() {
                return Err(format!("the repository {repo} does not exist"));
            }
            let spec = lumen_workspace::worktree_scan::CreateSpec {
                name: format!("bot-{}", bot.folder),
                branch: format!("bot/{}", bot.folder),
                base: base.clone(),
                ..Default::default()
            };
            let dest = spec
                .destination(&root)
                .ok_or_else(|| "cannot place a worktree next to this repository".to_owned())?;
            if dest.is_dir() {
                return Ok(dest);
            }
            let made = lumen_workspace::worktree_scan::create(&root, &spec)
                .map_err(|err| err.to_string())?;
            tell_plugins(store, root, made.clone(), spec.branch);
            Ok(made)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;
    use lumen_provider::ModelSpec;
    use std::sync::Mutex;

    /// A bot turn on a scripted model that edits one file, and the system prompt it was sent.
    fn run_in(dir: &TestDir, scope: BotScope, project_instructions: bool) -> String {
        set_instruction_composer(|_, system, cwd| {
            format!("{system}\n<rules of {}>", cwd.display())
        });
        let seen = Arc::new(Mutex::new(String::new()));
        let sent = Arc::clone(&seen);
        let mut registry = ProviderRegistry::discover_in(&dir.join("providers"));
        registry.add_fake_model(
            ModelSpec {
                provider: "fake".into(),
                provider_label: "fake".into(),
                id: "edits".into(),
                label: "edits".into(),
                efforts: Effort::ALL.to_vec(),
                available: true,
                note: String::new(),
                agentic: true,
            },
            Arc::new(
                move |request: &ChatRequest, emit: &mut dyn FnMut(ChatEvent)| {
                    sent.lock().unwrap().clone_from(&request.system);
                    std::fs::write(request.cwd.join("note.txt"), "new\n").unwrap();
                    emit(ChatEvent::FileChange(lumen_provider::FileChange {
                        path: "note.txt".into(),
                        before: lumen_provider::FileContent::Absent,
                        after: lumen_provider::FileContent::Bytes(b"new\n".to_vec()),
                        added: 1,
                        removed: 0,
                        executable: false,
                    }));
                    emit(ChatEvent::Done { text: "ok".into() });
                },
            ),
        );
        let store = BotStore::new(dir.join("data").join("bots"));
        let mut bot = Bot {
            folder: "ada".into(),
            scope,
            project_instructions,
            ..Bot::default()
        };
        bot.agent.provider = "fake".into();
        bot.agent.model = "edits".into();
        let cwd = dir.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let request = RunRequest {
            record: recording(&store, &bot, "chat"),
            bot,
            system: "soul".into(),
            history: Vec::new(),
            prompt: "do it".into(),
            cwd,
            cancel: Arc::default(),
            mcp_servers: Vec::new(),
            approval: None,
        };
        ProviderRunner::new(Arc::new(registry), None)
            .run(&request, &mut |_| {})
            .unwrap();
        seen.lock().unwrap().clone()
    }

    #[test]
    fn a_bot_turn_leaves_a_ledger_and_a_restore_point() {
        let dir = TestDir::new("runner-record");
        run_in(&dir, BotScope::Home, false);
        let data = dir.join("data");
        let ledger = std::fs::read_to_string(record::ledger_path(&data, "bot-ada-chat")).unwrap();
        assert!(ledger.contains("\"kind\":\"file\""), "{ledger}");
        assert!(ledger.contains("\"kind\":\"reply\""), "{ledger}");
        let point = std::fs::read_dir(data.join("restore").join("bot-ada-chat"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        record::restore_turn(&point).unwrap();
        assert!(!dir.join("work").join("note.txt").exists());
    }

    #[test]
    fn project_instructions_are_sent_only_when_the_bot_asks_for_them() {
        let dir = TestDir::new("runner-compose");
        let project = || BotScope::Project {
            path: dir.join("work").to_string_lossy().into_owned(),
        };
        assert_eq!(run_in(&dir, project(), false), "soul");
        assert_eq!(run_in(&dir, BotScope::Home, true), "soul");
        assert!(run_in(&dir, project(), true).starts_with("soul\n<rules of "));
    }

    #[test]
    fn system_prompt_carries_soul_instructions_and_memory() {
        let bot = Bot {
            name: "Ada".into(),
            instructions: "Be brief.".into(),
            ..Bot::default()
        };
        let text = system_prompt(
            &bot,
            "# Ada\nI review.",
            &Memory::parse("- likes tabs\n"),
            "Telegram",
        );
        assert!(text.starts_with("# Ada"));
        assert!(
            text.contains("Be brief.")
                && text.contains("- likes tabs")
                && text.contains("Telegram")
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_worktree_of_a_bot_is_told_to_the_plugins() {
        use lumen_common::testutil::{git, init_repo};
        let dir = TestDir::new("runner-notice").canonical();
        let (data, repo, told) = (dir.join("data"), dir.join("repo"), dir.join("told"));
        let plugin = data.join("plugins/told");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("a.txt"), "a").unwrap();
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let command = format!("cat > '{0}.new' && mv '{0}.new' '{0}'", told.display());
        let manifest = serde_json::json!({"name": "Told", "version": "1",
            "permissions": ["hooks"], "hooks": {"on_worktree_created": [command]}});
        std::fs::write(plugin.join("lumen-plugin.json"), manifest.to_string()).unwrap();
        let found = lumen_workspace::plugins::discover(&repo, &data);
        let hash = &found[0].manifest_hash;
        lumen_workspace::plugins::set_trusted(&data, &found[0].key(), true, hash).unwrap();
        let bot = Bot {
            folder: "ada".into(),
            scope: BotScope::Worktree {
                repo: repo.to_string_lossy().into_owned(),
                base: String::new(),
            },
            ..Bot::default()
        };
        let made = resolve_cwd(&BotStore::new(data.join("bots")), &bot).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !told.is_file() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&told).unwrap();
        let payload: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(payload["branch"], "bot/ada");
        assert_eq!(payload["workspace"], *made.to_string_lossy());
    }

    #[test]
    fn scopes_resolve_to_folders_or_explain_why_not() {
        let dir = TestDir::new("runner-cwd");
        let store = BotStore::new(dir.join("bots"));
        let mut bot = Bot {
            folder: "ada".into(),
            ..Bot::default()
        };
        assert_eq!(
            resolve_cwd(&store, &bot).expect("home"),
            dir.join("bots/ada")
        );
        bot.scope = BotScope::Project {
            path: dir.join("nope").to_string_lossy().into_owned(),
        };
        assert!(
            resolve_cwd(&store, &bot)
                .expect_err("missing")
                .contains("does not exist")
        );
        std::fs::create_dir_all(dir.join("proj")).expect("dir");
        bot.scope = BotScope::Project {
            path: dir.join("proj").to_string_lossy().into_owned(),
        };
        assert_eq!(
            resolve_cwd(&store, &bot).expect("project"),
            dir.join("proj")
        );
        bot.scope = BotScope::Worktree {
            repo: dir.join("norepo").to_string_lossy().into_owned(),
            base: String::new(),
        };
        assert!(resolve_cwd(&store, &bot).is_err());
    }
}
