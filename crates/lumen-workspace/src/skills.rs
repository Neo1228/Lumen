//! Discovery of skills and custom commands under `.claude`, `.agents` and `.lumen` (user and
//! workspace): entry types, frontmatter, scanning, prompt filtering and new-file templates.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::content_pins;

/// Largest skills/commands file read for its metadata.
const SKILL_META_BYTES: u64 = 16 * 1024;
/// Most entries listed per scope.
const SKILL_LIMIT: usize = 128;
/// Longest description shown.
const DESCRIPTION_CHARS: usize = 240;
/// Roots scanned under home and the workspace.
const ROOTS: [&str; 3] = [".claude", ".agents", ".lumen"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkillKind {
    Skill,
    Command,
    /// A project instructions file (LUMEN.md, AGENTS.md, CLAUDE.md), sent with every turn.
    Instructions,
}

/// When an entry's text reaches the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoadMode {
    /// Its name and description are listed (skills) and the text is read when it is used.
    #[default]
    OnDemand,
    /// The whole text is part of every request.
    Always,
}

/// Cost, warnings and approval state of an entry's current contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ContentReview {
    pub load: LoadMode,
    /// Estimated tokens of the text.
    pub tokens: usize,
    /// Estimated tokens of its line in the skills list sent with every request.
    pub index_tokens: usize,
    /// Changed since it was approved: not used until reviewed.
    pub held: bool,
    /// Static check findings.
    pub warnings: usize,
}

impl SkillKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Skill => "Skill",
            Self::Command => "Command",
            Self::Instructions => "Instructions",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkillScope {
    User,
    Workspace,
    /// Contributed by an installed plugin.
    Plugin,
}

impl SkillScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Workspace => "Workspace",
            Self::Plugin => "Plugin",
        }
    }
}

/// Freshness of a skill entry relative to its install source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SkillFreshness {
    /// Found locally in a skills root; no install source to compare against.
    #[default]
    Local,
    UpToDate,
    UpdateAvailable,
}

impl SkillFreshness {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::UpToDate => "up_to_date",
            Self::UpdateAvailable => "update_available",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    pub kind: SkillKind,
    pub scope: SkillScope,
    /// Which root it came from: `.claude`, `.agents` or `.lumen`.
    pub source: &'static str,
    /// Absolute path of the skill or command file.
    pub path: PathBuf,
    /// Path shown in the list (tilde-shortened for user entries).
    pub display: String,
    pub enabled: bool,
    /// Whether this entry came from an install source and how fresh it is.
    pub freshness: SkillFreshness,
    /// Key of its approval in the content pins.
    pub pin_key: String,
    pub review: ContentReview,
}

pub fn split_frontmatter(text: &str) -> (String, String) {
    let Some((first, rest)) = text.split_once('\n') else {
        return (String::new(), text.to_owned());
    };
    if first.trim_end_matches('\r').trim() != "---" {
        return (String::new(), text.to_owned());
    }
    let mut meta = String::new();
    let mut body_start = 0usize;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']).trim() == "---" {
            body_start = offset;
            break;
        }
        meta.push_str(line);
    }
    if body_start == 0 {
        return (String::new(), text.to_owned());
    }
    let body = rest.get(body_start..).unwrap_or("").trim_start().to_owned();
    (meta, body)
}

pub fn frontmatter_value(meta: &str, key: &str) -> Option<String> {
    for line in meta.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value);
            return Some(value.to_owned());
        }
    }
    None
}

