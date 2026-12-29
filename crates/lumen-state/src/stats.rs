//! Usage and cost statistics: the appended per-turn usage ledger (`usage.jsonl`), date-range
//! aggregation by day, model and session, and CSV export.
//!
//! The ledger is bounded (`USAGE_MAX_BYTES`): when an append would pass the cap the file is
//! rewritten with the newest half of its entries. Totals for sessions also include tokens and cost
//! stored on session messages, so older sessions without ledger rows still appear.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

/// File in the data directory holding one JSON object per turn.
pub(crate) const USAGE_FILE: &str = "usage.jsonl";
/// Largest the ledger may grow before it is compacted to its newest half.
pub(crate) const USAGE_MAX_BYTES: u64 = 256 * 1024;
/// Most entries kept in memory and on disk after compaction.
pub(crate) const USAGE_MAX_ENTRIES: usize = 4_000;
/// Largest ledger file read back on open.
const USAGE_READ_CAP: u64 = 2 * USAGE_MAX_BYTES;

/// One turn's usage record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageEntry {
    #[serde(default)]
    pub ts: u64,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
}

impl UsageEntry {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cached_tokens)
    }

    pub fn model_label(&self) -> String {
        if self.model.is_empty() {
            "unknown".to_owned()
        } else {
            self.model.clone()
        }
    }
}

/// Date range shown on the Stats page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatsRange {
    SevenDays,
    #[default]
    ThirtyDays,
    NinetyDays,
    All,
}

impl StatsRange {
    pub const ALL: [Self; 4] = [
        Self::SevenDays,
        Self::ThirtyDays,
        Self::NinetyDays,
        Self::All,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SevenDays => "Last 7 days",
            Self::ThirtyDays => "Last 30 days",
            Self::NinetyDays => "Last 90 days",
            Self::All => "All time",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::SevenDays => "7d",
            Self::ThirtyDays => "30d",
            Self::NinetyDays => "90d",
            Self::All => "All",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::SevenDays => Self::ThirtyDays,
            Self::ThirtyDays => Self::NinetyDays,
            Self::NinetyDays => Self::All,
            Self::All => Self::SevenDays,
        }
    }

    /// Earliest timestamp included; `None` for all time.
    pub fn since(self, now: u64) -> Option<u64> {
        let days: u64 = match self {
            Self::SevenDays => 7,
            Self::ThirtyDays => 30,
            Self::NinetyDays => 90,
            Self::All => return None,
        };
        Some(now.saturating_sub(days.saturating_mul(86_400)))
    }
}

#[derive(Debug, Default)]
pub(crate) struct StatsState {
    pub(crate) entries: Vec<UsageEntry>,
    pub(crate) loaded: bool,
    pub(crate) range: StatsRange,
    pub(crate) last_export: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayStat {
    pub date: String,
    pub label: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub cost: f64,
    pub turns: u64,
}

impl DayStat {
    pub fn total_tokens(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cached)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelStat {
    pub provider: String,
    pub model: String,
    pub label: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub cost: f64,
    pub turns: u64,
}

impl ModelStat {
    pub fn total_tokens(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cached)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionStat {
    pub session_id: String,
    pub title: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub tokens: u64,
    pub cost: f64,
    pub errors: usize,
    pub updated: u64,
}

/// Everything the Stats page draws for the selected range.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatsSnapshot {
    pub days: Vec<DayStat>,
    pub models: Vec<ModelStat>,
    pub sessions: Vec<SessionStat>,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub cost: f64,
    pub turns: u64,
    pub session_count: usize,
    pub range: StatsRange,
}

impl StatsSnapshot {
    pub fn total_tokens(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cached)
    }

    pub fn max_day_cost(&self) -> f64 {
        self.days.iter().map(|day| day.cost).fold(0.0_f64, f64::max)
    }

    pub fn max_day_tokens(&self) -> u64 {
        self.days
            .iter()
            .map(DayStat::total_tokens)
            .max()
            .unwrap_or(0)
    }

