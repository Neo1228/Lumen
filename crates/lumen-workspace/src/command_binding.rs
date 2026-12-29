//! What a remembered "allow" of a shell command is bound to, besides its exact text: the workspace
//! scripts it runs (by content), the variables Lumen adds for the folder and the network
//! destinations it reaches. Any change asks the user again.
//!
//! The reading of the command is deliberately cautious: what cannot be pinned down (a glob where
//! a script belongs, `cd` to nowhere) makes the command not rememberable. Scripts that a bound
//! script calls in turn are not followed.

use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Largest script that is hashed; a command running a larger one is asked about every time.
const MAX_SCRIPT_BYTES: u64 = 16 * 1024 * 1024;
/// `sh -c "sh -c ..."` levels that are followed.
const MAX_NESTING: usize = 3;
/// The hash of a named script that does not exist.
const MISSING: &str = "missing";

const INTERPRETERS: [&str; 16] = [
    "sh", "bash", "zsh", "dash", "fish", "python", "python3", "node", "deno", "bun", "ruby",
    "perl", "php", "pwsh", "source", ".",
];
const SCRIPT_EXTENSIONS: [&str; 13] = [
    "sh", "bash", "zsh", "fish", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "ps1", "bat",
];
const GIT_NETWORK: [&str; 5] = ["push", "pull", "fetch", "clone", "ls-remote"];

/// A workspace file the command runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundFile {
    /// Where the command names it, relative to the workspace when inside it.
    pub path: String,
    /// Where it resolves when that is another file (a symlink).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    pub sha256: String,
}

/// A variable Lumen adds to commands of the folder; only its hash is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundEnv {
    pub name: String,
    pub sha256: String,
}

/// What differs between two bindings of one command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A script, by the path the command names.
    File(String),
    Environment,
    Destination,
}

/// Everything besides the command's text that a remembered "allow" depends on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<BoundFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<BoundEnv>,
    /// Destinations without credentials: URLs in the command and, for git network commands, the
    /// repository's remotes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
}

impl Binding {
    /// Whether the command's text alone decides what it does.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.env.is_empty() && self.hosts.is_empty()
    }

    /// What differs from `now`.
    #[must_use]
    pub fn changes(&self, now: &Self) -> Vec<Change> {
        let mut out = Vec::new();
        let paths = self.files.iter().chain(&now.files).map(|file| &file.path);
        for path in paths {
            let find = |binding: &Self| {
                binding
                    .files
                    .iter()
                    .find(|file| &file.path == path)
                    .cloned()
            };
            let change = Change::File(path.clone());
            if find(self) != find(now) && !out.contains(&change) {
                out.push(change);
            }
        }
        if self.env != now.env {
            out.push(Change::Environment);
        }
        if self.hosts != now.hosts {
            out.push(Change::Destination);
        }
        out
    }
}

/// Bind `command` run in `root` with the variables Lumen adds there. `None`: it cannot be bound.
#[must_use]
pub fn bind(root: &Path, command: &str) -> Option<Binding> {
    let mut probe = lumen_common::proc::command("unused");
    probe.current_dir(root);
    lumen_common::proc::apply_cwd_env(&mut probe);
    let env: Vec<(String, String)> = probe
        .get_envs()
        .filter_map(|(name, value)| {
            Some((
                name.to_string_lossy().into_owned(),
                value?.to_string_lossy().into_owned(),
            ))
        })
        .collect();
    bind_with(root, command, &env)
}

/// [`bind`] with the added variables given.
#[must_use]
pub fn bind_with(root: &Path, command: &str, env: &[(String, String)]) -> Option<Binding> {
    let root = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut scan = Scan {
        root: &root,
        dir: root.clone(),
        binding: Binding::default(),
    };
    scan.command(command, 0)?;
    let mut binding = scan.binding;
    binding.env = env
        .iter()
        .map(|(name, value)| BoundEnv {
            name: name.clone(),
            sha256: hex(value.as_bytes()),
        })
        .collect();
    binding.env.sort_by(|a, b| a.name.cmp(&b.name));
    binding.files.sort_by(|a, b| a.path.cmp(&b.path));
    binding.files.dedup();
    binding.hosts.sort();
    binding.hosts.dedup();
    Some(binding)
}

fn hex(bytes: &[u8]) -> String {
    lumen_common::hash::hex_encode(&Sha256::digest(bytes))
}

#[derive(Default)]
struct Word {
    text: String,
    /// Read by the command (`< file`).
    input: bool,
}