fn read_metadata(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(SKILL_META_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn clip_description(text: &str) -> String {
    let flat: String = text
        .lines()
        .find(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#') && trimmed != "---"
        })
        .unwrap_or("")
        .trim()
        .chars()
        .take(DESCRIPTION_CHARS)
        .collect();
    flat
}

fn entry_from_file(
    path: &Path,
    kind: SkillKind,
    name: String,
    scope: SkillScope,
    source: &'static str,
    display: String,
) -> Option<SkillEntry> {
    let text = read_metadata(path)?;
    let (front, body) = split_frontmatter(&text);
    let name = frontmatter_value(&front, "name")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(name);
    let description = frontmatter_value(&front, "description").unwrap_or_else(|| {
        body.lines()
            .find(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            })
            .unwrap_or("")
            .to_owned()
    });
    let argument_hint = frontmatter_value(&front, "argument-hint").unwrap_or_default();
    let pin_key = match (kind, path.parent()) {
        (SkillKind::Skill, Some(dir)) => content_pins::skill_key(dir),
        _ => content_pins::file_key(path),
    };
    Some(SkillEntry {
        name: name.trim().to_owned(),
        description: clip_description(&description),
        argument_hint: argument_hint.trim().to_owned(),
        kind,
        scope,
        source,
        path: path.to_path_buf(),
        display,
        enabled: true,
        freshness: SkillFreshness::Local,
        pin_key,
        review: ContentReview::default(),
    })
}

pub fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    children
}

fn collect_commands(
    dir: &Path,
    prefix: &str,
    depth: usize,
    scope: SkillScope,
    source: &'static str,
    home: Option<&Path>,
    out: &mut Vec<SkillEntry>,
) {
    if depth > 2 || out.len() >= SKILL_LIMIT {
        return;
    }
    for child in sorted_children(dir) {
        if out.len() >= SKILL_LIMIT {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(file_name) = child.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            if file_name.starts_with('.') {
                continue;
            }
            let nested = format!("{prefix}{file_name}:");
            collect_commands(&child, &nested, depth + 1, scope, source, home, out);
            continue;
        }
        if !meta.is_file() || !file_name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let stem = file_name.trim_end_matches(".md").trim_end_matches(".MD");
        if stem.is_empty() {
            continue;
        }
        let name = format!("{prefix}{stem}").to_ascii_lowercase();
        let display = lumen_common::paths::tilde_display(&child, home);
        if let Some(entry) =
            entry_from_file(&child, SkillKind::Command, name, scope, source, display)
        {
            out.push(entry);
        }
    }
}

fn scan_root(
    base: &Path,
    root_name: &'static str,
    scope: SkillScope,
    home: Option<&Path>,
    out: &mut Vec<SkillEntry>,
) {
    let root = base.join(root_name);
    let Ok(meta) = fs::symlink_metadata(&root) else {
        return;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return;
    }
    let skills = root.join("skills");
    if let Ok(meta) = fs::symlink_metadata(&skills)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
    {
        for dir in sorted_children(&skills) {
            if out.len() >= SKILL_LIMIT {
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&dir) else {
                continue;
            };
            if !meta.is_dir() || meta.file_type().is_symlink() {
                continue;
            }
            let Some(dir_name) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let skill_file = dir.join("SKILL.md");
            let display = lumen_common::paths::tilde_display(&skill_file, home);
            if let Some(entry) = entry_from_file(
                &skill_file,
                SkillKind::Skill,
                dir_name.to_owned(),
                scope,
                root_name,
                display,
            ) {
                out.push(entry);
            }
        }
    }
    let commands = root.join("commands");
    if let Ok(meta) = fs::symlink_metadata(&commands)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
    {
        collect_commands(&commands, "", 0, scope, root_name, home, out);
    }
}

pub fn scan_all(cwd: &Path, home: Option<&Path>) -> Vec<SkillEntry> {
    let mut out: Vec<SkillEntry> = Vec::new();
    if let Some(home) = home {
        for root in ROOTS {
            scan_root(home, root, SkillScope::User, Some(home), &mut out);
        }
    }
    let mut workspace: Vec<SkillEntry> = Vec::new();
    for root in ROOTS {
        scan_root(cwd, root, SkillScope::Workspace, home, &mut workspace);
    }
    // Workspace entries shadow user entries of the same kind and name.
    for entry in workspace {
        out.retain(|existing| !(existing.kind == entry.kind && existing.name == entry.name));
        out.push(entry);
    }
    out.sort_by(|a, b| {
        a.kind
            .label()
            .cmp(b.kind.label())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.scope.label().cmp(b.scope.label()))
    });
    out
}