    pub fn max_model_tokens(&self) -> u64 {
        self.models
            .iter()
            .map(ModelStat::total_tokens)
            .max()
            .unwrap_or(0)
    }
}

/// Calendar date (year, month 1-12, day 1-31) of a Unix timestamp.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// `YYYY-MM-DD` for a Unix timestamp (UTC).
pub(crate) fn day_key(ts: u64) -> String {
    let days = (ts / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `Dec 19` style day label for a `YYYY-MM-DD` key.
pub(crate) fn day_label(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.split('-');
    let month: usize = parts.nth(1).and_then(|m| m.parse().ok()).unwrap_or(0);
    let day: u32 = parts.next().and_then(|d| d.parse().ok()).unwrap_or(0);
    let name = MONTHS
        .get(month.wrapping_sub(1))
        .map_or_else(|| "—".to_owned(), |name| crate::i18n::tr_source(name));
    crate::i18n::tr_with("korean.stats.x", &[("month", &name), ("day", &day)])
}

/// Route of the ledger file under `data_dir`.
pub(crate) fn usage_path(data_dir: &Path) -> PathBuf {
    data_dir.join(USAGE_FILE)
}

/// Parse a ledger file, keeping valid rows only.
pub(crate) fn parse_ledger(text: &str) -> Vec<UsageEntry> {
    let mut entries: Vec<UsageEntry> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<UsageEntry>(line).ok())
        .collect();
    if entries.len() > USAGE_MAX_ENTRIES {
        entries.drain(..entries.len() - USAGE_MAX_ENTRIES);
    }
    entries
}

impl State {
    fn stats_entries_path(&self) -> PathBuf {
        usage_path(&self.host.data_dir)
    }

    /// Reload the ledger from disk (opening the Stats page).
    pub(crate) fn stats_reload(&mut self) {
        let path = self.stats_entries_path();
        let text = crate::persist::read_capped_at(&path, USAGE_READ_CAP).unwrap_or_default();
        self.pages.stats.entries = parse_ledger(&text);
        self.pages.stats.loaded = true;
    }

    /// `/stats [csv]`: open the Stats page, or export the active range as CSV.
    pub(crate) fn slash_stats(&mut self, rest: &str) {
        match rest.trim() {
            "csv" | "export" => {
                self.open_stats_page();
                self.export_stats_csv();
            }
            _ => self.open_stats_page(),
        }
    }

    /// Open the Stats page and reload the ledger.
    pub fn open_stats_page(&mut self) {
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.stats_reload();
        self.open_agent_history();
        self.route_to_page(crate::pages::PageKind::Stats);
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    fn stats_ensure_loaded(&mut self) {
        if !self.pages.stats.loaded {
            self.stats_reload();
        }
    }

    /// Append one turn's usage to the bounded ledger.
    #[cfg(test)]
    pub(crate) fn record_usage_event(
        &mut self,
        session: &str,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        cost_usd: f64,
    ) {
        self.record_usage_as(
            session,
            None,
            input_tokens,
            output_tokens,
            cached_tokens,
            cost_usd,
        );
    }

    /// Append one turn's usage to the bounded ledger. Called when a provider reports usage;
    /// `routed` names a model other than the turn's own.
    pub(crate) fn record_usage_as(
        &mut self,
        session: &str,
        routed: Option<&str>,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        cost_usd: f64,
    ) {
        if !self.pane_prefs().usage_analytics {
            return;
        }
        if input_tokens == 0
            && output_tokens == 0
            && cached_tokens == 0
            && cost_usd.abs() < f64::EPSILON
        {
            return;
        }
        // The turn that spent this may belong to a chat and folder other than the ones on screen.
        let run = self
            .chat
            .turn
            .chat(session)
            .and_then(|machine| machine.current());
        let workspace = run
            .map_or(&self.ws.cwd, |run| &run.cwd)
            .display()
            .to_string();
        let (provider, model) = run.filter(|run| !run.model.is_empty()).map_or_else(
            || (self.models.provider.clone(), self.models.model.clone()),
            |run| (run.provider.clone(), run.model.clone()),
        );
        let session_id = session.to_owned();
        let model = routed.map_or(model, str::to_owned);
        let entry = UsageEntry {
            ts: now_secs(),
            session_id,
            workspace,
            provider,
            model,
            input_tokens,
            output_tokens,
            cached_tokens,
            cost_usd,
        };
        self.stats_ensure_loaded();
        self.pages.stats.entries.push(entry.clone());
        if self.pages.stats.entries.len() > USAGE_MAX_ENTRIES {
            let cut = self.pages.stats.entries.len() - USAGE_MAX_ENTRIES;
            self.pages.stats.entries.drain(..cut);
        }
        if let Err(err) = append_ledger(&self.host.data_dir, &entry, &self.pages.stats.entries) {
            self.host.note(crate::i18n::tr_with(
                "korean.msg.could_not_write_the_usage_ledger",
                &[("err", &err)],
            ));
        }
    }

    pub fn stats_range(&self) -> StatsRange {
        self.pages.stats.range
    }

    pub fn set_stats_range(&mut self, range: StatsRange) {
        self.pages.stats.range = range;
    }

    /// Usage rows within the active range, oldest first.
    pub fn stats_entries(&self) -> Vec<UsageEntry> {
        let since = self.pages.stats.range.since(now_secs());
        self.pages
            .stats
            .entries
            .iter()
            .filter(|entry| since.is_none_or(|since| entry.ts >= since))
            .cloned()
            .collect()
    }

    /// Aggregate the current range by day, model and session, including session message totals.
    #[allow(
        clippy::too_many_lines,
        reason = "one aggregation pass over the usage ledger and the session list"
    )]
    pub fn stats_snapshot(&self) -> StatsSnapshot {
        let now = now_secs();
        let since = self.pages.stats.range.since(now);
        let mut snapshot = StatsSnapshot {
            range: self.pages.stats.range,
            ..StatsSnapshot::default()
        };
        let mut days: Vec<DayStat> = Vec::new();
        let mut models: Vec<ModelStat> = Vec::new();
        let mut per_session: std::collections::HashMap<String, (u64, u64, u64, f64, u64, String)> =
            std::collections::HashMap::new();
        for entry in self
            .pages
            .stats
            .entries
            .iter()
            .filter(|entry| since.is_none_or(|since| entry.ts >= since))
        {
            snapshot.input = snapshot.input.saturating_add(entry.input_tokens);
            snapshot.output = snapshot.output.saturating_add(entry.output_tokens);
            snapshot.cached = snapshot.cached.saturating_add(entry.cached_tokens);
            snapshot.cost += entry.cost_usd;
            snapshot.turns = snapshot.turns.saturating_add(1);
            let date = day_key(entry.ts);
            let day_pos = match days.iter().position(|day| day.date == date) {
                Some(index) => index,
                None => {
                    days.push(DayStat {
                        label: day_label(&date),
                        date,
                        input: 0,
                        output: 0,
                        cached: 0,
                        cost: 0.0,
                        turns: 0,
                    });
                    days.len().saturating_sub(1)
                }
            };
            if let Some(day) = days.get_mut(day_pos) {
                day.input = day.input.saturating_add(entry.input_tokens);
                day.output = day.output.saturating_add(entry.output_tokens);
                day.cached = day.cached.saturating_add(entry.cached_tokens);
                day.cost += entry.cost_usd;
                day.turns = day.turns.saturating_add(1);
            }
            let model_label = entry.model_label();
            let model_pos = match models
                .iter()
                .position(|model| model.provider == entry.provider && model.model == model_label)
            {
                Some(index) => index,
                None => {
                    models.push(ModelStat {
                        provider: entry.provider.clone(),
                        model: model_label.clone(),
                        label: model_label.clone(),
                        input: 0,
                        output: 0,
                        cached: 0,
                        cost: 0.0,
                        turns: 0,
                    });
                    models.len().saturating_sub(1)
                }
            };
            if let Some(model) = models.get_mut(model_pos) {
                model.input = model.input.saturating_add(entry.input_tokens);
                model.output = model.output.saturating_add(entry.output_tokens);
                model.cached = model.cached.saturating_add(entry.cached_tokens);
                model.cost += entry.cost_usd;
                model.turns = model.turns.saturating_add(1);
            }
            if !entry.session_id.is_empty() {
                let slot = per_session.entry(entry.session_id.clone()).or_insert((
                    0,
                    0,
                    0,
                    0.0,
                    0,
                    String::new(),
                ));
                slot.0 = slot.0.saturating_add(entry.input_tokens);
                slot.1 = slot.1.saturating_add(entry.output_tokens);
                slot.2 = slot.2.saturating_add(entry.cached_tokens);
                slot.3 += entry.cost_usd;
                slot.4 = slot.4.saturating_add(1);
                slot.5 = model_label;
            }
        }
        days.sort_by(|a, b| a.date.cmp(&b.date));
        models.sort_by(|a, b| {
            b.cost
                .partial_cmp(&a.cost)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.total_tokens().cmp(&a.total_tokens()))
        });
        snapshot.days = days;
        snapshot.models = models;
        snapshot.session_count = self
            .chats
            .sessions
            .iter()
            .filter(|session| since.is_none_or(|since| session.updated >= since))
            .count();
        for session in &self.chats.sessions {
            if since.is_some_and(|since| session.updated < since) {
                continue;
            }
            let ledger = per_session.get(&session.id);
            let (msg_tokens, msg_cost, errors) = self.transcript_totals(session);
            let input = ledger.map_or(0, |slot| slot.0);
            let output = ledger.map_or(0, |slot| slot.1);
            let cached = ledger.map_or(0, |slot| slot.2);
            let ledger_tokens = input.saturating_add(output).saturating_add(cached);
            let tokens = msg_tokens.max(ledger_tokens);
            let cost = if ledger.is_some() {
                msg_cost.max(ledger.map_or(0.0, |slot| slot.3))
            } else {
                msg_cost
            };
            let model = ledger.map_or_else(String::new, |slot| slot.5.clone());
            snapshot.sessions.push(SessionStat {
                session_id: session.id.clone(),
                title: session.title.clone(),
                model: if model.is_empty() {
                    "unknown".to_owned()
                } else {
                    model
                },
                input,
                output,
                cached,
                tokens,
                cost,
                errors,
                updated: session.updated,
            });
        }
        snapshot.sessions.sort_by(|a, b| {
            b.tokens
                .cmp(&a.tokens)
                .then_with(|| b.updated.cmp(&a.updated))
        });
        snapshot
    }