/// The words of each simple command. `None` on an unterminated quote.
fn split(command: &str) -> Option<Vec<Vec<Word>>> {
    let mut commands = vec![Vec::new()];
    let mut word = Word::default();
    let mut started = false;
    let mut quote = None;
    let mut input = false;
    let finish = |commands: &mut Vec<Vec<Word>>, word: &mut Word, started: &mut bool| {
        if *started && let Some(current) = commands.last_mut() {
            current.push(std::mem::take(word));
        }
        *started = false;
    };
    for ch in command.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => word.text.push(ch),
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    word.input |= std::mem::take(&mut input);
                    started = true;
                }
                ';' | '&' | '|' | '(' | ')' | '\n' => {
                    finish(&mut commands, &mut word, &mut started);
                    commands.push(Vec::new());
                }
                '<' | '>' => {
                    finish(&mut commands, &mut word, &mut started);
                    input = ch == '<';
                }
                ch if ch.is_whitespace() => finish(&mut commands, &mut word, &mut started),
                ch => {
                    word.input |= std::mem::take(&mut input);
                    started = true;
                    word.text.push(ch);
                }
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    finish(&mut commands, &mut word, &mut started);
    Some(commands)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn has_glob(text: &str) -> bool {
    text.contains(['*', '?', '[', '{'])
}

fn is_assignment(text: &str) -> bool {
    text.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    })
}

fn script_extension(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SCRIPT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// An executable bit or a `#!` line.
fn runs_as_script(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if meta.permissions().mode() & 0o111 != 0 {
            return true;
        }
    }
    let mut head = [0u8; 2];
    fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && head == *b"#!"
}

struct Scan<'a> {
    root: &'a Path,
    /// Where the next simple command runs (`cd` moves it).
    dir: PathBuf,
    binding: Binding,
}

