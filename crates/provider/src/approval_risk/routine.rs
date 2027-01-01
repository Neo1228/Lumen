//! Whether a command is one of the everyday ones that read, build or test. The list below is the
//! whole of it: every character has to be read, every program, option and target has to be named
//! here. Whatever is not is unknown, and the card says so.
//!
//! What stands where no option does is read by its place: a path has to exist in the project, a
//! name has to look like one. A word that a tool may take for an option in any spelling (`-x`,
//! `/x`, `+x`, `@file`, `KEY=value`) is never read as one of them.

use std::path::{Path, PathBuf};

/// One word of a call.
#[derive(Default)]
struct Word {
    text: String,
    /// Single quotes hold a separator: `cmd` knows no such quotes and would end the call there.
    splits: bool,
}

/// Shells inside shells that are read; deeper ones are not.
const MAX_SHELLS: usize = 2;

/// Everyday names of scripts and build targets, compared whole.
const TARGETS: &[&str] = &[
    "build",
    "check",
    "format:check",
    "lint",
    "lint:check",
    "test",
    "test:types",
    "test:unit",
    "type-check",
    "typecheck",
];

/// What may stand where no option does.
#[derive(Clone, Copy)]
enum Plain {
    Nothing,
    /// Text of a program that takes only `-x` for an option, and writes nothing.
    Words,
    /// Files and folders of the project.
    Files,
    /// A pattern or a filter, and then [`Self::Files`].
    PatternFiles,
    /// Names of tests and programs.
    Names,
    /// Patterns of test files: [`Self::Names`] with folders.
    Patterns,
    /// Revisions and files of a repository; git takes only `-x` for an option.
    Revisions,
    /// Go packages of the project: `./...`, `./cmd/x`.
    Packages,
    /// A .NET project, a solution or a folder with one.
    Projects,
    /// Test files of the project, each with the name of a test behind `::` or without.
    Tests,
    /// One or more of [`TARGETS`], nothing else.
    Targets,
    /// Exactly one of [`TARGETS`]: a package script, which would get a second word as its own.
    Target,
}

/// The options that change nothing outside the output and the build folder.
struct Form {
    /// Letters that may stand together behind one `-`, digits included.
    letters: &'static str,
    /// Whole options without a value, separated by spaces.
    flags: &'static str,
    /// Options that always take a value, joined (`-n5`, `--depth=2`) or as the next word. One
    /// whose value may be missing does not belong here where a target can follow: `make -j deploy`
    /// runs `deploy`.
    valued: &'static str,
    plain: Plain,
    /// Options of `valued` whose value is a folder or file of the project.
    paths: &'static str,
    /// Whether one letter takes its value without a space (`-n5`). Where it does not, the word is
    /// another option: `-clp:x` of .NET is no `-c`.
    joins: bool,
}

const fn form(
    letters: &'static str,
    flags: &'static str,
    valued: &'static str,
    plain: Plain,
) -> Form {
    Form {
        letters,
        flags,
        valued,
        plain,
        paths: "",
        joins: true,
    }
}

/// Where a call runs. Without a folder (another computer) no path is known to be one.
#[derive(Clone)]
struct Place<'a> {
    project: Option<&'a Path>,
    /// Where `cd` went, below `project`.
    folder: PathBuf,
}

impl Place<'_> {
    /// The file or folder `word` names, when there is one in the project.
    fn find(&self, word: &str) -> Option<PathBuf> {
        if word.is_empty() || word.starts_with(['-', '+', '@', '~']) || word.contains('=') {
            return None;
        }
        let real = lumen_common::paths::canonicalize(self.folder.join(word)).ok()?;
        let project = lumen_common::paths::canonicalize(self.project?).ok()?;
        real.starts_with(project).then_some(real)
    }

    fn has(&self, word: &str) -> bool {
        self.find(word).is_some()
    }
}

/// Whether `script` was read to its end and is made of everyday calls only.
///
/// `posix`: the shell is known to take single quotes literally, which `cmd` does not.
/// `project`: the folder it runs in, `None` on another computer.
pub(super) fn is_routine(script: &str, posix: bool, project: Option<&Path>) -> bool {
    let place = Place {
        project,
        folder: project.map(Path::to_path_buf).unwrap_or_default(),
    };
    reads_as_routine(script, posix, place, 0)
}

