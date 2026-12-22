//! Predictive local echo for remote terminals.
//!
//! A shell on the far side of a slow link echoes a typed key after one round trip. The predictor
//! draws that echo at once, marked (underlined or dimmed) until the real screen confirms it:
//!
//! * a printable ASCII key is predicted at the cursor and the cursor moves one cell right;
//! * Backspace removes the last unconfirmed prediction, or predicts the erase of the cell left of
//!   the cursor;
//! * every other input (Enter, Tab, control keys, escape sequences, pastes) is a boundary: all
//!   predictions are dropped, because the program is about to redraw in a way nobody can guess.
//!
//! The screen is the authority. After output, the pending predictions are matched against the
//! real cursor and the real cells of the row: a confirmed prefix is dropped and its latency
//! feeds a smoothed round-trip time; a screen that moved somewhere else, or no echo within a
//! deadline derived from that round-trip time, drops everything (a password prompt, a program
//! that does not echo). Drawing is *tentative* after every drop: predictions are tracked but not
//! shown until one of them has been confirmed, so a hidden password never flashes on screen.
//!
//! In `Auto` mode predictions are shown only while the link is slow (smoothed round trip of 30 ms
//! or more, left again below 20 ms after four fast echoes); `Always` shows them whenever the
//! terminal is remote. The alternate screen (editors, pagers) is never predicted.
//!
//! The policy follows the reference app's engine; the row simulation is simpler because only one
//! row is ever predicted (a key at the last column is a boundary).

use std::time::{Duration, Instant};

use super::cells::{TerminalCell, Underline};

/// When predictions are drawn for a remote terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PredictMode {
    /// Never.
    #[default]
    Off,
    /// While the measured echo latency is high.
    Auto,
    /// Whenever the terminal is remote.
    Always,
}

impl PredictMode {
    /// Settings index: 0 off, 1 auto, 2 always (anything else is off).
    #[must_use]
    pub const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Auto,
            2 => Self::Always,
            _ => Self::Off,
        }
    }
}

/// How an unconfirmed prediction is marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PredictStyle {
    /// Underlined.
    #[default]
    Underline,
    /// Dimmed.
    Dim,
    /// Drawn like confirmed text.
    Plain,
}

impl PredictStyle {
    /// Settings index: 0 underline, 1 dim, 2 none (anything else is underline).
    #[must_use]
    pub const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Dim,
            2 => Self::Plain,
            _ => Self::Underline,
        }
    }
}

const ENTER_RTT_MS: f64 = 30.0;
const EXIT_RTT_MS: f64 = 20.0;
const SINGLE_KEY_GLITCH_MS: f64 = 50.0;
const EXIT_LOW_SAMPLES: u32 = 4;
const MAX_RTT_SAMPLE_MS: f64 = 3_000.0;
const SRTT_ALPHA: f64 = 0.25;
const MAX_PENDING: usize = 64;

/// What the predictor reads from the real screen after output.
#[derive(Clone, Debug, Default)]
pub(super) struct Probe {
    /// Live cursor `(row, col)`.
    pub(super) cursor: (u16, u16),
    pub(super) cols: u16,
    pub(super) alt_screen: bool,
    /// Characters of the row the predictions sit on (empty when it is off screen).
    pub(super) row: Vec<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Char(char),
    Erase,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    kind: Kind,
    /// Cell the prediction changes.
    row: u16,
    col: u16,
    /// Cursor column once the real screen has applied it.
    cursor_after: u16,
    sent: Instant,
}

/// One predicted cell to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PredictedCell {
    pub(super) row: u16,
    pub(super) col: u16,
    /// `None` for a predicted erase.
    pub(super) ch: Option<char>,
}