    /// Write the selected range's usage rows as CSV under `<data dir>/exports/`.
    pub fn export_stats_csv(&mut self) -> Option<String> {
        let entries = self.stats_entries();
        let mut out = String::from(
            "date,ts,session_id,workspace,provider,model,input_tokens,output_tokens,cached_tokens,cost_usd\n",
        );
        for entry in &entries {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{:.6}\n",
                day_key(entry.ts),
                entry.ts,
                csv_field(&entry.session_id),
                csv_field(&entry.workspace),
                csv_field(&entry.provider),
                csv_field(&entry.model),
                entry.input_tokens,
                entry.output_tokens,
                entry.cached_tokens,
                entry.cost_usd
            ));
        }
        let dir = self.host.data_dir.join("exports");
        let path = dir.join(format!("usage-{}.csv", now_secs()));
        if let Err(err) = fs::create_dir_all(&dir)
            .and_then(|()| lumen_core::fsutil::write_atomic(&path, out.as_bytes()))
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_export_usage_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return None;
        }
        let shown = path.display().to_string();
        self.pages.stats.last_export = Some(shown.clone());
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.exported_usage_to_shown",
            &[(
                "shown",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
            )],
        ));
        Some(shown)
    }
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// Append one entry, compacting when the file would pass [`USAGE_MAX_BYTES`].
fn append_ledger(
    data_dir: &Path,
    entry: &UsageEntry,
    entries: &[UsageEntry],
) -> std::io::Result<()> {
    let path = usage_path(data_dir);
    let line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    let existing = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    if existing.saturating_add(line.len() as u64 + 1) > USAGE_MAX_BYTES {
        let keep_from = entries.len() / 2;
        let mut text = String::new();
        for kept in &entries[keep_from..] {
            if let Ok(encoded) = serde_json::to_string(kept) {
                text.push_str(&encoded);
                text.push('\n');
            }
        }
        return lumen_core::fsutil::write_private(&path, text);
    }
    if !path.exists() {
        return lumen_core::fsutil::write_private(&path, format!("{line}\n"));
    }
    let mut file = fs::OpenOptions::new().append(true).open(&path)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")
}