fn reads_as_routine(script: &str, posix: bool, mut place: Place<'_>, shells: usize) -> bool {
    let Some(calls) = calls(script) else {
        return false;
    };
    !calls.is_empty()
        && calls.iter().all(|call| {
            // `cd` moves what follows it.
            if let [name, folder] = &call[..]
                && name.text == "cd"
            {
                let found = place.find(&folder.text).filter(|found| found.is_dir());
                place.folder = found.clone().unwrap_or_default();
                return found.is_some();
            }
            is_known(call, posix, &place, shells)
        })
}

/// The calls of `script`, or `None` when a part of it means something this reader does not know.
/// What POSIX shells, `cmd` and PowerShell read differently counts as such a part.
fn calls(script: &str) -> Option<Vec<Vec<Word>>> {
    let mut calls = Vec::new();
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut rest = script.trim();
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        match ch {
            ' ' | '\t' => words.extend(word.take()),
            '\'' | '"' => {
                let end = rest.find(ch)?;
                let text = &rest[..end];
                rest = &rest[end + 1..];
                if !reads_the_same(text, ch) {
                    return None;
                }
                let word = word.get_or_insert_default();
                word.text.push_str(text);
                word.splits |= ch == '\'' && text.contains(['&', '|', '<', '>', '^', '"']);
            }
            ';' | '|' | '&' => {
                let doubled = rest.starts_with(ch);
                if doubled {
                    rest = &rest[1..];
                }
                // A single `&` runs on in the background, and in `cmd` separates two calls.
                if (ch == '&' && !doubled) || (ch == ';' && doubled) {
                    return None;
                }
                words.extend(word.take());
                if words.is_empty() {
                    return None;
                }
                calls.push(std::mem::take(&mut words));
            }
            '>' => {
                let stream = word.take();
                if !stream.is_none_or(|word| matches!(word.text.as_str(), "1" | "2")) {
                    return None;
                }
                rest = silenced(rest)?;
            }
            '<' | '(' | ')' | '{' | '}' | '$' | '`' | '%' | '^' | '!' | '\\' => {
                return None;
            }
            '*' | '?' | '[' | '#' | '@' if word.is_none() => return None,
            ch if ch.is_control() => return None,
            ch => word.get_or_insert_default().text.push(ch),
        }
    }
    words.extend(word);
    if words.is_empty() {
        // Ends in a separator.
        return None;
    }
    calls.push(words);
    Some(calls)
}

/// Whether the quoted `text` is the same text to every shell.
fn reads_the_same(text: &str, quote: char) -> bool {
    let plain =
        !text.contains(['`', '\n', '\r', '%']) && !text.contains("\\\\") && !text.ends_with('\\');
    plain && (quote != '"' || !text.contains(['$', '!']))
}

/// The script behind `>&2`, `>&1` or `> /dev/null`; `None` when the output goes to a file.
fn silenced(rest: &str) -> Option<&str> {
    let rest = rest.trim_start_matches(' ');
    let after = ["&1", "&2", "/dev/null"]
        .iter()
        .find_map(|target| rest.strip_prefix(target))?;
    (after.is_empty() || after.starts_with([' ', ';', '|', '&'])).then_some(after)
}

fn is_known(call: &[Word], posix: bool, place: &Place<'_>, shells: usize) -> bool {
    let words: Vec<&str> = call.iter().map(|word| word.text.as_str()).collect();
    let Some((&name, args)) = words.split_first() else {
        return false;
    };
    // Read by itself, a script says whether its parts are harmless; `cmd` runs the same parts.
    if let Some(script) = shell_text(name, args) {
        return shells < MAX_SHELLS && reads_as_routine(script, posix, place.clone(), shells + 1);
    }
    if !posix && call.iter().any(|word| word.splits) {
        return false;
    }
    if let [only] = args
        && matches!(*only, "--version" | "--help")
    {
        return NAMES_ITS_VERSION.contains(&name);
    }
    program(name, args, place)
}

/// Programs that are not known otherwise and may still be asked for their version.
const NAMES_ITS_VERSION: &[&str] = &[
    "bun", "cargo", "clang", "cmake", "docker", "dotnet", "gcc", "gh", "git", "go", "gradle",
    "java", "just", "kubectl", "make", "mvn", "node", "npm", "pnpm", "python", "python3", "ruby",
    "rustc", "swift", "tsc", "yarn",
];

