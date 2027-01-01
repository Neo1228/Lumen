//! Whether a command is one of the everyday ones that read, build or test. The list below is the
//! whole of it: every character has to be read, every program, option and target has to be named
//! here. Whatever is not is unknown, and the card says so.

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
    /// Files, patterns, packages, text.
    Any,
    Nothing,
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
    }
}

/// Whether `script` was read to its end and is made of everyday calls only.
///
/// `posix`: the shell is known to take single quotes literally, which `cmd` does not.
pub(super) fn is_routine(script: &str, posix: bool) -> bool {
    reads_as_routine(script, posix, 0)
}

fn reads_as_routine(script: &str, posix: bool, shells: usize) -> bool {
    let Some(calls) = calls(script) else {
        return false;
    };
    !calls.is_empty() && calls.iter().all(|call| is_known(call, posix, shells))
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

fn is_known(call: &[Word], posix: bool, shells: usize) -> bool {
    let words: Vec<&str> = call.iter().map(|word| word.text.as_str()).collect();
    let Some((&name, args)) = words.split_first() else {
        return false;
    };
    // Read by itself, a script says whether its parts are harmless; `cmd` runs the same parts.
    if let Some(script) = shell_text(name, args) {
        return shells < MAX_SHELLS && reads_as_routine(script, posix, shells + 1);
    }
    if !posix && call.iter().any(|word| word.splits) {
        return false;
    }
    if let [only] = args
        && matches!(*only, "--version" | "--help")
    {
        return NAMES_ITS_VERSION.contains(&name);
    }
    program(name, args)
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

fn program(name: &str, args: &[&str]) -> bool {
    match (name, args) {
        ("echo" | "printf" | "true" | "false" | "test", _) => true,
        ("pwd" | "whoami", []) => true,
        ("cd" | "type" | "where", [folder]) => !is_option(folder),
        // `/o` and its longer spellings name the file to write on Windows.
        ("sort", _)
            if args
                .iter()
                .any(|arg| arg.starts_with("/o") || arg.starts_with("/O")) =>
        {
            false
        }
        ("dir", _) => args.iter().all(|arg| {
            matches!(
                arg.to_ascii_lowercase().as_str(),
                "/a" | "/b" | "/s" | "/w" | "-a" | "-l" | "-la"
            ) || !is_option(arg)
        }),
        ("sed", ["-n", script, files @ ..]) => {
            let prints = script
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '$' | ',' | 'p'));
            prints && script.ends_with('p') && !files.iter().any(|file| is_option(file))
        }
        ("git", ["--no-pager", rest @ ..] | ["-C", _, rest @ ..]) => program("git", rest),
        ("git", [verb, rest @ ..]) => git(verb).is_some_and(|form| form.fits(rest)),
        ("cargo", [verb, rest @ ..]) => cargo(verb, rest),
        ("go", [verb, rest @ ..]) => go(verb).is_some_and(|form| form.fits(rest)),
        ("dotnet", ["build" | "test", rest @ ..]) => form(
            "",
            "--no-build --no-restore --nologo",
            "-c --configuration --filter -v --verbosity",
            Plain::Any,
        )
        .fits(rest),
        ("swift", ["build" | "test", rest @ ..]) => {
            form("v", "", "-c --filter", Plain::Nothing).fits(rest)
        }
        ("ruff", ["check", rest @ ..]) => form("q", "--no-fix", "--select", Plain::Any).fits(rest),
        ("ruff", ["format", "--check", rest @ ..]) => form("q", "", "", Plain::Any).fits(rest),
        ("npm" | "pnpm" | "yarn" | "bun", ["run", rest @ ..] | rest) => package_script(name, rest),
        ("make", _) => {
            // `-j` takes a number only when it is joined to it.
            let jobs = |arg: &&str| {
                arg.strip_prefix("-j")
                    .is_some_and(|count| count.chars().all(|c| c.is_ascii_digit()))
            };
            let rest: Vec<&str> = args.iter().copied().filter(|arg| !jobs(arg)).collect();
            form("ks", "", "-C", Plain::Targets).fits(&rest)
        }
        ("python" | "python3", ["-m", "pytest", rest @ ..]) => program("pytest", rest),
        _ => reader(name)
            .or_else(|| builder(name))
            .is_some_and(|form| form.fits(args)),
    }
}

/// One everyday package script, in the folder or in a named package. `-w` names a package for
/// npm alone; for pnpm it is a switch.
fn package_script(manager: &str, args: &[&str]) -> bool {
    if manager == "npm" {
        return form("s", "--silent", "-w --workspace", Plain::Target).fits(args);
    }
    let valued = if manager == "yarn" { "" } else { "--filter" };
    // What follows the script belongs to the script.
    args.last().is_some_and(|last| TARGETS.contains(last))
        && form("", "--silent", valued, Plain::Target).fits(args)
}

