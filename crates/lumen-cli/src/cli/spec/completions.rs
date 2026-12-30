//! Shell completions.

use super::*;

/// A completion script for `shell` (`bash`, `zsh` or `fish`), generated from [`COMMANDS`].
pub(crate) fn completions(shell: &str) -> Result<String, CliError> {
    let top: Vec<&str> = {
        let mut words: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| !command.path.is_empty())
            .flat_map(|command| {
                let rest: &[&str] = if command.path.len() == 1 {
                    command.aliases
                } else {
                    &[]
                };
                std::iter::once(command.path[0]).chain(rest.iter().copied())
            })
            .filter(|word| !word.starts_with('-'))
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    };
    let parents: Vec<&str> = {
        let mut list: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| command.path.len() >= 2)
            .map(|command| command.path[0])
            .collect();
        list.sort_unstable();
        list.dedup();
        list
    };
    let subs = |parent: &str| -> Vec<&'static str> {
        let mut list: Vec<&'static str> = COMMANDS
            .iter()
            .filter(|command| command.path.len() == 2 && command.path[0] == parent)
            .map(|command| command.path[1])
            .collect();
        list.sort_unstable();
        list.dedup();
        list
    };
    let flags_of = |command: &Command| -> Vec<String> {
        let mut out: Vec<String> = command
            .flags
            .iter()
            .flat_map(|flag| std::iter::once(flag.long).chain(flag.short))
            .map(str::to_owned)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    match shell {
        "bash" => {
            let mut out = String::from(
                "# bash completion for lumen (generated: lumen completions bash)\n_lumen() {\n    local cur=\"${COMP_WORDS[COMP_CWORD]}\" cmd=\"${COMP_WORDS[1]}\" sub=\"${COMP_WORDS[2]}\"\n    if [ \"$COMP_CWORD\" -eq 1 ]; then\n",
            );
            out.push_str(&format!(
                "        COMPREPLY=($(compgen -W \"{}\" -- \"$cur\"))\n        return\n    fi\n",
                top.join(" ")
            ));
            out.push_str("    case \"$cmd $sub\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() == 2) {
                out.push_str(&format!(
                    "        \"{} {}\") COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    command.path[0],
                    command.path[1],
                    flags_of(command).join(" ")
                ));
            }
            out.push_str("    esac\n    case \"$cmd\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                let mut names: Vec<&str> = command
                    .path
                    .iter()
                    .chain(command.aliases)
                    .copied()
                    .collect();
                names.sort_unstable();
                names.dedup();
                let words = if command.path[0] == "completions" {
                    "bash zsh fish".to_owned()
                } else {
                    flags_of(command).join(" ")
                };
                out.push_str(&format!(
                    "        {}) COMPREPLY=($(compgen -W \"{words}\" -- \"$cur\")) ;;\n",
                    names.join("|")
                ));
            }
            for parent in &parents {
                if subs(parent).is_empty() {
                    continue;
                }
                out.push_str(&format!(
                    "        {parent}) [ \"$COMP_CWORD\" -eq 2 ] && COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    subs(parent).join(" ")
                ));
            }
            out.push_str("    esac\n    case \"$cmd $sub\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() > 2) {
                out.push_str(&format!(
                    "        \"{}\") COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    command.name(),
                    flags_of(command).join(" ")
                ));
            }
            out.push_str("    esac\n}\ncomplete -F _lumen lumen\n");
            Ok(out)
        }
        "zsh" => {
            let mut out = String::from(
                "#compdef lumen\n# zsh completion for lumen (generated: lumen completions zsh)\n_lumen() {\n    local -a commands\n    commands=(\n",
            );
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                out.push_str(&format!(
                    "        '{}:{}'\n",
                    command.path[0],
                    command.summary.replace('\'', "")
                ));
            }
            for parent in &parents {
                out.push_str(&format!("        '{parent}:{parent} commands'\n"));
            }
            out.push_str("    )\n    if (( CURRENT == 2 )); then _describe 'command' commands; return; fi\n    case \"${words[2]}${words[3]:+ ${words[3]}}\" in\n");
            for command in COMMANDS.iter().filter(|c| !c.flags.is_empty()) {
                out.push_str(&format!(
                    "        \"{}\"*) compadd -- {} ;;\n",
                    command.name(),
                    flags_of(command).join(" ")
                ));
            }
            for parent in &parents {
                out.push_str(&format!(
                    "        {parent}) compadd -- {} ;;\n",
                    subs(parent).join(" ")
                ));
            }
            out.push_str("    esac\n}\n_lumen \"$@\"\n");
            Ok(out)
        }
        "fish" => {
            let mut out = String::from(
                "# fish completion for lumen (generated: lumen completions fish)\ncomplete -c lumen -f\n",
            );
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                out.push_str(&format!(
                    "complete -c lumen -n '__fish_use_subcommand' -a '{}' -d '{}'\n",
                    command.path[0],
                    command.summary.replace('\'', "")
                ));
            }
            for parent in &parents {
                if !COMMANDS
                    .iter()
                    .any(|c| c.path.len() == 1 && c.path[0] == *parent)
                {
                    out.push_str(&format!(
                        "complete -c lumen -n '__fish_use_subcommand' -a '{parent}' -d '{parent} commands'\n"
                    ));
                }
                for sub in subs(parent) {
                    out.push_str(&format!("complete -c lumen -n '__fish_seen_subcommand_from {parent}; and not __fish_seen_subcommand_from {}' -a '{sub}'\n", subs(parent).join(" ")));
                }
            }
            for command in COMMANDS.iter().filter(|c| !c.flags.is_empty()) {
                let seen = command.path.join("; and __fish_seen_subcommand_from ");
                for flag in command.flags {
                    let long = flag.long.trim_start_matches("--");
                    let short = flag
                        .short
                        .map(|s| format!(" -s {}", s.trim_start_matches('-')))
                        .unwrap_or_default();
                    let takes = if flag.value.is_some() { " -r" } else { "" };
                    out.push_str(&format!(
                        "complete -c lumen -n '__fish_seen_subcommand_from {seen}' -l {long}{short}{takes} -d '{}'\n",
                        flag.help.replace('\'', "")
                    ));
                }
            }
            Ok(out)
        }
        other => Err(invalid_argument(format!(
            "unknown shell '{other}' (expected bash, zsh or fish)"
        ))),
    }
}
