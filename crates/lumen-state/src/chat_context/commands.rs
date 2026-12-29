use super::*;

// ---- skills and custom slash commands ----

/// Most commands/skills read from one workspace.
pub(super) const MAX_CUSTOM_COMMANDS: usize = 64;

pub(super) const MAX_SKILLS: usize = 64;

/// Bytes read from one command/skill file.
pub(super) const AGENT_FILE_BYTE_CAP: u64 = 64 * 1024;

/// Characters of a command body sent as the prompt.
pub(super) const COMMAND_BODY_CHAR_CAP: usize = 32_000;

/// Characters of a skill description shown in the system prompt.
pub(super) const SKILL_DESCRIPTION_CHAR_CAP: usize = 240;

/// Bytes read from a SKILL.md for its front matter (the rest is read by the model when needed).
pub(super) const SKILL_METADATA_BYTE_CAP: u64 = 4 * 1024;

/// Total size of the skills index appended to the system prompt.
pub(super) const SKILLS_INDEX_CHAR_CAP: usize = 4_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomCommand {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) argument_hint: String,
    pub(crate) body: String,
    /// The command file.
    pub(crate) path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AgentSkill {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) path: String,
}

/// Read a bounded regular file that resolves inside `base`. Links and escapes are ignored: these
/// files become prompt instructions, so a symlink must not pull in arbitrary host files.
pub(super) fn read_agent_file_limited(base: &Path, path: &Path, limit: u64) -> Option<String> {
    if !fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let inside = lumen_common::paths::canonicalize(path)
        .ok()
        .zip(lumen_common::paths::canonicalize(base).ok())
        .is_some_and(|(file, base)| file.starts_with(base));
    if !inside {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(super) fn read_agent_file(base: &Path, path: &Path) -> Option<String> {
    read_agent_file_limited(base, path, AGENT_FILE_BYTE_CAP)
}

/// Split YAML front matter (`---` ... `---`) from the markdown body. Only flat `key: value`
/// pairs are read; other front matter is left alone.
pub(super) fn split_frontmatter(text: &str) -> (String, String) {
    let (first, rest) = match text.split_once('\n') {
        Some(pair) => pair,
        None => return (String::new(), text.to_owned()),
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

pub(super) fn frontmatter_value(meta: &str, key: &str) -> Option<String> {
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

pub(super) fn collect_command_files(
    base: &Path,
    dir: &Path,
    prefix: &str,
    depth: usize,
    commands: &mut Vec<CustomCommand>,
    seen: &mut HashSet<String>,
) {
    if depth > 2 || commands.len() >= MAX_CUSTOM_COMMANDS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if commands.len() >= MAX_CUSTOM_COMMANDS {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            if name.starts_with('.') {
                continue;
            }
            let nested = format!("{prefix}{name}:");
            collect_command_files(base, &child, &nested, depth + 1, commands, seen);
            continue;
        }
        if !meta.is_file() || !name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let stem = name.trim_end_matches(".md").trim_end_matches(".MD");
        if stem.is_empty() {
            continue;
        }
        let command_name = format!("{prefix}{stem}").to_ascii_lowercase();
        if !seen.insert(command_name.clone()) {
            continue;
        }
        let Some(text) = read_agent_file(base, &child) else {
            continue;
        };
        let (front, body) = split_frontmatter(&text);
        let body = truncate_output(body.trim(), COMMAND_BODY_CHAR_CAP);
        let description = frontmatter_value(&front, "description").unwrap_or_default();
        let argument_hint = frontmatter_value(&front, "argument-hint").unwrap_or_default();
        commands.push(CustomCommand {
            name: command_name,
            description,
            argument_hint,
            body,
            path: child,
        });
    }
}

/// Slash commands defined in `.claude/commands` (and `.agents/commands`) of the workspace and of
/// the user's home, one markdown file per command; subdirectories namespace commands as
/// `dir:name`. A workspace command shadows a personal one of the same name.
pub(crate) fn load_custom_commands(cwd: &Path) -> Vec<CustomCommand> {
    // Test builds stay independent of this machine's home.
    let home = (!cfg!(any(test, feature = "test-support")))
        .then(lumen_core::proc::home_dir)
        .flatten();
    load_commands_from(cwd, home.as_deref())
}

pub(super) fn load_commands_from(cwd: &Path, home: Option<&Path>) -> Vec<CustomCommand> {
    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    let roots = std::iter::once(cwd).chain(home);
    for dir in roots.flat_map(|root| {
        [".claude/commands", ".agents/commands"].map(|relative| root.join(relative))
    }) {
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        collect_command_files(&dir, &dir, "", 0, &mut commands, &mut seen);
    }
    commands
}

pub(super) fn expand_placeholders(body: &str, args: &str, words: &[String]) -> (String, bool) {
    let mut out = String::with_capacity(body.len());
    let mut used = false;
    let mut at = 0usize;
    while let Some(offset) = body[at..].find('$') {
        let start = at + offset;
        out.push_str(&body[at..start]);
        let rest = &body[start + 1..];
        if let Some(after) = rest.strip_prefix("ARGUMENTS") {
            out.push_str(args);
            used = true;
            at = body.len() - after.len();
            continue;
        }
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            out.push('$');
            at = start + 1;
            continue;
        }
        let index = digits.parse::<usize>().unwrap_or(0);
        if let Some(word) = index.checked_sub(1).and_then(|index| words.get(index)) {
            out.push_str(word);
        }
        used = true;
        at = start + 1 + digits.len();
    }
    out.push_str(&body[at..]);
    (out, used)
}

/// Expand a custom slash command (`/name rest`) into the prompt to send. `None` when no command
/// file matches; `Some(Err(..))` for an unusable command line.
pub(crate) fn expand_custom_command(
    cwd: &Path,
    command: &str,
    args: &str,
) -> Option<Result<String, String>> {
    let name = command.trim().trim_start_matches('/').to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let loaded = load_custom_commands(cwd);
    let found = loaded.iter().find(|entry| entry.name == name)?;
    if found.body.trim().is_empty() {
        return Some(Err(lumen_i18n::tr_with(
            "korean.msg.command_is_empty",
            &[("name", &name)],
        )));
    }
    let trimmed_args = args.trim();
    let words = if trimmed_args.is_empty() {
        Vec::new()
    } else {
        match crate::slash::words::split_words(trimmed_args) {
            Ok(words) => words,
            Err(err) => return Some(Err(format!("/{name}: {err}"))),
        }
    };
    let (mut prompt, used) = expand_placeholders(&found.body, trimmed_args, &words);
    if !used && !trimmed_args.is_empty() {
        prompt.push_str("\n\nArguments: ");
        prompt.push_str(trimmed_args);
    }
    Some(Ok(prompt))
}

/// Skills are `SKILL.md` files under `.claude/skills`, `.agents/skills` and `.lumen/skills`
/// (where installs go); only the name and description are injected, and the model reads the body
/// with `read_file` when a task matches.
pub(super) fn load_skills(cwd: &Path) -> Vec<AgentSkill> {
    let mut skills: Vec<AgentSkill> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for relative in [".claude/skills", ".agents/skills", ".lumen/skills"] {
        let base = cwd.join(relative);
        let Ok(meta) = fs::symlink_metadata(&base) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        dirs.sort();
        for dir in dirs {
            if skills.len() >= MAX_SKILLS {
                break;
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
            let Some(text) = read_agent_file_limited(&base, &skill_file, SKILL_METADATA_BYTE_CAP)
            else {
                continue;
            };
            let (front, body) = split_frontmatter(&text);
            let name = frontmatter_value(&front, "name")
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| dir_name.to_string());
            let key = name.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let description = frontmatter_value(&front, "description").unwrap_or_else(|| {
                body.lines()
                    .find(|line| {
                        let trimmed = line.trim();
                        !trimmed.is_empty() && !trimmed.starts_with('#')
                    })
                    .unwrap_or("")
                    .to_owned()
            });
            let description: String = description
                .replace('\n', " ")
                .chars()
                .take(SKILL_DESCRIPTION_CHAR_CAP)
                .collect();
            let path = format!("{relative}/{dir_name}/SKILL.md");
            skills.push(AgentSkill {
                name,
                description: description.trim().to_owned(),
                path,
            });
        }
    }
    skills
}

/// A skill a plugin contributes; the file is read like a workspace skill and may live outside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PluginSkill {
    pub(crate) plugin: String,
    pub(crate) name: String,
    pub(crate) description: String,
    /// Absolute path of the skill file, already confined to the plugin folder.
    pub(crate) path: PathBuf,
}

pub(super) type SkillSets = std::collections::BTreeMap<String, Vec<PluginSkill>>;

/// Skills per holder (one application state), so two states never replace each other's set.
pub(super) static PLUGIN_SKILLS: std::sync::Mutex<SkillSets> =
    std::sync::Mutex::new(SkillSets::new());

/// Replace the skills `holder`'s active plugins contribute. Returns true when the set changed.
pub(crate) fn set_plugin_skills(holder: &str, skills: Vec<PluginSkill>) -> bool {
    let mut guard = PLUGIN_SKILLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard
        .get(holder)
        .map_or(skills.is_empty(), |old| *old == skills)
    {
        return false;
    }
    if skills.is_empty() {
        guard.remove(holder);
    } else {
        guard.insert(holder.to_owned(), skills);
    }
    true
}

pub(super) fn plugin_skills() -> Vec<PluginSkill> {
    PLUGIN_SKILLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .values()
        .flatten()
        .cloned()
        .collect()
}

/// The plugin skills as list entries for the Skills page.
pub(crate) fn plugin_skill_entries() -> Vec<lumen_workspace::skills::SkillEntry> {
    plugin_skills()
        .into_iter()
        .map(|skill| lumen_workspace::skills::SkillEntry {
            display: format!("{}: {}", skill.plugin, skill.path.display()),
            pin_key: content_pins::plugin_key(&skill.plugin, &skill.name),
            name: skill.name,
            description: skill.description,
            argument_hint: String::new(),
            kind: lumen_workspace::skills::SkillKind::Skill,
            scope: lumen_workspace::skills::SkillScope::Plugin,
            source: "plugin",
            path: skill.path,
            enabled: true,
            freshness: lumen_workspace::skills::SkillFreshness::Local,
            review: lumen_workspace::skills::ContentReview::default(),
        })
        .collect()
}

/// The text of the skills index line of each skill, for its always-loaded cost.
pub(crate) fn skill_index_line(name: &str, description: &str, path: &str) -> String {
    let description: String = description
        .chars()
        .take(SKILL_DESCRIPTION_CHAR_CAP)
        .collect();
    let mut line = format!("- {name}");
    if !description.is_empty() {
        line.push_str(": ");
        line.push_str(&description);
    }
    line.push_str(" [");
    line.push_str(path);
    line.push(']');
    line
}

/// Whether the skills index of a turn names the skill file at `path`.
pub(crate) fn in_skills_index(cwd: &Path, path: &Path) -> bool {
    load_skills(cwd)
        .iter()
        .any(|skill| cwd.join(&skill.path) == path)
        || plugin_skills().iter().any(|skill| skill.path == path)
}

pub(super) type PinItem = (String, Snapshot, PathBuf);

/// The skills the index can name, each with what pins it. A skill that cannot be read, or whose
/// bytes do not fit in `budget`, is left out.
pub(super) fn index_candidates(cwd: &Path, mut budget: u64) -> (Vec<AgentSkill>, Vec<PinItem>) {
    let mut skills = Vec::new();
    let mut items = Vec::new();
    for skill in load_skills(cwd) {
        let file = cwd.join(&skill.path);
        let Some(dir) = file.parent() else { continue };
        let Some(listing) = Listing::of(dir) else {
            continue;
        };
        let Some(left) = budget.checked_sub(listing.cost()) else {
            continue;
        };
        budget = left;
        items.push((
            content_pins::skill_key(dir),
            listing.snapshot(),
            dir.to_path_buf(),
        ));
        skills.push(skill);
    }
    for plugin in plugin_skills() {
        if skills.len() >= MAX_SKILLS {
            break;
        }
        if skills
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&plugin.name))
        {
            continue;
        }
        let size = fs::symlink_metadata(&plugin.path).map_or(0, |meta| meta.len());
        let Some(left) = budget.checked_sub(size) else {
            continue;
        };
        budget = left;
        let Some(snapshot) = Snapshot::of_file(&plugin.path) else {
            continue;
        };
        items.push((
            content_pins::plugin_key(&plugin.plugin, &plugin.name),
            snapshot,
            plugin.path.clone(),
        ));
        skills.push(AgentSkill {
            name: plugin.name,
            description: plugin
                .description
                .chars()
                .take(SKILL_DESCRIPTION_CHAR_CAP)
                .collect(),
            path: plugin.path.to_string_lossy().into_owned(),
        });
    }
    (skills, items)
}