/// The script of `sh -c '...'`, as agents wrap their commands.
fn shell_text<'a>(name: &str, args: &[&'a str]) -> Option<&'a str> {
    let name = name
        .strip_prefix("/usr/bin/")
        .or_else(|| name.strip_prefix("/bin/"))
        .unwrap_or(name);
    match args {
        [option, script]
            if matches!(name, "sh" | "bash" | "zsh" | "dash")
                && matches!(*option, "-c" | "-lc") =>
        {
            Some(script)
        }
        _ => None,
    }
}

fn program(name: &str, args: &[&str], place: &Place<'_>) -> bool {
    // A new enough shell runs the substitution in `test -v 'a[$(x)]'`, quoted or not.
    let inert = || {
        !args
            .iter()
            .any(|arg| *arg == "-v" || arg.contains(['$', '`']))
    };
    match (name, args) {
        ("echo" | "true" | "false", _) => true,
        ("printf" | "test", _) => inert(),
        ("pwd" | "whoami", []) => true,
        ("type", [file]) => place.has(file),
        ("where", [program]) => is_name(program, ""),
        ("sleep", [time]) => time.chars().all(|c| c.is_ascii_digit() || c == '.'),
        ("dir", _) => args.iter().all(|arg| {
            matches!(
                arg.to_ascii_lowercase().as_str(),
                "/a" | "/b" | "/s" | "/w" | "-a" | "-l" | "-la"
            ) || place.has(arg)
        }),
        ("sed", ["-n", script, files @ ..]) => {
            let prints = script
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '$' | ',' | 'p'));
            prints && script.ends_with('p') && files.iter().all(|file| place.has(file))
        }
        ("git", ["--no-pager", rest @ ..]) => program("git", rest, place),
        ("git", ["-C", folder, rest @ ..]) => place.find(folder).is_some_and(|folder| {
            let there = Place {
                folder,
                ..place.clone()
            };
            program("git", rest, &there)
        }),
        ("git", [verb, rest @ ..]) => git(verb).is_some_and(|form| form.fits(rest, place)),
        ("cargo", [verb, rest @ ..]) => cargo(verb, rest, place),
        ("go", [verb, rest @ ..]) => go(verb).is_some_and(|form| form.fits(rest, place)),
        ("dotnet", ["build" | "test", rest @ ..]) => Form {
            joins: false,
            ..form(
                "",
                "--no-build --no-restore --nologo",
                "-c --configuration --filter -v --verbosity",
                Plain::Projects,
            )
        }
        .fits(rest, place),
        ("swift", ["build" | "test", rest @ ..]) => Form {
            joins: false,
            ..form("v", "", "-c --filter", Plain::Nothing)
        }
        .fits(rest, place),
        ("ruff", ["check", rest @ ..]) => {
            form("q", "--no-fix", "--select", Plain::Files).fits(rest, place)
        }
        ("ruff", ["format", "--check", rest @ ..]) => {
            form("q", "", "", Plain::Files).fits(rest, place)
        }
        // Without `run` the first word may be a command of its own (`vitest init`).
        ("vitest", ["run", rest @ ..]) => tests(Plain::Patterns).fits(rest, place),
        ("vitest", _) => tests(Plain::Nothing).fits(args, place),
        ("npm" | "pnpm" | "yarn" | "bun", ["run", rest @ ..] | rest) => {
            package_script(name, rest, place)
        }
        ("make", _) => {
            // `-j` takes a number only when it is joined to it.
            let jobs = |arg: &&str| {
                arg.strip_prefix("-j")
                    .is_some_and(|count| count.chars().all(|c| c.is_ascii_digit()))
            };
            let rest: Vec<&str> = args.iter().copied().filter(|arg| !jobs(arg)).collect();
            Form {
                paths: "-C",
                ..form("ks", "", "-C", Plain::Targets)
            }
            .fits(&rest, place)
        }
        ("python" | "python3", ["-m", "pytest", rest @ ..]) => program("pytest", rest, place),
        _ => reader(name)
            .or_else(|| builder(name))
            .is_some_and(|form| form.fits(args, place)),
    }
}

/// The options of `vitest`.
const fn tests(plain: Plain) -> Form {
    Form {
        joins: false,
        ..form("", "--run", "-t --testNamePattern", plain)
    }
}

