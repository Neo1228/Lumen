//! Running the agent for a bot: the runner trait, the provider-backed runner, the prompt a bot
//! runs with and the folder it works in.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_provider::{
    ApprovalHook, ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, McpServerConfig,
    ProviderRegistry, Role,
};

use crate::home::{self, MEMORY_FILE, SOUL_FILE};
use crate::memory::{self, Memory};
use crate::model::{Bot, BotMode, BotScope};
use crate::store::BotStore;

/// Turns of history sent with a prompt.
pub const HISTORY_TURNS: usize = 20;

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
            })
            .collect();
        messages.push(ChatMessage {
            role: Role::User,
            content: request.prompt.clone(),
            images: Vec::new(),
        });
        let chat = ChatRequest {
            provider,
            model,
            effort: effort_of(&request.bot.agent.effort),
            mode: harness_mode(request.bot.agent.mode),
            cwd: request.cwd.clone(),
            // A bot works in the one folder it is bound to.
            extra_roots: Vec::new(),
            system: request.system.clone(),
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
            side: false,
        };
        let mut streamed = String::new();
        let mut done: Option<String> = None;
        let mut failure: Option<String> = None;
        let result = registry.send(&chat, &mut |event| match event {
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
            lumen_workspace::worktree_scan::create(&root, &spec).map_err(|err| err.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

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