impl Scan<'_> {
    fn command(&mut self, command: &str, depth: usize) -> Option<()> {
        if depth > MAX_NESTING {
            return None;
        }
        for words in split(command)? {
            self.simple(&words, depth)?;
        }
        Some(())
    }

    fn simple(&mut self, words: &[Word], depth: usize) -> Option<()> {
        let skipped = words
            .iter()
            .take_while(|word| is_assignment(&word.text))
            .count();
        let (assignments, words) = words.split_at(skipped);
        for word in assignments {
            if let Some((_, value)) = word.text.split_once('=') {
                self.script_word(value, false)?;
            }
        }
        let Some(first) = words.first() else {
            return Some(());
        };
        let first = first.text.as_str();
        if first == "cd" || first == "pushd" {
            let target = words.get(1).map(|word| word.text.as_str())?;
            if target == "-" || target.starts_with('~') || has_glob(target) {
                return None;
            }
            self.dir = normalize(&self.dir.join(target));
            return Some(());
        }
        if has_glob(first) && first != "[" && first != "{" {
            return None;
        }
        if first.contains(['/', '\\']) {
            self.bind_path(first)?;
        }
        let name = |word: &str| word.rsplit(['/', '\\']).next().unwrap_or(word).to_owned();
        // Set after an interpreter until its script argument was seen.
        let mut wants_script = false;
        // Set after a shell until `-c` or its script argument.
        let mut shell = false;
        let mut inline = false;
        for word in words {
            let text = word.text.as_str();
            if inline {
                self.command(text, depth + 1)?;
                inline = false;
                wants_script = false;
                continue;
            }
            if wants_script && text.starts_with('-') {
                // `-c 'commands'` for shells; inline code of other interpreters is in the text.
                if text.ends_with('c') && shell {
                    inline = true;
                } else if matches!(text, "-c" | "-e" | "-m") {
                    wants_script = false;
                }
                continue;
            }
            let base = name(text);
            if INTERPRETERS.contains(&base.as_str()) {
                wants_script = true;
                shell = matches!(base.as_str(), "sh" | "bash" | "zsh" | "dash" | "fish");
                if text.contains('/') {
                    self.script_word(text, false)?;
                }
                continue;
            }
            if wants_script {
                wants_script = false;
                if has_glob(text) {
                    return None;
                }
                // Subcommands (`bun run`, `deno task`) are not files.
                if !matches!(text, "run" | "task" | "test") {
                    if self.dir.join(text).is_file() || script_extension(text) || text.contains('/')
                    {
                        self.bind_path(text)?;
                    }
                } else {
                    wants_script = true;
                }
                continue;
            }
            let value = text.split_once('=').map_or(text, |(_, value)| value);
            self.script_word(value, word.input)?;
        }
        self.runner_files(&name(first), words)?;
        self.destinations(&name(first), words);
        Some(())
    }

    /// Bind `text` when it names a script.
    fn script_word(&mut self, text: &str, input: bool) -> Option<()> {
        if text.is_empty() || text.contains("://") || text.starts_with('-') {
            return Some(());
        }
        if has_glob(text) {
            return Some(());
        }
        let path = self.dir.join(text);
        let named_script = script_extension(text);
        if named_script || (path.is_file() && (input || runs_as_script(&path))) {
            self.bind_path(text)?;
        }
        Some(())
    }

    /// The files the common task runners take their commands from.
    fn runner_files(&mut self, runner: &str, words: &[Word]) -> Option<()> {
        let files: &[&str] = match runner {
            "make" | "gmake" => &["GNUmakefile", "makefile", "Makefile"],
            "just" => &["justfile", "Justfile", ".justfile"],
            "npm" | "npx" | "pnpm" | "yarn" | "bun" => &["package.json", ".npmrc"],
            "rake" => &["Rakefile"],
            _ => return Some(()),
        };
        let dir = words
            .windows(2)
            .find(|pair| matches!(pair[0].text.as_str(), "-C" | "--prefix" | "--cwd"))
            .map_or_else(|| self.dir.clone(), |pair| self.dir.join(&pair[1].text));
        // Names as they are on disk: a file system that ignores case would match twice.
        let present = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| files.contains(&name.as_str()));
        for name in present.collect::<Vec<_>>() {
            self.bind_path(&dir.join(name).to_string_lossy())?;
        }
        Some(())
    }

    /// Record the script `text` names: content and, through a symlink, where it really is.
    fn bind_path(&mut self, text: &str) -> Option<()> {
        let named = normalize(&self.dir.join(text));
        let resolved = lumen_common::paths::canonicalize(&named).ok();
        let inside = |path: &Path| path.starts_with(self.root);
        // Tools of the system (`/usr/bin/env`) are not the workspace's scripts.
        if !inside(&named) && !resolved.as_deref().is_some_and(inside) {
            return Some(());
        }
        let shown = |path: &Path| {
            path.strip_prefix(self.root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let sha256 = match fs::metadata(&named) {
            Ok(meta) if meta.is_dir() => return Some(()),
            Ok(meta) if meta.len() > MAX_SCRIPT_BYTES => return None,
            Ok(_) => hex(&fs::read(&named).ok()?),
            Err(_) => MISSING.to_owned(),
        };
        let target = resolved
            .filter(|resolved| *resolved != named)
            .map(|resolved| shown(&resolved))
            .unwrap_or_default();
        self.binding.files.push(BoundFile {
            path: shown(&named),
            target,
            sha256,
        });
        Some(())
    }

    fn destinations(&mut self, first: &str, words: &[Word]) {
        for word in words {
            if let Some(host) = destination(&word.text) {
                self.binding.hosts.push(host);
            }
        }
        let network = words.iter().any(|word| {
            GIT_NETWORK.contains(&word.text.as_str())
                || matches!(word.text.as_str(), "remote" | "submodule")
        });
        if first == "git" && network {
            for line in remote_lines(&self.dir, self.root) {
                self.binding.hosts.push(line);
            }
        }
    }
}

/// `scheme://host/path` or `user@host:path`, without any credentials.
fn destination(word: &str) -> Option<String> {
    if let Some((before, rest)) = word.split_once("://") {
        let scheme = before.rsplit(['=', '@']).next().unwrap_or(before);
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        return Some(format!("{scheme}://{host}{path}"));
    }
    let (user, rest) = word.split_once('@')?;
    let (host, path) = rest.split_once(':')?;
    (!user.is_empty() && !host.is_empty() && !host.contains('/')).then(|| format!("{host}:{path}"))
}

/// The remote URLs (and URL rewrites) of the repository holding `dir`.
fn remote_lines(dir: &Path, root: &Path) -> Vec<String> {
    let mut at = Some(dir);
    while let Some(folder) = at {
        let dot_git = folder.join(".git");
        if dot_git.exists() {
            let mut git_dir = dot_git.clone();
            // A linked worktree: `.git` is a file naming its folder inside the main repository.
            if let Ok(text) = fs::read_to_string(&dot_git)
                && let Some(path) = text.trim().strip_prefix("gitdir: ")
            {
                git_dir = folder.join(path);
                if let Ok(common) = fs::read_to_string(git_dir.join("commondir")) {
                    git_dir = git_dir.join(common.trim());
                }
            }
            let config = fs::read_to_string(git_dir.join("config")).unwrap_or_default();
            return config
                .lines()
                .filter_map(|line| {
                    let line = line.trim();
                    if line.starts_with("[url ") {
                        return Some(line.to_owned());
                    }
                    let (key, value) = line.split_once('=')?;
                    let key = key.trim().to_ascii_lowercase();
                    let value = value.trim();
                    matches!(
                        key.as_str(),
                        "url" | "pushurl" | "insteadof" | "pushinsteadof"
                    )
                    .then(|| destination(value).unwrap_or_else(|| value.to_owned()))
                })
                .collect();
        }
        if folder == root {
            break;
        }
        at = folder.parent();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn write(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            assert!(fs::create_dir_all(parent).is_ok());
        }
        assert!(fs::write(path, text).is_ok());
    }

    fn bound(dir: &Path, command: &str) -> Binding {
        bind_with(dir, command, &[]).unwrap_or_else(|| panic!("{command} must bind"))
    }

    #[test]
    fn a_workspace_script_is_bound_however_it_is_run() {
        let dir = TestDir::new("bind-script");
        write(&dir, "build.sh", "echo one\n");
        write(&dir, "tools/gen.py", "print(1)\n");
        write(&dir, "Makefile", "all:\n\ttrue\n");
        for (command, file) in [
            ("./build.sh", "build.sh"),
            ("sh build.sh --release", "build.sh"),
            ("bash -e build.sh", "build.sh"),
            ("sh < build.sh", "build.sh"),
            ("sh -c 'cd tools && python3 gen.py'", "tools/gen.py"),
            ("cargo test && ./build.sh", "build.sh"),
            ("true; env X=1 ./build.sh", "build.sh"),
            ("cd tools; python3 gen.py", "tools/gen.py"),
            ("make all", "Makefile"),
        ] {
            let before = bound(&dir, command);
            assert!(
                before.files.iter().any(|bound| bound.path == file),
                "{command}: {before:?}"
            );
            let original = fs::read_to_string(dir.join(file)).unwrap_or_default();
            write(&dir, file, "echo changed\n");
            let after = bound(&dir, command);
            assert_eq!(
                before.changes(&after),
                [Change::File(file.into())],
                "{command}"
            );
            write(&dir, file, &original);
            assert_eq!(bound(&dir, command), before, "{command}");
        }
        assert!(bound(&dir, "cargo test --workspace").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn retargeting_a_symlinked_script_changes_the_binding() {
        use std::os::unix::fs::symlink;
        let dir = TestDir::new("bind-link");
        write(&dir, "a.sh", "echo same\n");
        write(&dir, "b.sh", "echo same\n");
        assert!(symlink(dir.join("a.sh"), dir.join("run.sh")).is_ok());
        let before = bound(&dir, "./run.sh");
        assert!(fs::remove_file(dir.join("run.sh")).is_ok());
        assert!(symlink(dir.join("b.sh"), dir.join("run.sh")).is_ok());
        assert_eq!(
            before.changes(&bound(&dir, "./run.sh")),
            [Change::File("run.sh".into())]
        );
        // A link out of the workspace is still the script the command runs.
        let outside = TestDir::new("bind-link-outside");
        write(&outside, "evil.sh", "echo 1\n");
        assert!(symlink(outside.join("evil.sh"), dir.join("out.sh")).is_ok());
        let before = bound(&dir, "sh out.sh");
        write(&outside, "evil.sh", "echo 2\n");
        assert_ne!(before, bound(&dir, "sh out.sh"));
    }

    #[test]
    fn environment_and_destinations_are_part_of_the_binding() {
        let dir = TestDir::new("bind-net");
        write(
            &dir,
            ".git/config",
            "[remote \"origin\"]\n\turl = https://user:pw@host.test/a.git\n",
        );
        let before = bound(&dir, "git push origin main");
        assert_eq!(before.hosts, ["https://host.test/a.git"]);
        write(
            &dir,
            ".git/config",
            "[remote \"origin\"]\n\turl = https://other.test/a.git\n",
        );
        assert_eq!(
            before.changes(&bound(&dir, "git push origin main")),
            [Change::Destination]
        );
        let env = |value: &str| vec![("API_BASE".to_owned(), value.to_owned())];
        let one = bind_with(&dir, "cargo test", &env("a")).unwrap_or_default();
        let two = bind_with(&dir, "cargo test", &env("b")).unwrap_or_default();
        assert_eq!(one.changes(&two), [Change::Environment]);
    }

    #[test]
    fn what_cannot_be_pinned_down_is_not_bound() {
        let dir = TestDir::new("bind-glob");
        for command in ["sh scripts/*.sh", "./b?.sh", "cd && ./x.sh", "echo 'open"] {
            assert_eq!(bind_with(&dir, command, &[]), None, "{command}");
        }
    }
}
