//! Requests the debug adapter sends to the editor: `runInTerminal` (start the debuggee in the
//! integrated terminal) and `startDebugging` (start a child session listed in the Debug panel).

use serde_json::{Value, json};

use super::State;
use super::shell_line::Dialect;

/// The shell line for a `runInTerminal` request: change to the working folder, set the
/// environment and run the program, in the terminal shell's own syntax.
pub(super) fn terminal_command_line(arguments: &Value, dialect: Dialect) -> Result<String, String> {
    let words: Vec<&str> = arguments["args"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if words.is_empty() {
        return Err(crate::i18n::tr(
            "korean.msg.runinterminal_without_a_command",
        ));
    }
    let shell = arguments["argsCanBeInterpretedByShell"].as_bool() == Some(true);
    let mut line = String::new();
    if let Some(cwd) = arguments["cwd"].as_str().filter(|c| !c.is_empty()) {
        line.push_str(&dialect.enter(cwd));
    }
    if let Some(env) = arguments["env"].as_object().filter(|e| !e.is_empty()) {
        push_environment(&mut line, env, dialect);
    }
    let rendered: Vec<String> = words
        .iter()
        .map(|w| {
            if shell {
                (*w).to_owned()
            } else {
                dialect.quote(w)
            }
        })
        .collect();
    line.push_str(&dialect.invoke(&rendered));
    Ok(line)
}

/// Set (or, for `null`, remove) variables ahead of the program. `env` scopes them to it; `cmd`
/// and PowerShell have no such form, so there they stay set in that terminal.
fn push_environment(line: &mut String, env: &serde_json::Map<String, Value>, dialect: Dialect) {
    if dialect == Dialect::Posix {
        line.push_str("env");
    }
    for (key, value) in env {
        let value = match value {
            Value::String(v) => Some(v.as_str()),
            Value::Null => None,
            _ => continue,
        };
        match (dialect, value) {
            (Dialect::Posix, Some(v)) => {
                line.push_str(&format!(" {}={}", dialect.quote(key), dialect.quote(v)));
            }
            (Dialect::Posix, None) => line.push_str(&format!(" -u {}", dialect.quote(key))),
            // `set "K=V"` keeps spaces and `&` in the value; a quote cannot be carried.
            (Dialect::Cmd, v) => {
                let v = v.unwrap_or_default().replace('"', "");
                line.push_str(&format!("set \"{key}={v}\" && "));
            }
            (Dialect::PowerShell, Some(v)) => {
                line.push_str(&format!("${{env:{key}}} = '{}'; ", v.replace('\'', "''")));
            }
            (Dialect::PowerShell, None) => {
                line.push_str(&format!("${{env:{key}}} = $null; "));
            }
        }
    }
    if dialect == Dialect::Posix {
        line.push(' ');
    }
}

impl State {
    pub(super) fn debug_reverse_request(&mut self, seq: i64, command: &str, arguments: &Value) {
        let result = match command {
            "runInTerminal" => self.debug_run_in_terminal(arguments),
            "startDebugging" => self.debug_start_child_request(arguments),
            other => Err(crate::i18n::tr_with(
                "korean.msg.is_not_supported_by_this_client",
                &[("other", &other)],
            )),
        };
        if let Some(client) = self.code.tools.debug.client.as_mut() {
            client.respond(seq, command, result);
        }
    }

    /// Type the command into the integrated terminal's shell (the shell starts when needed, and
    /// the terminal is shown beside the editor).
    fn debug_run_in_terminal(&mut self, arguments: &Value) -> Result<Value, String> {
        let line = terminal_command_line(arguments, self.terminal_dialect())?;
        if !self.ensure_terminal_session() {
            return Err(crate::i18n::tr(
                "korean.msg.the_integrated_terminal_could_not_start",
            ));
        }
        if !self.terminal_visible_live() {
            self.toggle_split_terminal();
        }
        self.terminal_leave_remote();
        self.terminal_send(format!("{line}\r").as_bytes());
        self.code
            .tools
            .debug
            .log(format!("running in the terminal: {line}"));
        Ok(json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_line_quotes_words_and_sets_the_environment() {
        let request = json!({
            "args": ["./app", "two words", "it's"],
            "cwd": "/tmp/my dir",
            "env": {"A": "1", "B": null},
        });
        let line = terminal_command_line(&request, Dialect::Posix).expect("line");
        assert_eq!(
            line,
            "cd '/tmp/my dir' && env A=1 -u B ./app 'two words' 'it'\\''s'"
        );
        assert_eq!(
            terminal_command_line(&request, Dialect::Cmd).expect("line"),
            "cd /d \"/tmp/my dir\" && set \"A=1\" && set \"B=\" && ./app \"two words\" \"it's\""
        );
        assert_eq!(
            terminal_command_line(&request, Dialect::PowerShell).expect("line"),
            "Set-Location -ErrorAction Stop -LiteralPath '/tmp/my dir'; ${env:A} = '1'; \
             ${env:B} = $null; ./app 'two words' 'it''s'"
        );
        let raw = terminal_command_line(
            &json!({"args": ["echo", "$HOME"], "argsCanBeInterpretedByShell": true}),
            Dialect::Posix,
        )
        .expect("line");
        assert_eq!(raw, "echo $HOME");
        assert!(terminal_command_line(&json!({"args": []}), Dialect::Posix).is_err());
    }
}