/// One everyday package script, in the folder or in a named package. `-w` names a package for
/// npm alone; for pnpm it is a switch.
fn package_script(manager: &str, args: &[&str], place: &Place<'_>) -> bool {
    if manager == "npm" {
        return form("s", "--silent", "-w --workspace", Plain::Target).fits(args, place);
    }
    let valued = if manager == "yarn" { "" } else { "--filter" };
    // What follows the script belongs to the script.
    args.last().is_some_and(|last| TARGETS.contains(last))
        && form("", "--silent", valued, Plain::Target).fits(args, place)
}

/// Programs that only read. What one of their options writes or runs (`sort -o`, `rg --pre`,
/// `tree -o`, `find -exec`, `uniq in out`) is left out.
fn reader(name: &str) -> Option<Form> {
    Some(match name {
        "ls" => form(
            "1AaBCFGHLRSTUXcdfghiklmnopqrstux",
            "--all --almost-all --color --directory --human-readable --recursive --reverse",
            "--color --sort --time-style",
            Plain::Files,
        ),
        "cat" => form("AETbenstuv", "--number --show-all", "", Plain::Files),
        "head" => form("0123456789qv", "", "-c -n --bytes --lines", Plain::Files),
        "tail" => form("0123456789Ffqrv", "", "-c -n --bytes --lines", Plain::Files),
        "wc" => form("Lclmw", "--lines --words --bytes", "", Plain::Files),
        "cut" => form("s", "", "-b -c -d -f", Plain::Files),
        "tr" => form("Ccds", "", "", Plain::Words),
        "stat" => form("Lnqrsx", "", "-c -f --format --printf", Plain::Files),
        "du" => form("0HLPachkmsx", "", "-d --max-depth", Plain::Files),
        "df" => form("HPTahiklm", "", "", Plain::Files),
        "file" => form("Lbi", "--brief --mime --mime-type", "", Plain::Files),
        "which" => form("as", "", "", Plain::Names),
        "id" => form("Ggnru", "", "", Plain::Names),
        "uname" => form("amnoprsv", "", "", Plain::Nothing),
        "basename" | "dirname" => form("az", "", "-s", Plain::Words),
        "realpath" | "readlink" => form("efnqsz", "", "", Plain::Words),
        "ps" => form("AMSTXaefjlmruvwx", "", "-o -p -u", Plain::Names),
        "diff" => form(
            "0123456789BENabcdeinpqrstuwy",
            "--brief --color --recursive --unified",
            "-C -U -x --color --exclude --label --unified",
            Plain::Files,
        ),
        "cmp" => form("bls", "", "", Plain::Files),
        "sort" => form(
            "MVbcdfghimnrsuz",
            "--reverse --unique",
            "-k -t",
            Plain::Files,
        ),
        "uniq" => form("Dcdiu", "", "-f -s -w", Plain::Nothing),
        "tree" => form("ACDFadfghinprstux", "", "-I -L -P", Plain::Files),
        "jq" => form("CMRSacejnrs", "", "", Plain::PatternFiles),
        "grep" | "egrep" | "fgrep" => form(
            "0123456789EFGHILPRZabchilnoqrsvwxyz",
            "--color --count --ignore-case --line-number --recursive",
            "-A -B -C -e -f -m --color --context --exclude --exclude-dir --include --max-count",
            Plain::PatternFiles,
        ),
        "rg" => form(
            "0123456789FHILNPSUabchilnopqsuvwx",
            "--count --files --files-with-matches --fixed-strings --heading --hidden \
             --ignore-case --json --line-number --multiline --no-heading --no-ignore --pcre2 \
             --smart-case --stats --vimgrep --word-regexp",
            "-A -B -C -M -T -d -e -g -j -m -t --after-context --before-context --color --context \
             --glob --max-count --max-depth --sort --type --type-not",
            Plain::PatternFiles,
        ),
        "find" => Form {
            joins: false,
            ..form(
                "",
                "-H -L -a -and -empty -not -o -or -print -print0 -prune",
                "-iname -ipath -maxdepth -mindepth -mmin -mtime -name -newer -path -regex -size -type",
                Plain::Files,
            )
        },
        _ => return None,
    })
}