/// Programs that only read. What one of their options writes or runs (`sort -o`, `rg --pre`,
/// `tree -o`, `find -exec`, `uniq in out`) is left out.
fn reader(name: &str) -> Option<Form> {
    Some(match name {
        "ls" => form(
            "1AaBCFGHLRSTUXcdfghiklmnopqrstux",
            "--all --almost-all --color --directory --human-readable --recursive --reverse",
            "--color --sort --time-style",
            Plain::Any,
        ),
        "cat" => form("AETbenstuv", "--number --show-all", "", Plain::Any),
        "head" => form("0123456789qv", "", "-c -n --bytes --lines", Plain::Any),
        "tail" => form("0123456789Ffqrv", "", "-c -n --bytes --lines", Plain::Any),
        "wc" => form("Lclmw", "--lines --words --bytes", "", Plain::Any),
        "cut" => form("s", "", "-b -c -d -f", Plain::Any),
        "tr" => form("Ccds", "", "", Plain::Any),
        "stat" => form("Lnqrsx", "", "-c -f --format --printf", Plain::Any),
        "du" => form("0HLPachkmsx", "", "-d --max-depth", Plain::Any),
        "df" => form("HPTahiklm", "", "", Plain::Any),
        "file" => form("Lbi", "--brief --mime --mime-type", "", Plain::Any),
        "which" => form("as", "", "", Plain::Any),
        "id" => form("Ggnru", "", "", Plain::Any),
        "uname" => form("amnoprsv", "", "", Plain::Nothing),
        "basename" | "dirname" => form("az", "", "-s", Plain::Any),
        "realpath" | "readlink" => form("efnqsz", "", "", Plain::Any),
        "sleep" => form("", "", "", Plain::Any),
        "ps" => form("AMSTXaefjlmruvwx", "", "-o -p -u", Plain::Any),
        "diff" => form(
            "0123456789BENabcdeinpqrstuwy",
            "--brief --color --recursive --unified",
            "-C -U -x --color --exclude --label --unified",
            Plain::Any,
        ),
        "cmp" => form("bls", "", "", Plain::Any),
        "sort" => form("MVbcdfghimnrsuz", "--reverse --unique", "-k -t", Plain::Any),
        "uniq" => form("Dcdiu", "", "-f -s -w", Plain::Nothing),
        "tree" => form("ACDFadfghinprstux", "", "-I -L -P", Plain::Any),
        "jq" => form("CMRSacejnrs", "", "", Plain::Any),
        "grep" | "egrep" | "fgrep" => form(
            "0123456789EFGHILPRZabchilnoqrsvwxyz",
            "--color --count --ignore-case --line-number --recursive",
            "-A -B -C -e -f -m --color --context --exclude --exclude-dir --include --max-count",
            Plain::Any,
        ),
        "rg" => form(
            "0123456789FHILNPSUabchilnopqsuvwx",
            "--count --files --files-with-matches --fixed-strings --heading --hidden \
             --ignore-case --json --line-number --multiline --no-heading --no-ignore --pcre2 \
             --smart-case --stats --vimgrep --word-regexp",
            "-A -B -C -M -T -d -e -g -j -m -t --after-context --before-context --color --context \
             --glob --max-count --max-depth --sort --type --type-not",
            Plain::Any,
        ),
        "find" => form(
            "",
            "-H -L -a -and -empty -not -o -or -print -print0 -prune",
            "-iname -ipath -maxdepth -mindepth -mmin -mtime -name -newer -path -regex -size -type",
            Plain::Any,
        ),
        _ => return None,
    })
}

/// Programs that build or test what stands in the folder.
fn builder(name: &str) -> Option<Form> {
    Some(match name {
        "just" => form("", "", "", Plain::Targets),
        "gradle" => form("q", "--info --offline --stacktrace", "", Plain::Targets),
        "mvn" => form("Boq", "", "", Plain::Targets),
        "pytest" => form("lqsvx", "", "-k -m --maxfail --tb", Plain::Any),
        "mypy" | "pyright" => form("", "--strict", "", Plain::Any),
        "tsc" => form("b", "--build --noEmit", "-p --project", Plain::Nothing),
        "eslint" => form("", "--quiet", "--ext --max-warnings", Plain::Any),
        "jest" => form("i", "--ci --runInBand", "-t --testNamePattern", Plain::Any),
        "vitest" => form("", "--run", "-t --testNamePattern", Plain::Any),
        _ => return None,
    })
}

