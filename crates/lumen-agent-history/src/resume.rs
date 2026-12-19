//! Resume commands and launch recipes for external agent sessions.

use crate::model::{SessionMeta, Source};

/// Program and arguments that resume a session in a terminal tab, plus environment overrides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeRecipe {
    pub program: String,
    pub args: Vec<String>,
    /// Extra environment variables (for instance an isolated config home).
    pub env: Vec<(String, String)>,
    /// Working directory to launch in, when the session recorded one that still exists.
    pub cwd: Option<String>,
}

impl ResumeRecipe {
    /// Shell-quoted command line for "Copy resume command". Quotes every token that needs it.
    pub fn display_command(&self) -> String {
        let mut parts = vec![quote_token(&self.program)];
        parts.extend(self.args.iter().map(|arg| quote_token(arg)));
        parts.join(" ")
    }
}

fn quote_token(token: &str) -> String {
    let plain = !token.is_empty()
        && token.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':' | '=' | '@')
        });
    if plain {
        token.to_owned()
    } else {
        format!("'{}'", token.replace('\'', "'\\''"))
    }
}

/// Build the resume recipe for a session using the CLI's documented resume spelling.
pub fn resume_recipe(meta: &SessionMeta) -> ResumeRecipe {
    let id = meta.id.as_str();
    let (program, args) = match meta.source {
        Source::Claude => (
            "claude".to_owned(),
            vec!["--resume".to_owned(), id.to_owned()],
        ),
        Source::Codex => ("codex".to_owned(), vec!["resume".to_owned(), id.to_owned()]),
        Source::OpenCode => (
            "opencode".to_owned(),
            vec!["--session".to_owned(), id.to_owned()],
        ),
        Source::Gemini => (
            "gemini".to_owned(),
            vec!["--resume".to_owned(), id.to_owned()],
        ),
        Source::Copilot => ("copilot".to_owned(), vec![format!("--resume={id}")]),
        Source::Cursor => (
            "cursor-agent".to_owned(),
            vec!["--resume".to_owned(), id.to_owned()],
        ),
    };
    let cwd = meta
        .cwd
        .as_ref()
        .filter(|path| path.is_dir())
        .map(|path| path.to_string_lossy().into_owned());
    ResumeRecipe {
        program,
        args,
        env: Vec::new(),
        cwd,
    }
}

/// Fork arguments when the CLI supports resuming into a copy (used by "Resume in New Chat").
pub fn fork_recipe(meta: &SessionMeta) -> Option<ResumeRecipe> {
    let id = meta.id.as_str();
    let mut recipe = resume_recipe(meta);
    match meta.source {
        Source::Claude => recipe.args.push("--fork-session".to_owned()),
        Source::Codex => {
            recipe.program = "codex".to_owned();
            recipe.args = vec!["fork".to_owned(), id.to_owned()];
        }
        _ => return None,
    }
    Some(recipe)
}