/// Programs that build or test what stands in the folder.
fn builder(name: &str) -> Option<Form> {
    Some(match name {
        "just" => form("", "", "", Plain::Targets),
        "gradle" => form("q", "--info --offline --stacktrace", "", Plain::Targets),
        "mvn" => form("Boq", "", "", Plain::Targets),
        "pytest" => form("lqsvx", "", "-k -m --maxfail --tb", Plain::Tests),
        "mypy" | "pyright" => form("", "--strict", "", Plain::Files),
        "tsc" => Form {
            paths: "-p --project",
            joins: false,
            ..form("b", "--build --noEmit", "-p --project", Plain::Nothing)
        },
        "eslint" => form("", "--quiet", "--ext --max-warnings", Plain::Files),
        "jest" => Form {
            joins: false,
            ..form(
                "i",
                "--ci --runInBand",
                "-t --testNamePattern",
                Plain::Patterns,
            )
        },
        _ => return None,
    })
}

fn git(verb: &str) -> Option<Form> {
    Some(match verb {
        "status" => form(
            "bnosuvz",
            "--branch --ignored --porcelain --short",
            "--porcelain --untracked-files",
            Plain::Files,
        ),
        "diff" | "log" | "show" => form(
            "0123456789CMRbcimpqswz",
            "--abbrev-commit --all --branches --cached --check --decorate --exit-code \
             --first-parent --follow --graph --merges --minimal --name-only --name-status \
             --no-color --no-ext-diff --no-merges --no-patch --no-renames --numstat --oneline \
             --patch --quiet --raw --remotes --reverse --shortstat --staged --stat --summary \
             --tags --word-diff",
            "-G -L -S -U -n --after --author --before --color --date --decorate --diff-filter \
             --format --grep --max-count --pretty --since --stat --unified --until --word-diff",
            Plain::Revisions,
        ),
        "blame" => form("CMbelstw", "", "-L", Plain::Revisions),
        "rev-parse" => form(
            "",
            "--abbrev-ref --git-common-dir --git-dir --is-inside-work-tree --short \
             --show-prefix --show-toplevel --symbolic-full-name --verify",
            "--short",
            Plain::Revisions,
        ),
        "ls-files" => form(
            "cdmostuz",
            "--cached --deleted --error-unmatch --exclude-standard --modified --others --stage",
            "",
            Plain::Files,
        ),
        "grep" => form(
            "EFGHIPcehilnqvw",
            "--cached --count",
            "-A -B -C",
            Plain::PatternFiles,
        ),
        "describe" => form(
            "",
            "--always --dirty --long --tags",
            "--abbrev",
            Plain::Revisions,
        ),
        "shortlog" => form("ens", "", "", Plain::Revisions),
        "merge-base" => form(
            "a",
            "--all --fork-point --is-ancestor",
            "",
            Plain::Revisions,
        ),
        "cat-file" => form("epst", "", "", Plain::Revisions),
        // A name here makes a branch, a remote or a tag.
        "branch" => form(
            "arv",
            "--all --list --no-color --remotes --show-current",
            "--contains --format --merged --no-merged --sort",
            Plain::Nothing,
        ),
        "remote" => form("v", "", "", Plain::Nothing),
        "tag" => form("l", "--list", "--sort", Plain::Nothing),
        _ => return None,
    })
}

fn go(verb: &str) -> Option<Form> {
    Some(match verb {
        "build" | "test" | "vet" | "list" => Form {
            joins: false,
            ..form(
                "mvx",
                "-cover -json -race -short",
                "-count -run -timeout",
                Plain::Packages,
            )
        },
        "version" => form("", "", "", Plain::Nothing),
        _ => return None,
    })
}

