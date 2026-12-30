//! What one hook run produced.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookOutcome {
    pub event: String,
    pub command: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub stdout: String,
    pub stderr: String,
}

impl HookOutcome {
    /// One line that names the command and why it failed.
    #[must_use]
    pub fn failure_line(&self) -> String {
        if self.cancelled {
            return format!("`{}` cancelled", self.command);
        }
        if self.timed_out {
            return format!("`{}` timed out", self.command);
        }
        let reason = self
            .stderr
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .or_else(|| {
                self.stdout
                    .lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty())
            })
            .unwrap_or("failed");
        let reason: String = reason.chars().take(120).collect();
        format!("`{}` {reason}", self.command)
    }
}
