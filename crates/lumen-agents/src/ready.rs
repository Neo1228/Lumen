//! When does a started TUI accept pasted text? Judged from a snapshot of the terminal screen,
//! polled by the caller, so no byte stream tap is needed.
//!
//! Output silence alone is a poor signal (some TUIs animate forever, a shell prompt is quiet
//! too), so each agent with a known composer has a marker: a glyph or row pattern that its
//! start-up menus (trust, theme, sign-in) never draw. Agents with a marker also fall back to a
//! longer quiet window, and every wait is bounded by the spec's timeout.

use crate::spec::ReadySignal;

/// Quiet time after bracketed paste was enabled that counts as ready for the plain signal.
pub const QUIET_MS: u64 = 500;
/// Quiet time that stands in for a marker an agent build does not draw.
pub const MARKER_FALLBACK_QUIET_MS: u64 = 1_500;
/// A cursor that stays shown this long (OpenCode without its agent row) counts as ready.
pub const OPENCODE_ROW_GRACE_MS: u64 = 5_000;
/// Quiet time after the cursor is shown again.
const CURSOR_QUIET_MS: u64 = 150;

/// What the screen looks like right now.
#[derive(Clone, Copy, Debug)]
pub struct Screen<'a> {
    /// DECSET 2004 is on.
    pub bracketed_paste: bool,
    /// The alternate screen is active.
    pub alt_screen: bool,
    pub cursor_visible: bool,
    /// Visible rows, top to bottom (trailing blanks allowed).
    pub rows: &'a [String],
    /// Milliseconds since the last output byte.
    pub quiet_ms: u64,
    /// Milliseconds since the agent started.
    pub elapsed_ms: u64,
}

/// The state of a wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Waiting,
    Ready,
    /// The deadline passed: deliver anyway.
    TimedOut,
}

/// Judge `signal` on `screen`, giving up after `timeout_ms`.
#[must_use]
pub fn check(signal: ReadySignal, screen: &Screen<'_>, timeout_ms: u32) -> Readiness {
    if is_ready(signal, screen) {
        Readiness::Ready
    } else if screen.elapsed_ms >= u64::from(timeout_ms) {
        Readiness::TimedOut
    } else {
        Readiness::Waiting
    }
}

fn any_row(screen: &Screen<'_>, test: impl Fn(&str) -> bool) -> bool {
    screen.rows.iter().any(|row| test(row))
}

fn fallback(screen: &Screen<'_>) -> bool {
    screen.bracketed_paste && screen.quiet_ms >= MARKER_FALLBACK_QUIET_MS
}

fn is_rule(row: &str) -> bool {
    row.trim().chars().filter(|c| *c == '─').count() >= 8
}

/// Whether `signal` holds on `screen` (without the timeout).
#[must_use]
pub fn is_ready(signal: ReadySignal, screen: &Screen<'_>) -> bool {
    match signal {
        ReadySignal::RenderQuietAfterBracketedPaste => {
            screen.bracketed_paste && screen.quiet_ms >= QUIET_MS
        }
        ReadySignal::RenderCursorAfterBracketedPaste => {
            screen.bracketed_paste && screen.cursor_visible && screen.quiet_ms >= CURSOR_QUIET_MS
        }
        ReadySignal::CodexComposerPrompt => {
            screen.bracketed_paste && any_row(screen, |row| row.trim_start().starts_with('›'))
        }
        // `❯` also appears in shell prompts: on the alternate screen only; inline builds use quiet.
        ReadySignal::GrokComposerPrompt | ReadySignal::DshComposerPrompt => {
            (screen.alt_screen && any_row(screen, |row| row.contains('❯')))
                || (!screen.alt_screen && fallback(screen))
        }
        // The prompt indicator is `❯` + NBSP; start-up menus draw `❯` before a cursor move.
        ReadySignal::ClaudeComposerPrompt => {
            any_row(screen, |row| row.contains("❯\u{a0}")) || fallback(screen)
        }
        // Round corner of the composer; shell prompts draw it too, so alt screen or quiet.
        ReadySignal::ZcodeComposerPrompt => {
            (screen.alt_screen && any_row(screen, |row| row.contains('╭'))) || fallback(screen)
        }
        // No quiet fallback: the shell prompt's paste mode would arm it before the agent starts.
        ReadySignal::AntigravityComposerPrompt => {
            screen.bracketed_paste
                && (any_row(screen, |row| row.contains("? for shortcuts"))
                    || antigravity_composer_rows(screen.rows))
        }
        // A rule row, then `❯` in column one. The trust menu's `❯ 1. Yes` never follows a rule.
        ReadySignal::CopilotComposerPrompt => {
            (screen.alt_screen
                && screen
                    .rows
                    .windows(2)
                    .any(|pair| is_rule(&pair[0]) && pair[1].starts_with('❯')))
                || fallback(screen)
        }
        // The agent/model row (`·`) sits directly above the box's bottom-left corner (`╹`).
        ReadySignal::OpencodeAgentRow => {
            let live = screen.alt_screen && screen.bracketed_paste && screen.cursor_visible;
            live && (screen
                .rows
                .windows(2)
                .any(|pair| pair[0].contains('·') && pair[1].contains('╹'))
                || screen.quiet_ms >= OPENCODE_ROW_GRACE_MS)
        }
    }
}