fn git(verb: &str) -> Option<Form> {
    Some(match verb {
        "status" => form(
            "bnosuvz",
            "--branch --ignored --porcelain --short",
            "--porcelain --untracked-files",
            Plain::Any,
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
            Plain::Any,
        ),
        "blame" => form("CMbelstw", "", "-L", Plain::Any),
        "rev-parse" => form(
            "",
            "--abbrev-ref --git-common-dir --git-dir --is-inside-work-tree --short \
             --show-prefix --show-toplevel --symbolic-full-name --verify",
            "--short",
            Plain::Any,
        ),
        "ls-files" => form(
            "cdmostuz",
            "--cached --deleted --error-unmatch --exclude-standard --modified --others --stage",
            "",
            Plain::Any,
        ),
        "grep" => form(
            "EFGHIPcehilnqvw",
            "--cached --count",
            "-A -B -C",
            Plain::Any,
        ),
        "describe" => form("", "--always --dirty --long --tags", "--abbrev", Plain::Any),
        "shortlog" => form("ens", "", "", Plain::Any),
        "merge-base" => form("a", "--all --fork-point --is-ancestor", "", Plain::Any),
        "cat-file" => form("epst", "", "", Plain::Any),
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
        "build" | "test" | "vet" | "list" => form(
            "mvx",
            "-cover -json -race -short",
            "-count -run -timeout",
            Plain::Any,
        ),
        "version" => form("", "", "", Plain::Nothing),
        _ => return None,
    })
}

fn cargo(verb: &str, args: &[&str]) -> bool {
    let (own, passed) = match args.iter().position(|arg| *arg == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
    let flags = "--all --all-features --all-targets --benches --bins --doc --examples --frozen \
                 --keep-going --lib --locked --no-default-features --no-deps --no-fail-fast \
                 --no-run --offline --quiet --release --tests --verbose --workspace";
    let valued = "-F -j -p --bench --bin --example --exclude --features --jobs --message-format \
                  --package --profile --target --test";
    let with = |plain| form("qv", flags, valued, plain);
    let harness = form(
        "",
        "--exact --ignored --include-ignored --nocapture",
        "--skip --test-threads",
        Plain::Any,
    );
    match verb {
        "build" | "check" | "doc" => with(Plain::Nothing).fits(own) && passed.is_empty(),
        "clippy" => {
            with(Plain::Nothing).fits(own)
                && form("", "", "-A -D -F -W", Plain::Nothing).fits(passed)
        }
        "test" => with(Plain::Any).fits(own) && harness.fits(passed),
        "nextest" => {
            matches!(own, ["run" | "list", rest @ ..]
            if form("qv", flags, "-E -F -P -j -p --features --package --run-ignored", Plain::Any)
                .fits(rest))
                && harness.fits(passed)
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
            .fits(own)
                && passed.is_empty()
        }
        _ => false,
    }
}

/// A word that a program may take for an option: `-x`, and on Windows `/x`.
fn is_option(word: &str) -> bool {
    let windows = word
        .strip_prefix('/')
        .is_some_and(|rest| rest.len() == 1 || rest.chars().nth(1) == Some(':'));
    windows || (word.starts_with(['-', '+']) && word != "-")
}

impl Form {
    /// Whether every word of `args` is one this form names.
    fn fits(&self, args: &[&str]) -> bool {
        let named = |list: &str, option: &str| list.split_whitespace().any(|one| one == option);
        let mut plain = 0;
        let mut words = args.iter();
        while let Some(&word) = words.next() {
            if word == "--" {
                // Everything behind it is a file, which the other arms would refuse.
                let files: Vec<&str> = words.copied().collect();
                return matches!(self.plain, Plain::Any) && !files.iter().any(|f| is_option(f));
            }
            if !is_option(word) {
                plain += 1;
                let fits = match self.plain {
                    Plain::Any => true,
                    Plain::Nothing => false,
                    Plain::Targets => TARGETS.contains(&word),
                    Plain::Target => plain == 1 && TARGETS.contains(&word),
                };
                if !fits {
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
                // The value is a word of its own; one that looks like an option is not read.
                if words.next().is_none_or(|value| is_option(value)) {
                    return false;
                }
                continue;
            }
            let joined = if word.starts_with("--") {
                word.split_once('=')
                    .is_some_and(|(option, _)| named(self.valued, option))
            } else {
                word.get(..2)
                    .is_some_and(|option| named(self.valued, option))
                    || word
                        .split_once('=')
                        .is_some_and(|(option, _)| named(self.valued, option))
            };
            if !joined {
                return false;
            }
        }
        plain > 0 || !matches!(self.plain, Plain::Targets | Plain::Target)
    }
}
