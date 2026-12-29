//! CI log viewer of the Checks panel.

use lumen_integrations::forge::forge_for_cwd;
use lumen_terminal::terminal_store::strip_ansi;

use super::model::CheckLog;
use crate::State;

impl State {
    /// Read the log behind the check at `index` and show it in place of the list.
    pub fn open_check_log(&mut self, index: usize) {
        let checks = &mut self.forge.checks;
        let Some(check) = checks.items.get(index) else {
            return;
        };
        if !checks.can_log || check.url.is_empty() {
            return;
        }
        let url = check.url.clone();
        checks.log = Some(CheckLog {
            name: check.name.clone(),
            url: url.clone(),
            loading: true,
            ..CheckLog::default()
        });
        checks.log_generation = checks.log_generation.wrapping_add(1);
        let generation = checks.log_generation;
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge check log",
            move || -> Result<String, String> { forge_for_cwd(&cwd)?.check_log(&cwd, &url) },
            move |s, result| s.apply_check_log(generation, result),
        );
    }

    fn apply_check_log(&mut self, generation: u64, result: Result<String, String>) {
        if self.forge.checks.log_generation != generation {
            return;
        }
        let Some(log) = self.forge.checks.log.as_mut() else {
            return;
        };
        log.loading = false;
        match result {
            Ok(text) => log.lines = text.lines().map(clean_line).collect(),
            Err(err) => log.error = Some(lumen_i18n::error_text::localize(&err)),
        }
    }

    pub fn close_check_log(&mut self) {
        self.forge.checks.log = None;
    }

    /// Move the log view by `lines`; positive goes toward the start.
    pub fn scroll_check_log(&mut self, lines: isize) {
        if let Some(log) = self.forge.checks.log.as_mut() {
            let last = log.lines.len().saturating_sub(1);
            log.back = log.back.saturating_add_signed(lines).min(last);
        }
    }
}

/// A log line without terminal escapes or control characters.
fn clean_line(line: &str) -> String {
    strip_ansi(line)
        .replace('\t', "    ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_result_is_cleaned_scrolled_and_dropped_when_stale() {
        let dir = lumen_common::testutil::temp_dir("check-log");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.forge.checks.log = Some(CheckLog {
            loading: true,
            ..CheckLog::default()
        });
        state.apply_check_log(1, Ok("stale".into()));
        assert!(state.forge.checks.log.as_ref().is_some_and(|l| l.loading));
        state.apply_check_log(0, Ok("\u{1b}[31mred\u{1b}[0m\nlast".into()));
        state.scroll_check_log(10);
        let log = state.forge.checks.log.clone().unwrap_or_default();
        assert_eq!(log.lines, ["red", "last"]);
        assert_eq!(log.back, 1);
    }
}