/// Predicted local echo state of one terminal.
#[derive(Debug)]
pub(super) struct Predictor {
    mode: PredictMode,
    style: PredictStyle,
    remote: bool,
    pending: Vec<Pending>,
    /// Cursor `(row, col)` the oldest pending prediction started from.
    anchor: (u16, u16),
    /// Smoothed round trip in milliseconds.
    srtt: Option<f64>,
    gate_active: bool,
    low_samples: u32,
    /// Predictions have been confirmed since the last drop: they may be drawn.
    confirmed: bool,
}

impl Default for Predictor {
    fn default() -> Self {
        Self {
            mode: PredictMode::Off,
            style: PredictStyle::Underline,
            remote: false,
            pending: Vec::new(),
            anchor: (0, 0),
            srtt: None,
            gate_active: false,
            low_samples: 0,
            confirmed: false,
        }
    }
}

impl Predictor {
    pub(super) fn set_remote(&mut self, remote: bool) {
        self.remote = remote;
        if !remote {
            self.reset();
        }
    }

    pub(super) fn set_prediction(&mut self, mode: PredictMode, style: PredictStyle) {
        if mode == PredictMode::Off {
            self.reset();
        }
        self.mode = mode;
        self.style = style;
    }

    /// Whether anything is tracked (the session keeps the screen polled while this holds).
    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Predictions are on for this terminal (remote and not switched off).
    pub(super) fn active(&self) -> bool {
        self.enabled()
    }

    pub(super) fn style(&self) -> PredictStyle {
        self.style
    }

    fn enabled(&self) -> bool {
        self.remote && self.mode != PredictMode::Off
    }

    /// Drop every prediction and hide until one is confirmed again.
    fn reset(&mut self) {
        self.pending.clear();
        self.confirmed = false;
    }

    /// Whether predicted cells are drawn right now.
    fn showing(&self) -> bool {
        self.enabled()
            && self.confirmed
            && !self.pending.is_empty()
            && (self.mode == PredictMode::Always || self.gate_active)
    }

    fn record_sample(&mut self, sample: Duration) {
        let ms = sample.as_secs_f64() * 1_000.0;
        if !(0.0..=MAX_RTT_SAMPLE_MS).contains(&ms) {
            return;
        }
        let srtt = match self.srtt {
            Some(prev) => prev * (1.0 - SRTT_ALPHA) + ms * SRTT_ALPHA,
            None => ms,
        };
        self.srtt = Some(srtt);
        if !self.gate_active {
            if srtt >= ENTER_RTT_MS || ms >= SINGLE_KEY_GLITCH_MS {
                self.gate_active = true;
                self.low_samples = 0;
            }
        } else if ms < EXIT_RTT_MS {
            self.low_samples += 1;
            if self.low_samples >= EXIT_LOW_SAMPLES && srtt < EXIT_RTT_MS {
                self.gate_active = false;
                self.low_samples = 0;
            }
        } else {
            self.low_samples = 0;
        }
    }

    /// How long a prediction may stay unconfirmed: 2.5 smoothed round trips plus 150 ms, 0.5 to 3 s.
    fn expiry(&self) -> Duration {
        let ms = (self.srtt.unwrap_or(120.0) * 2.5 + 150.0).round();
        Duration::from_millis(ms.clamp(500.0, 3_000.0) as u64)
    }

    /// Account for bytes the user typed. `probe` is the screen before the bytes are echoed.
    pub(super) fn on_input(&mut self, bytes: &[u8], probe: &Probe, now: Instant) {
        if !self.enabled() {
            return;
        }
        let single = match bytes {
            [byte] => Some(*byte),
            _ => None,
        };
        let usable = !probe.alt_screen && probe.cols > 1;
        match single {
            Some(byte @ 0x20..=0x7e) if usable => self.predict_char(char::from(byte), probe, now),
            Some(0x7f | 0x08) if usable => self.predict_backspace(probe, now),
            _ => self.reset(),
        }
    }

    fn base(&self, probe: &Probe) -> (u16, u16) {
        match self.pending.last() {
            Some(last) => (last.row, last.cursor_after),
            None => probe.cursor,
        }
    }

