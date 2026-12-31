//! Whether a command line means exactly the words it shows. This reads a small part of the shell
//! language and answers "cannot tell" for everything else, so a quote, escape, variable,
//! substitution, pattern, redirection, group or line break is never guessed at.

use lumen_common::visible::has_hidden;

/// Characters, besides letters and digits, that stand for themselves or separate commands.
const PLAIN: &str = " \t-_./:,=+@&|;";

/// Words that run other text or open a compound command when they come first.
const NOT_A_PROGRAM: [&str; 20] = [
    ".", "case", "coproc", "do", "done", "elif", "else", "esac", "eval", "exec", "fi", "for",
    "function", "if", "select", "source", "then", "trap", "until", "while",
];

/// Whether `script` is one or more commands of literal words joined by `;`, `&&`, `||` or `|`.
pub(super) fn is_plain(script: &str) -> bool {
    let script = unwrapped(script.trim());
    // Some letters show as nothing or as a space.
    !has_hidden(script)
        && script
            .chars()
            .all(|c| c.is_alphanumeric() || PLAIN.contains(c))
        && script
            .split(';')
            .flat_map(|part| part.split("||"))
            .flat_map(|part| part.split("&&"))
            .flat_map(|part| part.split('|'))
            .all(is_plain_command)
}

fn is_plain_command(command: &str) -> bool {
    let mut words = command.split([' ', '\t']).filter(|word| !word.is_empty());
    // A first word with `=` sets a variable for what follows.
    let program = words
        .next()
        .is_some_and(|first| !first.contains(['=', '&']) && !NOT_A_PROGRAM.contains(&first));
    // `=name` is replaced by a path in zsh; a lone `&` runs in the background.
    program && words.all(|word| !word.starts_with('=') && !word.contains('&'))
}

/// The script of `<shell> -lc '…'`, the form some agents show their commands in.
fn unwrapped(script: &str) -> &str {
    let Some((shell, rest)) = script.split_once(' ') else {
        return script;
    };
    let shell = shell
        .strip_prefix("/usr/bin/")
        .or_else(|| shell.strip_prefix("/bin/"))
        .unwrap_or(shell);
    if !matches!(shell, "sh" | "bash" | "zsh") {
        return script;
    }
    rest.strip_prefix("-lc ")
        .or_else(|| rest.strip_prefix("-c "))
        .and_then(|quoted| quoted.strip_prefix('\'')?.strip_suffix('\''))
        .unwrap_or(script)
}

#[cfg(test)]
mod tests {
    use super::is_plain;

    #[test]
    fn literal_words_and_their_joins_are_plain() {
        for script in [
            "ls",
            "cargo test --offline -p lumen-common",
            "git log -n 5 --author=me@host",
            "cd crates && cargo build; ls target | wc -l || true",
            "/usr/bin/make -C sub V=1",
            "/bin/zsh -lc 'cargo test'",
            "bash -c 'git status && git diff --stat'",
            "cat 문서.md",
            "cat 資料/設計書.txt 说明.md メモ.rs",
        ] {
            assert!(is_plain(script), "{script}");
        }
    }

    #[test]
    fn everything_else_cannot_be_told() {
        for script in [
            // Quoting and escapes.
            "echo 'a'",
            "echo \"a\"",
            "r\"\"m x",
            "'r'm x",
            "\\rm x",
            "echo a\\ b",
            "$'rm' x",
            "echo ‘a’ \"",
            // Expansion and patterns.
            "echo $HOME",
            "r=rm; $r x",
            "${IFS}rm",
            "{rm,-rf,x}",
            "ls *.rs",
            "ls a?",
            "ls [ab]",
            "cat ~/x",
            "=ls",
            "ls =rm",
            "echo %PATH%",
            "echo ^& x",
            "echo !!",
            // Substitution, also nested.
            "echo $(ls)",
            "echo $(echo $(rm x))",
            "echo `ls`",
            "echo \"$(echo `rm x`)\"",
            "cat <(ls)",
            "echo $((1+1))",
            // Redirection, background, groups and more than one line.
            "ls > out",
            "ls 2>&1",
            "cat < in",
            "cat <<EOF",
            "ls |& cat",
            "ls & rm x",
            "ls &",
            "(ls)",
            "ls\nrm x",
            "ls # rm",
            "ls\u{a0}-l",
            "ls a\u{3164}b",
            "ls\u{115f}rm x",
            "cat a\u{ffa0}",
            // Assignments, keywords and words that run other text.
            "FOO=1 ls",
            "eval ls",
            ". env",
            "source env",
            "if true",
            "until true",
            "ls; then rm x",
            // Missing commands.
            "",
            "ls;",
            "ls &&",
            "| ls",
            "ls ;; ls",
            "ls ||| ls",
            "ls &&& ls",
            // A wrapper whose script is not literal.
            "bash -lc 'echo $(ls)'",
            "bash -lc \"ls\"",
            "bash -lc 'a' 'b'",
            "sh -lc 'ls' > out",
        ] {
            assert!(!is_plain(script), "{script:?}");
        }
    }
}
