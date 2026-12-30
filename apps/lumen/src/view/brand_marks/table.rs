//! The brand table: the art and names of each service, one row per brand.

use crate::view::brand::{CLAUDE_ORANGE, DEEPSEEK_BLUE, GEMINI_BLUE, MISTRAL_ORANGE, QWEN_PURPLE};
use crate::view::prelude::*;

macro_rules! own {
    ($name:literal) => {
        include_str!(concat!("../../../../../assets/brand-marks/", $name, ".svg"))
    };
}
macro_rules! lobe {
    ($name:literal) => {
        include_str!(concat!("../../../../../assets/brand-icons/", $name, ".svg"))
    };
}

/// The theme on which a mark in fixed colours disappears.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Theme {
    Dark,
    Light,
}

/// One brand: a new provider or agent is one row in [`BRANDS`].
pub(super) struct Brand {
    /// The ids it goes by; the brand lookup also strips a `-cli` suffix.
    pub(super) ids: &'static [&'static str],
    /// The display name.
    pub(super) name: &'static str,
    /// `(on a light theme, on a dark theme, brand tint)`; no tint means the caller's colour.
    pub(super) mark: Option<(&'static str, &'static str, Option<u32>)>,
    /// The single-colour glyph of the provider and agent pickers and the status bar, with its
    /// tint where the brand colour reads on both themes.
    pub(super) glyph: Option<(&'static str, Option<Color>)>,
    /// A neutral chip goes behind the mark on this theme.
    pub(super) chip: Option<Theme>,
}

impl Brand {
    /// A row with a display name and no bundled mark.
    const fn named(ids: &'static [&'static str], name: &'static str) -> Self {
        Self {
            ids,
            name,
            mark: None,
            glyph: None,
            chip: None,
        }
    }
}

