//! What runs first inside the sandbox: the command's own variables are set there, and on macOS
//! everything the command started is ended with it.
//!
//! A variable set on the sandbox helper acts outside the sandbox: `LD_PRELOAD` has the dynamic
//! linker of `bwrap` load a file the command wrote. So the helper gets each variable of the
//! command under a name of Lumen's, which no program knows, and the system's shell inside gives
//! it its own name back.
//!
//! Linux ends a command's processes with its process namespace. macOS has none, and a process
//! that left the command's group and was orphaned is in no list a parent can read. Seatbelt does
//! know: the profile lets a process signal only those of its own sandbox, a copy of the sandbox
//! being another one. So the shell stays, and once the command has ended it kills everything it
//! may signal. That takes the shell with it: how the command ended it says before, to a second
//! shell outside, which ends the same way.

use std::ffi::{OsStr, OsString};
use std::process::Command;

/// Names of the variables on the helper, a number after each.
const CARRIED: &str = "LUMEN_INSIDE_";
/// Names that stay on the helper: Lumen's own, by which it finds its processes again.
const OWN: &str = "LUMEN_";
/// What `$0` of the two shells is on macOS, by which [`sweeps`] knows them.
const SWEEPER: &str = "lumen-sweep";

/// Give the variables their names back. A value with a line break stays whole: nothing splits it.
const SET: &str = r#"n=0
while eval "[ -n \"\${LUMEN_INSIDE_$n+x}\" ]"; do
  eval "v=\$LUMEN_INSIDE_$n"
  unset "LUMEN_INSIDE_$n"
  export "$v"
  n=$((n+1))
done
unset n v
"#;

/// Start the command and, when it has ended, say how on descriptor 8 and end everything in the
/// sandbox. The first line makes sure that the sandbox holds signals back: the shell outside,
/// which started this, must be out of reach.
const SWEEP: &str = r#"if [ "$PPID" -le 1 ] || kill -0 "$PPID" 2>/dev/null; then
  echo 'the sandbox does not hold signals back, so the command did not run' >&2
  exit 126
fi
trap : TERM INT HUP
exec 9>&2 2>/dev/null
"$@" 2>&9 9>&- 8>&-
echo "$?" >&8
kill -KILL -1
"#;

/// Outside: start the sandbox helper, and end as the shell inside said its command did. Without
/// its word the command was killed.
#[cfg(target_os = "macos")]
const OUTSIDE: &str = r#"trap : TERM INT HUP
exec 7>&1 6>&2 2>/dev/null
s=$("$@" 8>&1 >&7 2>&6 7>&- 6>&-)
case $s in
  ''|*[!0-9]*) exit 137 ;;
esac
exit "$s"
"#;

/// The program and arguments that start `helper`, the sandbox helper of macOS, and take its
/// answer. What follows is given to the helper.
#[cfg(target_os = "macos")]
pub(super) fn around(helper: &str) -> (std::path::PathBuf, Vec<OsString>) {
    let args = ["-c", OUTSIDE, SWEEPER, helper].map(OsString::from);
    ("/bin/sh".into(), args.into())
}

/// The program and arguments that start `program args` inside the sandbox.
pub(super) fn wrap(program: &OsStr, args: &[OsString]) -> Vec<OsString> {
    let (script, name) = if cfg!(target_os = "macos") {
        (format!("{SET}{SWEEP}"), SWEEPER)
    } else {
        (format!("{SET}exec \"$@\"\n"), "sh")
    };
    let mut all: Vec<OsString> = vec!["/bin/sh".into(), "-c".into(), script.into(), name.into()];
    all.push(program.to_owned());
    all.extend_from_slice(args);
    all
}

/// Move every variable set on `command`, a sandbox helper, to the inside.
pub(super) fn carry(command: &mut Command) {
    let set: Vec<(OsString, OsString)> = command
        .get_envs()
        .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
        .filter(|(name, _)| !name.to_string_lossy().starts_with(OWN))
        .collect();
    let mut at = 0;
    for (name, value) in set {
        command.env_remove(&name);
        // The shell stops at a name it cannot set.
        if !is_identifier(&name) {
            continue;
        }
        let mut entry = name;
        entry.push("=");
        entry.push(value);
        command.env(format!("{CARRIED}{at}"), entry);
        at += 1;
    }
    // One more would be read if Lumen itself was started with such a name.
    command.env_remove(format!("{CARRIED}{at}"));
}

fn is_identifier(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        !name.starts_with(|c: char| c.is_ascii_digit())
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Whether the command line `line` is that of a shell that ends what a command left.
#[cfg(target_os = "macos")]
pub(crate) fn sweeps(line: &str) -> bool {
    line.contains(SWEEPER)
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn no_variable_of_the_command_acts_on_the_helper() {
        let mut command = crate::proc::command("/usr/bin/true");
        command
            .env("LD_PRELOAD", "x")
            .env("PATH", "/bin")
            .env("-u", "y")
            .env("LUMEN_TASK_ID", "own");
        carry(&mut command);
        let left: Vec<(String, Option<String>)> = command
            .get_envs()
            .map(|(name, value)| {
                let text = |text: &OsStr| text.to_string_lossy().into_owned();
                (text(name), value.map(text))
            })
            .collect();
        let set: Vec<&str> = left
            .iter()
            .filter(|(_, value)| value.is_some())
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(set, ["LUMEN_INSIDE_0", "LUMEN_INSIDE_1", "LUMEN_TASK_ID"]);
        for name in ["LD_PRELOAD", "PATH", "-u"] {
            assert!(left.contains(&(name.to_owned(), None)), "{name}");
        }
    }

    #[test]
    fn the_shell_inside_gives_the_variables_their_names_and_values_back() {
        let value = "a \"b\" $HOME `id`\nsecond 'line' = \\n";
        let mut command = crate::proc::command("/bin/sh");
        let show = r#"printf '%s|%s|%s' "$VALUE" "$EMPTY" "${LUMEN_INSIDE_0-gone}""#;
        command.args(["-c", &format!("{SET}exec \"$@\"\n"), "sh"]);
        command.args(["/bin/sh", "-c", show]);
        command.env("VALUE", value).env("EMPTY", "");
        carry(&mut command);
        let out = command.output().expect("sh");
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(said, format!("{value}||gone"));
    }
}
