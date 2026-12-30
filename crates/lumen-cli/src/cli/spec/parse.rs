//! Argument parsing and suggestions.

use super::*;

/// Result of [`parse`].
#[derive(Debug, Default)]
pub(crate) struct Parsed {
    pub(crate) switches: Vec<&'static str>,
    pub(crate) values: Vec<(&'static str, String)>,
    pub(crate) positionals: Vec<String>,
}

/// Parse `args` against `command`. `--flag value`, `--flag=value`, short forms, and `--` (everything after
/// it is positional, even when it starts with `-`). `--json` and `--help`/`-h` are global flags accepted by
/// every command. An unknown flag, a flag missing its value and a switch given a value are usage errors
/// (`error: invalid_argument: ...`, exit code 1).
pub(crate) fn parse(command: &Command, args: &[String]) -> Result<Parsed, CliError> {
    let mut parsed = Parsed::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        index += 1;
        if arg == "--" {
            parsed.positionals.extend(args[index..].iter().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            parsed.positionals.push(arg.to_owned());
            continue;
        }
        let (spelling, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg, None),
        };
        let flag = command.flag(spelling).or(match spelling {
            "--json" => Some(&GLOBAL_JSON),
            "--help" | "-h" => Some(&GLOBAL_HELP),
            _ => None,
        });
        let Some(flag) = flag else {
            let mut valid: Vec<String> = command
                .flags
                .iter()
                .map(|flag| flag.long.trim_start_matches('-').to_owned())
                .chain(["json".to_owned(), "help".to_owned()])
                .collect();
            valid.sort();
            valid.dedup();
            let typed = spelling.trim_start_matches('-');
            let suggestions = suggest_names(typed, &valid);
            let mut next_steps: Vec<String> = Vec::new();
            if !suggestions.is_empty() {
                let names: Vec<String> =
                    suggestions.iter().map(|name| format!("--{name}")).collect();
                next_steps.push(format!("Did you mean: {}", names.join(", ")));
            }
            let flags: Vec<String> = valid.iter().map(|name| format!("--{name}")).collect();
            next_steps.push(format!("Valid flags: {}", flags.join(", ")));
            let data = serde_json::json!({
                "validFlags": valid,
                "suggestions": suggestions,
                "nextSteps": next_steps,
            });
            return Err(invalid_argument(format!(
                "Unknown flag {spelling} for command: {}",
                command.name()
            ))
            .with_data(data));
        };
        match (flag.value, inline) {
            (None, None) => parsed.switches.push(flag.long),
            (None, Some("false")) => {}
            (None, Some(_)) => {
                return Err(invalid_argument(format!(
                    "{} does not take a value.",
                    flag.long
                )));
            }
            (Some(_), Some(value)) => parsed.values.push((flag.long, value.to_owned())),
            (Some(_), None) => {
                let Some(value) = args.get(index).filter(|next| !next.starts_with("--")) else {
                    return Err(invalid_argument(format!(
                        "Flag {} requires a value.",
                        flag.long
                    )));
                };
                index += 1;
                parsed.values.push((flag.long, value.clone()));
            }
        }
    }
    Ok(parsed)
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let saved = row[j + 1];
            row[j + 1] = if ca == cb {
                previous
            } else {
                1 + previous.min(row[j]).min(row[j + 1])
            };
            previous = saved;
        }
    }
    row[b.len()]
}

/// Ranked suggestions within edit distance 3, sorted by distance then label (reference policy).
pub(crate) fn suggest_names(input: &str, candidates: &[String]) -> Vec<String> {
    let mut scored: Vec<(usize, &str)> = candidates
        .iter()
        .map(|candidate| (edit_distance(input, candidate), candidate.as_str()))
        .filter(|(distance, _)| *distance > 0 && *distance <= 3)
        .collect();
    scored.sort_by(|(da, a), (db, b)| da.cmp(db).then_with(|| a.cmp(b)));
    scored
        .into_iter()
        .take(3)
        .map(|(_, label)| label.to_owned())
        .collect()
}

/// Up to three suggested command paths for an unknown word or path.
pub(crate) fn command_suggestions(words: &[String]) -> Vec<String> {
    let joined = words.join(" ");
    let mut names: Vec<String> = Vec::new();
    for command in COMMANDS.iter() {
        if command.path.len() < words.len() {
            continue;
        }
        let candidate = if words.len() == 1 {
            command.path[0].to_owned()
        } else {
            command.path[..words.len()].join(" ")
        };
        if !names.contains(&candidate) {
            names.push(candidate);
        }
    }
    suggest_names(&joined, &names)
}

/// Build the coded unknown-command failure with suggestions and next steps.
pub(crate) fn unknown_command_error(words: &[String]) -> CliError {
    let joined = words.join(" ");
    let suggestions = command_suggestions(words);
    let next_steps: Vec<String> = if suggestions.is_empty() {
        Vec::new()
    } else {
        let names: Vec<String> = suggestions
            .iter()
            .map(|name| format!("lumen {name}"))
            .collect();
        vec![format!("Did you mean: {}", names.join(", "))]
    };
    let data = serde_json::json!({
        "suggestions": suggestions,
        "nextSteps": next_steps,
    });
    invalid_argument(format!("Unknown command: {joined}")).with_data(data)
}

impl Parsed {
    pub(crate) fn prepend_positional(&mut self, word: &str) {
        self.positionals.insert(0, word.to_owned());
    }

    pub(crate) fn has(&self, long: &str) -> bool {
        self.switches.contains(&long)
    }

    pub(crate) fn value(&self, long: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(name, _)| *name == long)
            .map(|(_, value)| value.as_str())
    }

    /// Every value given for a repeatable flag, in order.
    pub(crate) fn values(&self, long: &str) -> Vec<&str> {
        self.values
            .iter()
            .filter(|(name, _)| *name == long)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}