/// About what the skills index of a turn in `cwd` will hold, without checking any pin.
pub(crate) fn skills_index_estimate(cwd: &Path) -> String {
    let mut out = String::new();
    let (skills, plugins) = (load_skills(cwd), plugin_skills());
    let listed = skills
        .iter()
        .map(|skill| skill_index_line(&skill.name, &skill.description, &skill.path))
        .chain(plugins.iter().map(|skill| {
            let path = skill.path.to_string_lossy();
            skill_index_line(&skill.name, &skill.description, &path)
        }));
    for line in listed.take(MAX_SKILLS) {
        if out.len() >= SKILLS_INDEX_CHAR_CAP {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

pub(super) fn skills_index(cwd: &Path, pins: &ContentPins) -> Option<String> {
    let (candidates, items) = index_candidates(cwd, u64::MAX);
    // A skill that changed since it was approved is not offered.
    let skills: Vec<AgentSkill> = candidates
        .into_iter()
        .zip(pins.check_all(&items))
        .filter(|(_, verdict)| !verdict.held())
        .map(|(skill, _)| skill)
        .collect();
    if skills.is_empty() {
        return None;
    }
    let mut out = String::from(
        "Available skills (when a task matches one, read its SKILL.md with read_file and follow it):",
    );
    for skill in skills {
        if out.len() >= SKILLS_INDEX_CHAR_CAP {
            out.push_str("\n- … more skills not listed");
            break;
        }
        out.push('\n');
        out.push_str(&skill_index_line(
            &skill.name,
            &skill.description,
            &skill.path,
        ));
    }
    Some(out)
}