/// Scene: deterministic sessions and a five-day usage ledger, then the Stats page.
impl State {
    pub(crate) fn scene_stats(&mut self) {
        self.scene_usage_sessions();
        self.open_stats_page();
    }

    /// Seed fixed sessions and ledger rows shared by the Stats, Session history and Artifacts scenes.
    #[allow(
        clippy::too_many_lines,
        reason = "one deterministic scene builder for the insights captures"
    )]
    pub(crate) fn scene_usage_sessions(&mut self) {
        use crate::model::{Msg, Session};
        let entries = scene_ledger_entries(self.ws.cwd.display().to_string());
        let mut text = String::new();
        for entry in &entries {
            if let Ok(line) = serde_json::to_string(entry) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        let _ = fs::create_dir_all(&self.host.data_dir);
        let _ = lumen_core::fsutil::write_private(&usage_path(&self.host.data_dir), text);
        self.pages.stats.entries = entries;
        self.pages.stats.loaded = true;
        self.pages.stats.range = StatsRange::All;
        let mut sessions = Vec::new();
        for (index, (title, id, updated, tokens, cost, error)) in
            scene_session_rows().into_iter().enumerate()
        {
            let mut messages = vec![
                Msg::user(format!("Summarize the change in module {index}.")),
                Msg::assistant(format!("Updated module {index} and checked its tests.")),
            ];
            if error {
                messages.push(Msg::assistant(crate::i18n::tr(
                    "korean.msg.opengateway_is_rate_limited_wait_a_littl",
                )));
                if let Some(last) = messages.last_mut() {
                    last.error = true;
                }
            }
            if let Some(last) = messages.last_mut() {
                last.tokens = tokens;
                last.cost_usd = cost;
            }
            sessions.push(Session {
                id: id.to_owned(),
                parent_id: None,
                title: title.to_owned(),
                badge: "ABCDE"
                    .chars()
                    .nth(index % 5)
                    .map_or_else(String::new, |c| c.to_string()),
                badge_color: (index % 5) as u8,
                messages,
                updated,
                unread: false,
            });
        }
        self.chats.sessions = sessions;
        self.chats.active = 0;
        self.chats.reset_serial();
    }
}