fn cargo(verb: &str, args: &[&str], place: &Place<'_>) -> bool {
    let (own, passed) = match args.iter().position(|arg| *arg == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
    let flags = "--all --all-features --all-targets --benches --bins --doc --examples --frozen \
                 --keep-going --lib --locked --no-default-features --no-deps --no-fail-fast \
                 --no-run --offline --quiet --release --tests --verbose --workspace";
    let valued = "-F -j -p --bench --bin --example --exclude --features --jobs --message-format \
                  --package --profile --test";
    let with = |plain| form("qv", flags, valued, plain);
    let harness = form(
        "",
        "--exact --ignored --include-ignored --nocapture",
        "--skip --test-threads",
        Plain::Names,
    );
    match verb {
        "build" | "check" | "doc" => with(Plain::Nothing).fits(own, place) && passed.is_empty(),
        "clippy" => {
            with(Plain::Nothing).fits(own, place)
                && form("", "", "-A -D -F -W", Plain::Nothing).fits(passed, place)
        }
        "test" => with(Plain::Names).fits(own, place) && harness.fits(passed, place),
        "nextest" => {
            matches!(own, ["run" | "list", rest @ ..]
            if form("qv", flags, "-E -F -P -j -p --features --package --run-ignored", Plain::Names)
                .fits(rest, place))
                && harness.fits(passed, place)
        }
        // Without `--check` it rewrites the files.
        "fmt" => matches!(
            (own, passed),
            (
                ["--check"] | ["--all", "--check"] | ["--check", "--all"],
                []
            ) | ([] | ["--all"], ["--check"])
        ),
        "metadata" | "tree" => {
            form(
                "",
                "--locked --no-deps --offline",
                "-e -i -p --depth --format-version",
                Plain::Nothing,
            )
            .fits(own, place)
                && passed.is_empty()
        }
        _ => false,
    }
}

/// A word that reads as an option to every tool.
fn is_option(word: &str) -> bool {
    word.starts_with(['-', '+']) && word != "-"
}

/// A word some tool reads as an option or a file of options; it is no value of another one.
fn may_be_option(word: &str) -> bool {
    word.starts_with(['-', '+', '@']) || (word.starts_with('/') && word.len() > 1)
}

/// Letters, digits and `_ . : -`, and the characters of `more`, from a letter, digit or `_` on.
fn is_name(word: &str, more: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c) || more.contains(c))
}

impl Plain {
    /// Whether `word`, the `at`th without an option before it, is what stands here.
    fn takes(self, word: &str, at: usize, place: &Place<'_>) -> bool {
        match self {
            Self::Nothing => false,
            Self::Words => true,
            Self::Files => place.has(word),
            Self::PatternFiles => at == 1 || place.has(word),
            Self::Names => is_name(word, ""),
            Self::Patterns => is_name(word, "/"),
            Self::Revisions => is_name(word.trim_start_matches('.'), "/~") || place.has(word),
            Self::Packages => {
                let folder = word.strip_suffix("/...").unwrap_or(word);
                (folder == "." || folder.starts_with("./"))
                    && place.find(folder).is_some_and(|found| found.is_dir())
            }
            Self::Projects => {
                const KINDS: [&str; 5] = ["csproj", "fsproj", "vbproj", "sln", "slnx"];
                !may_be_option(word)
                    && place.find(word).is_some_and(|found| {
                        let kind = found.extension().and_then(|kind| kind.to_str());
                        found.is_dir() || kind.is_some_and(|kind| KINDS.contains(&kind))
                    })
            }
            Self::Tests => {
                let (file, test) = word.split_once("::").unwrap_or((word, "_"));
                place.has(file) && is_name(test, "[]")
            }
            Self::Targets => TARGETS.contains(&word),
            Self::Target => at == 1 && TARGETS.contains(&word),
        }
    }
}

impl Form {
    /// Whether every word of `args` is one this form names.
    fn fits(&self, args: &[&str], place: &Place<'_>) -> bool {
        let named = |list: &str, option: &str| list.split_whitespace().any(|one| one == option);
        // An option with its value: known, and a path where it has to be one.
        let valued = |option: &str, value: &str| {
            named(self.valued, option) && (!named(self.paths, option) || place.has(value))
        };
        let mut plain = 0;
        let mut words = args.iter();
        while let Some(&word) = words.next() {
            if word == "--" {
                // Only files and revisions follow where the form has them.
                return matches!(
                    self.plain,
                    Plain::Files | Plain::PatternFiles | Plain::Revisions
                ) && words.all(|word| !is_option(word) && self.plain.takes(word, 2, place));
            }
            if !is_option(word) {
                plain += 1;
                if !self.plain.takes(word, plain, place) {
                    return false;
                }
                continue;
            }
            let letters = word
                .strip_prefix('-')
                .is_some_and(|rest| rest.chars().all(|c| self.letters.contains(c)));
            if letters || named(self.flags, word) {
                continue;
            }
            if named(self.valued, word) {
                let fits = words
                    .next()
                    .is_some_and(|value| !may_be_option(value) && valued(word, value));
                if !fits {
                    return false;
                }
                continue;
            }
            let joined = word
                .split_once('=')
                .is_some_and(|(option, value)| valued(option, value))
                || (self.joins
                    && !word.starts_with("--")
                    && word.is_char_boundary(2)
                    && valued(&word[..2], &word[2..]));
            if !joined {
                return false;
            }
        }
        plain > 0 || !matches!(self.plain, Plain::Targets | Plain::Target)
    }
}