pub(super) static BRANDS: &[Brand] = &[
    Brand {
        ids: &["github"],
        name: "GitHub", // i18n-ignore
        mark: Some((own!("github-black"), own!("github-white"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["linear"],
        name: "Linear", // i18n-ignore
        mark: Some((own!("linear-ink"), own!("linear-white"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["gitlab"],
        name: "GitLab", // i18n-ignore
        mark: Some((own!("gitlab"), own!("gitlab"), Some(0xFC_6D26))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["gitea"],
        name: "Gitea", // i18n-ignore
        mark: Some((own!("gitea"), own!("gitea"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["azure-devops"],
        name: "Azure DevOps", // i18n-ignore
        mark: Some((own!("azure-devops"), own!("azure-devops"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["ollama"],
        name: "Ollama", // i18n-ignore
        mark: Some((lobe!("ollama"), lobe!("ollama"), None)),
        glyph: Some((lobe!("ollama"), None)),
        chip: None,
    },
    Brand {
        ids: &["openrouter"],
        name: "OpenRouter", // i18n-ignore
        mark: Some((lobe!("openrouter"), lobe!("openrouter"), None)),
        glyph: Some((lobe!("openrouter"), None)),
        chip: None,
    },
    Brand {
        ids: &["claude", "anthropic", "claude-code"],
        name: "Claude", // i18n-ignore
        mark: Some((own!("claude"), own!("claude"), None)),
        glyph: Some((lobe!("claude"), Some(CLAUDE_ORANGE))),
        chip: None,
    },
    Brand {
        ids: &["claude-agent-teams"],
        name: "Claude Agent Teams", // i18n-ignore
        mark: Some((own!("claude-agent-teams"), own!("claude-agent-teams"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["codex", "openai", "gpt"],
        name: "Codex", // i18n-ignore
        mark: Some((lobe!("openai"), lobe!("openai"), None)),
        glyph: Some((lobe!("openai"), None)),
        chip: None,
    },
    Brand {
        ids: &[
            "gemini",
            "google",
            "gemini-custom",
            "gemini-text",
            "gemini-tool",
        ],
        name: "Gemini", // i18n-ignore
        mark: Some((lobe!("gemini"), lobe!("gemini"), Some(0x31_86FF))),
        glyph: Some((lobe!("gemini"), Some(GEMINI_BLUE))),
        chip: None,
    },
    Brand {
        ids: &["cursor", "cursor-agent"],
        name: "Cursor", // i18n-ignore
        mark: Some((own!("cursor"), own!("cursor"), None)),
        glyph: Some((lobe!("cursor"), None)),
        chip: None,
    },
    Brand {
        ids: &["copilot", "githubcopilot", "github-copilot"],
        name: "Copilot", // i18n-ignore
        mark: Some((own!("copilot"), own!("copilot"), None)),
        glyph: Some((own!("copilot"), None)),
        chip: None,
    },
    Brand {
        ids: &["lmstudio"],
        name: "LM Studio", // i18n-ignore
        mark: Some((own!("lmstudio"), own!("lmstudio"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["xai"],
        name: "xAI", // i18n-ignore
        mark: Some((lobe!("xai"), lobe!("xai"), None)),
        glyph: Some((lobe!("xai"), None)),
        chip: None,
    },
    Brand {
        ids: &["deepseek"],
        name: "DeepSeek", // i18n-ignore
        mark: Some((lobe!("deepseek"), lobe!("deepseek"), Some(0x4D_6BFE))),
        glyph: Some((lobe!("deepseek"), Some(DEEPSEEK_BLUE))),
        chip: None,
    },
    Brand {
        ids: &["mistral"],
        name: "Mistral", // i18n-ignore
        mark: Some((lobe!("mistral"), lobe!("mistral"), Some(0xFA_520F))),
        glyph: Some((lobe!("mistral"), Some(MISTRAL_ORANGE))),
        chip: None,
    },
    Brand {
        ids: &["qwen", "alibaba"],
        name: "Qwen", // i18n-ignore
        mark: Some((lobe!("qwen"), lobe!("qwen"), Some(0x61_5CED))),
        glyph: Some((lobe!("qwen"), Some(QWEN_PURPLE))),
        chip: None,
    },
    Brand {
        ids: &["moonshot"],
        name: "Moonshot", // i18n-ignore
        mark: Some((lobe!("moonshot"), lobe!("moonshot"), None)),
        glyph: Some((lobe!("moonshot"), None)),
        chip: None,
    },
    Brand {
        ids: &["groq"],
        name: "Groq", // i18n-ignore
        mark: Some((lobe!("groq"), lobe!("groq"), None)),
        glyph: Some((lobe!("groq"), None)),
        chip: None,
    },
    Brand {
        ids: &["together", "togetherai"],
        name: "Together", // i18n-ignore
        mark: Some((lobe!("together"), lobe!("together"), None)),
        glyph: Some((lobe!("together"), None)),
        chip: None,
    },
    Brand {
        ids: &["fireworks"],
        name: "Fireworks", // i18n-ignore
        mark: Some((lobe!("fireworks"), lobe!("fireworks"), None)),
        glyph: Some((lobe!("fireworks"), None)),
        chip: None,
    },
    Brand {
        ids: &["perplexity"],
        name: "Perplexity", // i18n-ignore
        mark: Some((lobe!("perplexity"), lobe!("perplexity"), None)),
        glyph: Some((lobe!("perplexity"), None)),
        chip: None,
    },
    Brand {
        ids: &["zhipu", "glm", "zai"],
        name: "Zhipu", // i18n-ignore
        mark: Some((lobe!("zhipu"), lobe!("zhipu"), None)),
        glyph: Some((lobe!("zhipu"), None)),
        chip: None,
    },
    Brand {
        ids: &["minimax"],
        name: "MiniMax", // i18n-ignore
        mark: Some((lobe!("minimax"), lobe!("minimax"), None)),
        glyph: Some((lobe!("minimax"), None)),
        chip: None,
    },
    Brand {
        ids: &["kimi"],
        name: "Kimi", // i18n-ignore
        mark: Some((lobe!("kimi"), lobe!("kimi"), None)),
        glyph: Some((lobe!("kimi"), None)),
        chip: None,
    },
    Brand {
        ids: &["qwen-code"],
        name: "Qwen Code", // i18n-ignore
        mark: Some((lobe!("qwen"), lobe!("qwen"), Some(0x61_5CED))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["mistral-vibe"],
        name: "Mistral Vibe", // i18n-ignore
        mark: Some((lobe!("mistral"), lobe!("mistral"), Some(0xFA_520F))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["minimax-code"],
        name: "MiniMax Code", // i18n-ignore
        mark: Some((lobe!("minimax"), lobe!("minimax"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["grok"],
        name: "Grok", // i18n-ignore
        mark: Some((lobe!("grok"), lobe!("grok"), None)),
        glyph: Some((lobe!("grok"), None)),
        chip: None,
    },
    Brand {
        ids: &["dsh"],
        name: "DSH", // i18n-ignore
        mark: Some((lobe!("deepseek"), lobe!("deepseek"), Some(0x4D_6BFE))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["opencode", "opencode2"],
        name: "OpenCode", // i18n-ignore
        mark: Some((own!("opencode"), own!("opencode"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["goose"],
        name: "Goose", // i18n-ignore
        mark: Some((own!("goose"), own!("goose"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["amp"],
        name: "Amp", // i18n-ignore
        mark: Some((own!("amp-light"), own!("amp-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["codebuddy"],
        name: "CodeBuddy", // i18n-ignore
        mark: Some((own!("codebuddy"), own!("codebuddy"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["trae"],
        name: "Trae", // i18n-ignore
        mark: Some((own!("trae"), own!("trae"), Some(0x32_F08C))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["mimo-code"],
        name: "MiMo Code", // i18n-ignore
        mark: Some((own!("xiaomi"), own!("xiaomi"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["pi"],
        name: "Pi", // i18n-ignore
        mark: Some((own!("pi"), own!("pi"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["qoder"],
        name: "Qoder", // i18n-ignore
        mark: Some((own!("qoder"), own!("qoder"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["qoder-cn"],
        name: "Qoder CN", // i18n-ignore
        mark: Some((own!("qoder-cn"), own!("qoder-cn"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["antigravity"],
        name: "Antigravity", // i18n-ignore
        mark: Some((own!("antigravity"), own!("antigravity"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["kilo"],
        name: "Kilo", // i18n-ignore
        mark: Some((own!("kilo"), own!("kilo"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["kiro"],
        name: "Kiro", // i18n-ignore
        mark: Some((own!("kiro"), own!("kiro"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["cline"],
        name: "Cline", // i18n-ignore
        mark: Some((own!("cline"), own!("cline"), None)),
        glyph: None,
        chip: Some(Theme::Dark),
    },
    Brand {
        ids: &["command-code"],
        name: "Command Code", // i18n-ignore
        mark: Some((own!("commandcode"), own!("commandcode"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["hermes"],
        name: "Hermes", // i18n-ignore
        mark: Some((own!("hermesagent"), own!("hermesagent"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["openclaw"],
        name: "OpenClaw", // i18n-ignore
        mark: Some((own!("openclaw"), own!("openclaw"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["muse"],
        name: "Muse", // i18n-ignore
        mark: Some((own!("meta"), own!("meta"), Some(0x04_67DF))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["zcode"],
        name: "ZCode", // i18n-ignore
        mark: Some((own!("zai"), own!("zai"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["devin"],
        name: "Devin", // i18n-ignore
        mark: Some((own!("devin"), own!("devin"), None)),
        glyph: None,
        chip: Some(Theme::Dark),
    },
    Brand {
        ids: &["aider"],
        name: "Aider", // i18n-ignore
        mark: Some((own!("aider"), own!("aider"), None)),
        glyph: None,
        chip: Some(Theme::Dark),
    },
    Brand {
        ids: &["continue"],
        name: "Continue", // i18n-ignore
        mark: Some((own!("continue"), own!("continue"), None)),
        glyph: None,
        chip: Some(Theme::Light),
    },
    Brand {
        ids: &["jcode"],
        name: "jcode", // i18n-ignore
        mark: Some((own!("jcode-light"), own!("jcode-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["aug"],
        name: "Augment", // i18n-ignore
        mark: Some((own!("aug"), own!("aug"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["droid"],
        name: "Droid", // i18n-ignore
        mark: Some((own!("droid"), own!("droid"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["openclaude"],
        name: "OpenClaude", // i18n-ignore
        mark: Some((own!("openclaude"), own!("openclaude"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["ante"],
        name: "Ante", // i18n-ignore
        mark: Some((own!("ante"), own!("ante"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["omp"],
        name: "OMP", // i18n-ignore
        mark: Some((own!("omp"), own!("omp"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["reasonix"],
        name: "Reasonix", // i18n-ignore
        mark: Some((own!("reasonix"), own!("reasonix"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["rovo"],
        name: "Rovo", // i18n-ignore
        mark: Some((own!("rovo-light"), own!("rovo-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["vercel"],
        name: "Vercel", // i18n-ignore
        mark: Some((own!("vercel"), own!("vercel"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["sentry"],
        name: "Sentry", // i18n-ignore
        mark: Some((own!("sentry"), own!("sentry"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["datadog"],
        name: "Datadog", // i18n-ignore
        mark: Some((own!("datadog"), own!("datadog"), Some(0x63_2CA6))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["posthog"],
        name: "PostHog", // i18n-ignore
        mark: Some((own!("posthog"), own!("posthog"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["cloudflare"],
        name: "Cloudflare", // i18n-ignore
        mark: Some((own!("cloudflare"), own!("cloudflare"), Some(0xF3_8020))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["supabase"],
        name: "Supabase", // i18n-ignore
        mark: Some((own!("supabase"), own!("supabase"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["neon"],
        name: "Neon", // i18n-ignore
        mark: Some((own!("neon"), own!("neon"), Some(0x34_D59A))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["netlify"],
        name: "Netlify", // i18n-ignore
        mark: Some((own!("netlify-light"), own!("netlify-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["notion"],
        name: "Notion", // i18n-ignore
        mark: Some((own!("notion"), own!("notion"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["stripe"],
        name: "Stripe", // i18n-ignore
        mark: Some((own!("stripe"), own!("stripe"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["clickup"],
        name: "ClickUp", // i18n-ignore
        mark: Some((own!("clickup"), own!("clickup"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["airtable"],
        name: "Airtable", // i18n-ignore
        mark: Some((own!("airtable"), own!("airtable"), Some(0x18_BFFF))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["todoist"],
        name: "Todoist", // i18n-ignore
        mark: Some((own!("todoist"), own!("todoist"), Some(0xE4_4332))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["zapier"],
        name: "Zapier", // i18n-ignore
        mark: Some((own!("zapier"), own!("zapier"), Some(0xFF_4F00))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["intercom"],
        name: "Intercom", // i18n-ignore
        mark: Some((own!("intercom"), own!("intercom"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["telegram"],
        name: "Telegram", // i18n-ignore
        mark: Some((own!("telegram"), own!("telegram"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["discord"],
        name: "Discord", // i18n-ignore
        mark: Some((own!("discord"), own!("discord"), Some(0x58_65F2))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["imessage"],
        name: "iMessage", // i18n-ignore
        mark: Some((own!("imessage"), own!("imessage"), Some(0x34_DA50))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["atlassian"],
        name: "Atlassian", // i18n-ignore
        mark: Some((own!("atlassian-light"), own!("atlassian-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["sublime"],
        name: "Sublime Text", // i18n-ignore
        mark: Some((own!("sublimetext"), own!("sublimetext"), Some(0xFF_9800))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["idea"],
        name: "IntelliJ IDEA", // i18n-ignore
        mark: Some((own!("idea"), own!("idea"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["iterm"],
        name: "iTerm", // i18n-ignore
        mark: Some((own!("iterm2"), own!("iterm2"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["zed"],
        name: "Zed", // i18n-ignore
        mark: Some((
            own!("zedindustries"),
            own!("zedindustries"),
            Some(0x08_4CCF),
        )),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["slack"],
        name: "Slack", // i18n-ignore
        mark: Some((own!("slack"), own!("slack"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["vscode"],
        name: "VS Code", // i18n-ignore
        mark: Some((own!("vscode"), own!("vscode"), Some(0x00_7ACC))),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["context7"],
        name: "Context7", // i18n-ignore
        mark: Some((own!("context7-light"), own!("context7-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["granola"],
        name: "Granola", // i18n-ignore
        mark: Some((own!("granola-light"), own!("granola-light"), None)),
        glyph: None,
        chip: Some(Theme::Dark),
    },
    Brand {
        ids: &["finder"],
        name: "Finder", // i18n-ignore
        mark: Some((own!("finder"), own!("finder"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["jira"],
        name: "Jira", // i18n-ignore
        mark: Some((own!("jira-light"), own!("jira-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["bitbucket"],
        name: "Bitbucket", // i18n-ignore
        mark: Some((own!("bitbucket-light"), own!("bitbucket-dark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["lark"],
        name: "Lark", // i18n-ignore
        mark: Some((own!("lark"), own!("lark"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["feishu"],
        name: "Feishu", // i18n-ignore
        mark: Some((own!("feishu"), own!("feishu"), None)),
        glyph: None,
        chip: None,
    },
    Brand {
        ids: &["opengateway"],
        name: "OpenGateway", // i18n-ignore
        mark: Some((own!("opengateway"), own!("opengateway"), None)),
        glyph: Some((own!("opengateway"), None)),
        chip: None,
    },
    // Agents with no bundled mark.
    Brand::named(&["autohand"], "Autohand"), // i18n-ignore
    Brand::named(&["prime-agent"], "Prime Agent"), // i18n-ignore
    Brand::named(&["crush"], "Crush"),       // i18n-ignore
    Brand::named(&["freebuff"], "Freebuff"), // i18n-ignore
    Brand::named(&["codebuff"], "Codebuff"), // i18n-ignore
    // Models of a local server: named, with no mark of its own.
    Brand {
        ids: &["local"],
        name: "Ollama", // i18n-ignore
        mark: None,
        glyph: None,
        chip: None,
    },
];