/// Remove disabled skills from the generated system prompt's skills index lines.
pub fn filter_disabled_skills(prompt: String, cwd: &Path, disabled: &[String]) -> String {
    if disabled.is_empty() || !prompt.contains("Available skills") {
        return prompt;
    }
    // Compared as paths: disabled entries are native spellings, index lines use `/`.
    let set: HashSet<&Path> = disabled.iter().map(Path::new).collect();
    let mut out = String::with_capacity(prompt.len());
    let mut first = true;
    for line in prompt.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let keep = match trimmed
            .rsplit_once('[')
            .and_then(|(_, tail)| tail.strip_suffix(']'))
        {
            Some(rel) if rel.ends_with(".md") => {
                !set.contains(cwd.join(rel).as_path()) && !set.contains(Path::new(rel))
            }
            _ => true,
        };
        if keep {
            if !first {
                out.push('\n');
            }
            out.push_str(trimmed);
            first = false;
        }
    }
    out
}

/// Template for a new skill file.
pub fn skill_template(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Describe when the agent should use this skill.\n---\n\n# {name}\n\nExplain the workflow the agent should follow, step by step.\n"
    )
}

/// Template for a new command file.
pub fn command_template(name: &str) -> String {
    format!(
        "---\ndescription: Describe what this command does.\nargument-hint: <arguments>\n---\n\nPrompt for /{name}. Use $ARGUMENTS for the arguments.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_scan_user_and_workspace_with_workspace_shadowing() {
        let home = lumen_common::testutil::TestDir::with_prefix("lumen-home", "skills-home");
        let ws = lumen_common::testutil::TestDir::with_prefix("lumen-ws", "skills-ws");
        let user_skill = home.join(".claude/skills/alpha/SKILL.md");
        fs::create_dir_all(user_skill.parent().unwrap_or(home.as_ref())).ok();
        fs::write(
            &user_skill,
            "---\nname: alpha\ndescription: User alpha\n---\nBody\n",
        )
        .ok();
        let ws_cmd = ws.join(".lumen/commands/review.md");
        fs::create_dir_all(ws_cmd.parent().unwrap_or(ws.as_ref())).ok();
        fs::write(
            &ws_cmd,
            "---\ndescription: Review changes\nargument-hint: <path>\n---\nReview $ARGUMENTS\n",
        )
        .ok();
        let ws_skill = ws.join(".agents/skills/alpha/SKILL.md");
        fs::create_dir_all(ws_skill.parent().unwrap_or(ws.as_ref())).ok();
        fs::write(
            &ws_skill,
            "---\nname: alpha\ndescription: Workspace alpha\n---\nBody\n",
        )
        .ok();
        let entries = scan_all(&ws, Some(&home));
        let alphas: Vec<&SkillEntry> = entries.iter().filter(|e| e.name == "alpha").collect();
        assert_eq!(alphas.len(), 1, "workspace shadows user");
        assert_eq!(alphas[0].scope, SkillScope::Workspace);
        assert_eq!(alphas[0].description, "Workspace alpha");
        let command = entries
            .iter()
            .find(|e| e.kind == SkillKind::Command)
            .expect("command entry");
        assert_eq!(command.name, "review");
        assert_eq!(command.source, ".lumen");
        assert_eq!(command.argument_hint, "<path>");
    }

    #[test]
    fn filter_disabled_skills_drops_matching_index_lines() {
        let prompt = "System.\nAvailable skills:\n- alpha: One [.claude/skills/alpha/SKILL.md]\n- beta: Two [.agents/skills/beta/SKILL.md]";
        let cwd = Path::new("/work");
        let disabled = vec!["/work/.claude/skills/alpha/SKILL.md".to_owned()];
        let filtered = filter_disabled_skills(prompt.to_owned(), cwd, &disabled);
        assert!(!filtered.contains("alpha"));
        assert!(filtered.contains("beta"));
        assert!(filtered.starts_with("System.\nAvailable skills:"));
        let unchanged = filter_disabled_skills(prompt.to_owned(), cwd, &[]);
        assert_eq!(unchanged, prompt);
    }
}