    fn predict_char(&mut self, ch: char, probe: &Probe, now: Instant) {
        if self.pending.len() >= MAX_PENDING {
            self.reset();
            return;
        }
        let (row, col) = self.base(probe);
        // The last column wraps or scrolls in ways a single-row guess cannot follow.
        if col.saturating_add(2) >= probe.cols {
            self.reset();
            return;
        }
        if self.pending.is_empty() {
            self.anchor = probe.cursor;
        }
        self.pending.push(Pending {
            kind: Kind::Char(ch),
            row,
            col,
            cursor_after: col + 1,
            sent: now,
        });
    }

    fn predict_backspace(&mut self, probe: &Probe, now: Instant) {
        if let Some(last) = self.pending.last().copied()
            && matches!(last.kind, Kind::Char(_))
        {
            // Typed and deleted before any echo arrived: the pair cancels out.
            self.pending.pop();
            if self.pending.is_empty() {
                self.anchor = probe.cursor;
            }
            return;
        }
        if self.pending.len() >= MAX_PENDING {
            self.reset();
            return;
        }
        let (row, col) = self.base(probe);
        if col == 0
            || probe
                .row
                .get(usize::from(col - 1))
                .is_none_or(|c| *c == ' ')
        {
            // Nothing visible to erase (a prompt edge, an empty cell): do not guess.
            self.reset();
            return;
        }
        if self.pending.is_empty() {
            self.anchor = probe.cursor;
        }
        self.pending.push(Pending {
            kind: Kind::Erase,
            row,
            col: col - 1,
            cursor_after: col - 1,
            sent: now,
        });
    }

    /// Match the pending predictions against the real screen after output or time passing.
    pub(super) fn reconcile(&mut self, probe: &Probe, now: Instant) {
        if self.pending.is_empty() {
            return;
        }
        if !self.enabled() || probe.alt_screen {
            self.reset();
            return;
        }
        let mut matched = 0;
        for (index, pred) in self.pending.iter().enumerate() {
            let cell_ok = match pred.kind {
                Kind::Char(ch) => probe.row.get(usize::from(pred.col)) == Some(&ch),
                Kind::Erase => probe
                    .row
                    .get(usize::from(pred.col))
                    .is_none_or(|c| *c == ' '),
            };
            if probe.cursor == (pred.row, pred.cursor_after) && cell_ok {
                matched = index + 1;
            }
        }
        if matched > 0 {
            let last = self.pending[matched - 1];
            self.record_sample(now.saturating_duration_since(last.sent));
            self.anchor = (last.row, last.cursor_after);
            self.pending.drain(..matched);
            self.confirmed = true;
            return;
        }
        let first_sent = self.pending[0].sent;
        let expired = now.saturating_duration_since(first_sent) >= self.expiry();
        // Still where the prediction started: the echo has not arrived yet.
        if probe.cursor == self.anchor && !expired {
            return;
        }
        self.reset();
    }

    /// The cells to draw now, empty while predictions are hidden or expired.
    pub(super) fn visible(&self, now: Instant) -> Vec<PredictedCell> {
        if !self.showing() {
            return Vec::new();
        }
        if let Some(first) = self.pending.first()
            && now.saturating_duration_since(first.sent) >= self.expiry()
        {
            return Vec::new();
        }
        self.pending
            .iter()
            .map(|pred| PredictedCell {
                row: pred.row,
                col: pred.col,
                ch: match pred.kind {
                    Kind::Char(ch) => Some(ch),
                    Kind::Erase => None,
                },
            })
            .collect()
    }

    /// Cursor column to draw while predictions show.
    pub(super) fn visible_cursor(&self) -> Option<(u16, u16)> {
        let last = self.pending.last()?;
        Some((last.row, last.cursor_after))
    }
}

