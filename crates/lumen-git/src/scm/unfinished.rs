//! What a stopped rebase would still run.

use std::path::Path;
use std::time::Duration;

use super::git_text;
use crate::GitError;

/// Refuse to go on with the rebase in `root` while its list of steps holds commands to run.
/// Lumen never writes any, so somebody else did: the person in a terminal, or a command of an
/// agent that wants them to run outside the sandbox. The refusal names them.
///
/// # Errors
/// There are such lines, or the list cannot be read.
pub fn refuse_foreign_commands(root: &Path, timeout: Duration) -> Result<(), GitError> {
    let args = ["rev-parse", "--git-path", "rebase-merge/git-rebase-todo"];
    let named = git_text(root, &args, timeout)?;
    let list = root.join(named.trim_end_matches(['\n', '\r']));
    let text = match std::fs::read(&list) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(GitError::Local(format!("{}: {err}", list.display()))),
    };
    let found = commands(&text);
    if found.is_empty() {
        return Ok(());
    }
    Err(GitError::Local(lumen_i18n::tr_with(
        "git.depth.rebase_runs",
        &[("commands", &found.join("\n"))],
    )))
}

/// The commands of the `exec` lines, which git also reads in their short form.
fn commands(list: &str) -> Vec<String> {
    list.lines()
        .map(str::trim_start)
        .filter_map(|line| {
            let (word, rest) = line.split_once(char::is_whitespace)?;
            matches!(word, "exec" | "x").then(|| rest.trim().to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_spellings_are_found_and_nothing_else() {
        let list = "pick 1234 exec a\nexec ./one --x\n  x two\nx\tthree\n# exec no\nreword 1 x\n";
        assert_eq!(commands(list), ["./one --x", "two", "three"]);
    }
}
