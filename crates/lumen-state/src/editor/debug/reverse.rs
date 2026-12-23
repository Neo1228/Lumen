//! Requests the debug adapter sends to the editor: `runInTerminal` (start the debuggee in the
//! integrated terminal) and `startDebugging` (start a child session listed in the Debug panel).

use serde_json::{Value, json};

use super::State;
use super::config::quote;

/// The shell line for a `runInTerminal` request: `cd <cwd> && env K=V … program args…`.
pub(super) fn terminal_command_line(arguments: &Value) -> Result<String, String> {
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
        line.push_str(&format!("cd {} && ", quote(cwd)));
    }
    if let Some(env) = arguments["env"].as_object().filter(|e| !e.is_empty()) {
        line.push_str("env");
        for (key, value) in env {
            match value {
                Value::String(v) => line.push_str(&format!(" {}={}", quote(key), quote(v))),
                Value::Null => line.push_str(&format!(" -u {}", quote(key))),
                _ => {}
            }
        }
        line.push(' ');
    }
    let rendered: Vec<String> = words
        .iter()
        .map(|w| if shell { (*w).to_owned() } else { quote(w) })
        .collect();
    line.push_str(&rendered.join(" "));
    Ok(line)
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
        if let Some(client) = self.tools.debug.client.as_mut() {
            client.respond(seq, command, result);
        }
    }

    /// Type the command into the integrated terminal's shell (the shell starts when needed, and
    /// the terminal is shown beside the editor).
    fn debug_run_in_terminal(&mut self, arguments: &Value) -> Result<Value, String> {
        let line = terminal_command_line(arguments)?;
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
        self.tools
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
        let line = terminal_command_line(&json!({
            "args": ["./app", "two words", "it's"],
            "cwd": "/tmp/my dir",
            "env": {"A": "1", "B": null},
        }))
        .expect("line");
        assert_eq!(
            line,
            "cd '/tmp/my dir' && env A=1 -u B ./app 'two words' 'it'\\''s'"
        );
        let raw = terminal_command_line(&json!({
            "args": ["echo", "$HOME"], "argsCanBeInterpretedByShell": true,
        }))
        .expect("line");
        assert_eq!(raw, "echo $HOME");
        assert!(terminal_command_line(&json!({"args": []})).is_err());
    }
}