/// Mark `predicted` onto one snapshot row (a copy of the row's cells).
pub(super) fn mark_row(row: &mut [TerminalCell], predicted: &PredictedCell, style: PredictStyle) {
    let Some(cell) = row.get_mut(usize::from(predicted.col)) else {
        return;
    };
    cell.ch = predicted.ch.unwrap_or(' ');
    cell.marks = None;
    cell.width = 1;
    match style {
        PredictStyle::Underline => cell.underline = Underline::Single,
        PredictStyle::Dim => cell.dim = true,
        PredictStyle::Plain => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(cursor: (u16, u16), row: &str) -> Probe {
        Probe {
            cursor,
            cols: 80,
            alt_screen: false,
            row: row.chars().collect(),
        }
    }

    fn always() -> Predictor {
        let mut predictor = Predictor::default();
        predictor.set_remote(true);
        predictor.set_prediction(PredictMode::Always, PredictStyle::Underline);
        predictor
    }

    /// A line `$ ` with `typed` after it, cursor right behind.
    fn screen(typed: &str) -> Probe {
        let text = format!("$ {typed}");
        let col = u16::try_from(text.chars().count()).unwrap_or(0);
        probe((0, col), &text)
    }

    #[test]
    fn off_and_local_terminals_predict_nothing() {
        let now = Instant::now();
        let mut local = Predictor::default();
        local.set_prediction(PredictMode::Always, PredictStyle::Underline);
        local.on_input(b"a", &screen(""), now);
        assert!(!local.has_pending());
        let mut off = Predictor::default();
        off.set_remote(true);
        off.on_input(b"a", &screen(""), now);
        assert!(!off.has_pending());
    }

    #[test]
    fn first_keys_are_tentative_until_an_echo_confirms() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"l", &screen(""), now);
        assert!(p.has_pending());
        assert!(p.visible(now).is_empty(), "fresh epoch: hidden");
        // The echo arrives.
        p.reconcile(&screen("l"), now + Duration::from_millis(80));
        assert!(!p.has_pending());
        p.on_input(b"s", &screen("l"), now + Duration::from_millis(90));
        let cells = p.visible(now + Duration::from_millis(90));
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].ch, Some('s'));
        assert_eq!((cells[0].row, cells[0].col), (0, 3));
        assert_eq!(p.visible_cursor(), Some((0, 4)));
    }

    #[test]
    fn partial_echo_confirms_a_prefix_and_keeps_the_rest() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"a", &screen(""), now);
        p.reconcile(&screen("a"), now + Duration::from_millis(40));
        // Two fast keys before their echoes.
        let t = now + Duration::from_millis(50);
        p.on_input(b"b", &screen("a"), t);
        p.on_input(b"c", &screen("a"), t);
        assert_eq!(p.visible(t).len(), 2);
        p.reconcile(&screen("ab"), t + Duration::from_millis(30));
        assert_eq!(p.visible(t + Duration::from_millis(31)).len(), 1);
        p.reconcile(&screen("abc"), t + Duration::from_millis(40));
        assert!(!p.has_pending());
    }

    #[test]
    fn unrelated_output_drops_predictions_and_hides_again() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"a", &screen(""), now);
        p.reconcile(&screen("a"), now + Duration::from_millis(30));
        p.on_input(b"b", &screen("a"), now + Duration::from_millis(40));
        // The server printed something else and the cursor went elsewhere.
        p.reconcile(&probe((3, 0), "output"), now + Duration::from_millis(60));
        assert!(!p.has_pending());
        p.on_input(
            b"c",
            &probe((3, 6), "output"),
            now + Duration::from_millis(70),
        );
        assert!(p.visible(now + Duration::from_millis(70)).is_empty());
    }

    #[test]
    fn a_hidden_password_never_shows() {
        let now = Instant::now();
        let mut p = always();
        for (i, key) in [b"p", b"w", b"d"].iter().enumerate() {
            let t = now + Duration::from_millis(10 * u64::try_from(i).unwrap_or(0));
            p.on_input(*key, &screen(""), t);
            assert!(p.visible(t).is_empty());
        }
        // No echo ever arrives: the deadline drops them.
        p.reconcile(&screen(""), now + Duration::from_secs(4));
        assert!(!p.has_pending());
    }

    #[test]
    fn boundary_input_drops_everything() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"a", &screen(""), now);
        p.on_input(b"\r", &screen(""), now);
        assert!(!p.has_pending());
        p.on_input(b"\x1b[A", &screen(""), now);
        assert!(!p.has_pending());
    }

    #[test]
    fn backspace_cancels_a_pending_char_and_predicts_an_erase_otherwise() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"a", &screen(""), now);
        p.on_input(&[0x7f], &screen(""), now);
        assert!(!p.has_pending(), "typed and deleted: cancels out");
        // Erase of a real character.
        let mut q = always();
        q.on_input(b"a", &screen(""), now);
        q.reconcile(&screen("a"), now + Duration::from_millis(30));
        q.on_input(&[0x7f], &screen("a"), now + Duration::from_millis(40));
        assert!(q.has_pending());
        let cells = q.visible(now + Duration::from_millis(40));
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].ch, None);
        assert_eq!(cells[0].col, 2);
        // The shell redraws `\b \b`: cursor back, cell blank.
        q.reconcile(&probe((0, 2), "$  "), now + Duration::from_millis(70));
        assert!(!q.has_pending());
        // Nothing to erase at the start of the line.
        q.on_input(&[0x7f], &probe((0, 0), ""), now + Duration::from_millis(80));
        assert!(!q.has_pending());
    }

    #[test]
    fn alternate_screen_is_never_predicted() {
        let now = Instant::now();
        let mut p = always();
        let mut alt = screen("");
        alt.alt_screen = true;
        p.on_input(b"a", &alt, now);
        assert!(!p.has_pending());
    }

    #[test]
    fn last_columns_are_a_boundary() {
        let now = Instant::now();
        let mut p = always();
        p.on_input(b"a", &probe((0, 78), &" ".repeat(80)), now);
        assert!(!p.has_pending());
    }

    #[test]
    fn auto_mode_waits_for_a_slow_link() {
        let now = Instant::now();
        let mut p = Predictor::default();
        p.set_remote(true);
        p.set_prediction(PredictMode::Auto, PredictStyle::Dim);
        // A fast link: echoes in 5 ms keep the gate closed.
        let mut t = now;
        let mut typed = String::new();
        for key in [b"a", b"b", b"c"] {
            p.on_input(key, &screen(&typed), t);
            typed.push(char::from(key[0]));
            p.reconcile(&screen(&typed), t + Duration::from_millis(5));
            t += Duration::from_millis(100);
        }
        p.on_input(b"d", &screen(&typed), t);
        assert!(p.visible(t).is_empty(), "fast link: no prediction drawn");
        // A slow echo opens the gate.
        typed.push('d');
        p.reconcile(&screen(&typed), t + Duration::from_millis(120));
        p.on_input(b"e", &screen(&typed), t + Duration::from_millis(130));
        assert_eq!(p.visible(t + Duration::from_millis(130)).len(), 1);
        assert_eq!(p.style(), PredictStyle::Dim);
    }

    #[test]
    fn mark_row_styles_the_cell() {
        let mut row = vec![TerminalCell::default(); 4];
        mark_row(
            &mut row,
            &PredictedCell {
                row: 0,
                col: 1,
                ch: Some('x'),
            },
            PredictStyle::Underline,
        );
        assert_eq!(row[1].ch, 'x');
        assert_eq!(row[1].underline, Underline::Single);
        mark_row(
            &mut row,
            &PredictedCell {
                row: 0,
                col: 2,
                ch: Some('y'),
            },
            PredictStyle::Dim,
        );
        assert!(row[2].dim);
        // Out of range is ignored.
        mark_row(
            &mut row,
            &PredictedCell {
                row: 0,
                col: 9,
                ch: Some('z'),
            },
            PredictStyle::Plain,
        );
    }
}