type LedgerRow = (
    u64,
    &'static str,
    &'static str,
    &'static str,
    u64,
    u64,
    u64,
    f64,
);

fn scene_ledger_entries(workspace: String) -> Vec<UsageEntry> {
    let base = 1_797_336_049_u64;
    let day = 86_400_u64;
    let rows: [LedgerRow; 10] = [
        (
            0,
            "s1",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            18_400,
            3_100,
            9_000,
            0.041,
        ),
        (
            0,
            "s2",
            "opengateway",
            "amazon/ergo-1.0-ultrafast",
            9_200,
            1_800,
            2_400,
            0.018,
        ),
        (
            1,
            "s1",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            22_000,
            4_400,
            11_500,
            0.052,
        ),
        (
            2,
            "s2",
            "opengateway",
            "amazon/ergo-1.0-ultrafast",
            14_800,
            2_900,
            4_200,
            0.027,
        ),
        (
            2,
            "s3",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            7_600,
            1_250,
            3_100,
            0.014,
        ),
        (
            3,
            "s1",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            31_200,
            6_300,
            16_000,
            0.074,
        ),
        (
            3,
            "s3",
            "opengateway",
            "amazon/ergo-1.0-ultrafast",
            12_400,
            2_200,
            3_900,
            0.022,
        ),
        (
            4,
            "s2",
            "opengateway",
            "amazon/ergo-1.0-ultrafast",
            26_500,
            5_100,
            8_800,
            0.049,
        ),
        (
            4,
            "s3",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            19_700,
            3_800,
            9_400,
            0.044,
        ),
        (
            4,
            "s1",
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            11_300,
            2_400,
            5_200,
            0.028,
        ),
    ];
    rows.into_iter()
        .map(
            |(offset, session, provider, model, input, output, cached, cost)| UsageEntry {
                ts: base + offset * day + 900,
                session_id: session.to_owned(),
                workspace: workspace.clone(),
                provider: provider.to_owned(),
                model: model.to_owned(),
                input_tokens: input,
                output_tokens: output,
                cached_tokens: cached,
                cost_usd: cost,
            },
        )
        .collect()
}

fn scene_session_rows() -> [(&'static str, &'static str, u64, u64, f64, bool); 3] {
    [
        (
            "Stream reconnect fix",
            "s1",
            1_797_680_049,
            71_300,
            0.195,
            false,
        ),
        (
            "Release checklist",
            "s2",
            1_797_679_000,
            48_600,
            0.116,
            true,
        ),
        ("Parser cleanup", "s3", 1_797_676_000, 29_700, 0.072, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_parse_skips_damaged_lines_and_keeps_totals() {
        let text = "{\"ts\":1,\"input_tokens\":10,\"output_tokens\":5,\"cost_usd\":0.25}\n\
                    not json\n\
                    {\"ts\":2,\"input_tokens\":4}\n";
        let entries = parse_ledger(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].total_tokens(), 15);
        assert_eq!(entries[1].total_tokens(), 4);
        assert_eq!(entries[0].model_label(), "unknown");
    }

    #[test]
    fn csv_fields_are_quoted_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    }
}