/// Rule row, a `>` row, rule row: the composer after a custom status line replaced the hint.
fn antigravity_composer_rows(rows: &[String]) -> bool {
    rows.windows(3)
        .any(|w| is_rule(&w[0]) && w[1].trim_start().starts_with('>') && is_rule(&w[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen<'a>(rows: &'a [String]) -> Screen<'a> {
        Screen {
            bracketed_paste: true,
            alt_screen: false,
            cursor_visible: true,
            rows,
            quiet_ms: 0,
            elapsed_ms: 0,
        }
    }

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn quiet_signal_needs_paste_mode_and_silence() {
        let r = rows(&[]);
        let mut s = screen(&r);
        assert!(!is_ready(ReadySignal::RenderQuietAfterBracketedPaste, &s));
        s.quiet_ms = QUIET_MS;
        assert!(is_ready(ReadySignal::RenderQuietAfterBracketedPaste, &s));
        s.bracketed_paste = false;
        assert!(!is_ready(ReadySignal::RenderQuietAfterBracketedPaste, &s));
    }

    #[test]
    fn claude_marker_is_the_nbsp_prompt_not_the_trust_menu() {
        let menu = rows(&["Do you trust this folder?", "❯ 1. Yes, proceed"]);
        assert!(!is_ready(ReadySignal::ClaudeComposerPrompt, &screen(&menu)));
        let composer = rows(&["╭──╮", "│ ❯\u{a0}  │"]);
        assert!(is_ready(
            ReadySignal::ClaudeComposerPrompt,
            &screen(&composer)
        ));
        // A build that draws neither falls back to a long quiet window.
        let mut s = screen(&menu);
        s.quiet_ms = MARKER_FALLBACK_QUIET_MS;
        assert!(is_ready(ReadySignal::ClaudeComposerPrompt, &s));
    }

    #[test]
    fn grok_marker_counts_only_on_the_alternate_screen() {
        let r = rows(&["user@host ~ ❯ grok"]);
        let mut s = screen(&r);
        assert!(!is_ready(ReadySignal::GrokComposerPrompt, &s));
        s.alt_screen = true;
        assert!(is_ready(ReadySignal::GrokComposerPrompt, &s));
    }

    #[test]
    fn antigravity_reads_hint_or_rule_framed_composer() {
        let hint = rows(&["? for shortcuts"]);
        assert!(is_ready(
            ReadySignal::AntigravityComposerPrompt,
            &screen(&hint)
        ));
        let framed = rows(&["────────────", "> ", "────────────"]);
        assert!(is_ready(
            ReadySignal::AntigravityComposerPrompt,
            &screen(&framed)
        ));
        let shell = rows(&["~ % agy"]);
        let mut s = screen(&shell);
        s.quiet_ms = 60_000;
        assert!(!is_ready(ReadySignal::AntigravityComposerPrompt, &s));
    }

    #[test]
    fn copilot_wants_a_rule_then_the_prompt_in_column_one() {
        let menu = rows(&["│ ❯ 1. Yes │"]);
        let mut s = screen(&menu);
        s.alt_screen = true;
        assert!(!is_ready(ReadySignal::CopilotComposerPrompt, &s));
        let composer = rows(&["────────────────", "❯ "]);
        let mut s = screen(&composer);
        s.alt_screen = true;
        assert!(is_ready(ReadySignal::CopilotComposerPrompt, &s));
    }

    #[test]
    fn opencode_needs_the_agent_row_above_the_box_corner() {
        let loading = rows(&["", "╹▀▀▀"]);
        let mut s = screen(&loading);
        s.alt_screen = true;
        assert!(!is_ready(ReadySignal::OpencodeAgentRow, &s));
        let loaded = rows(&["  build · gpt-5", "╹▀▀▀"]);
        let mut s = screen(&loaded);
        s.alt_screen = true;
        assert!(is_ready(ReadySignal::OpencodeAgentRow, &s));
        // Narrow panes omit the row: the box alone is enough after a grace.
        let mut s = screen(&loading);
        s.alt_screen = true;
        s.quiet_ms = OPENCODE_ROW_GRACE_MS;
        assert!(is_ready(ReadySignal::OpencodeAgentRow, &s));
    }

    #[test]
    fn check_times_out() {
        let r = rows(&[]);
        let mut s = screen(&r);
        assert_eq!(
            check(ReadySignal::CodexComposerPrompt, &s, 8_000),
            Readiness::Waiting
        );
        s.elapsed_ms = 8_000;
        assert_eq!(
            check(ReadySignal::CodexComposerPrompt, &s, 8_000),
            Readiness::TimedOut
        );
        let composer = rows(&["› "]);
        let s = screen(&composer);
        assert_eq!(
            check(ReadySignal::CodexComposerPrompt, &s, 8_000),
            Readiness::Ready
        );
    }
}
