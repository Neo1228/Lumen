//! The evidence ledger's two surfaces: the note under a reply whose claims the record does not
//! back up, and the page listing what each turn ran, changed and spent.

use lumen_core::visible::reveal;

use crate::state::i18n::Arg;
use crate::state::{CheckKind, Claim, EvidenceItem, EvidenceRecord, Verdict};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{ToolPill, pill_toolbar};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_tokens, text_width_px};
use crate::view::theme::{
    FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, fg_text, green, muted, red, yellow,
};
use crate::view::widgets::press::Pressable;
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};

/// Height of one claim note under a reply.
pub(in crate::view) const CLAIM_H: f32 = 28.0;
const ROW_H: f32 = 22.0;
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 10.0;
const TOOLBAR_H: f32 = 38.0;
/// Most record rows drawn; older ones are reachable through the export.
const SHOWN_ROWS: usize = 400;

fn claim_label(kind: CheckKind) -> String {
    tr(match kind {
        CheckKind::Tests => "chat_agents.claim.tests",
        CheckKind::Build => "chat_agents.claim.build",
        CheckKind::Lint => "chat_agents.claim.lint",
        CheckKind::Commit => "chat_agents.claim.commit",
        CheckKind::Push => "chat_agents.claim.push",
    })
}

fn verdict_text(verdict: Verdict) -> (String, Color) {
    let (id, color) = match verdict {
        Verdict::Proven => ("chat_agents.claim.proven", green()),
        Verdict::Failed => ("chat_agents.claim.failed", red()),
        Verdict::Stale => ("chat_agents.claim.stale", yellow()),
        Verdict::Missing => ("chat_agents.claim.missing", yellow()),
        Verdict::Unclear => ("chat_agents.claim.unclear", yellow()),
    };
    (tr(id), color)
}

/// One row per claim of the reply that the record does not prove, each leading to the ledger.
pub(in crate::view) fn claim_items(
    state: &State,
    session_id: &str,
    index: usize,
    claims: &[Claim],
    width: f32,
) -> Vec<(f32, El)> {
    claims
        .iter()
        .filter(|claim| claim.verdict != Verdict::Proven)
        .enumerate()
        .map(|(n, claim)| {
            let (verdict, color) = verdict_text(claim.verdict);
            let text = format!("{} — {verdict}", claim_label(claim.kind));
            let open = tr("chat_agents.evidence.title");
            let button_w = text_width_px(&open, FS_SMALL, false).ceil() + 18.0;
            let key = format!("thread.claim.{session_id}.{index}.{n}");
            let ink = if is_hovered(state, &key) {
                fg_text()
            } else {
                muted()
            };
            let session = session_id.to_owned();
            let button = Pressable::new(key, open.clone()).build(
                row()
                    .size(Size::Fixed(button_w), Size::Fixed(24.0))
                    .radius(RADIUS_MD)
                    .border(t().border, 1.0)
                    .center()
                    .child(El::text(open, FS_SMALL, ink).fit_content()),
                move |s: &mut State| s.open_evidence_of(&session),
            );
            let room = (width - button_w - 10.0).max(60.0);
            let shown = fit_text(&text, FS_SMALL, room, false);
            let note = row()
                .size(Size::Fixed(width), Size::Fixed(CLAIM_H))
                .align(Align::Center)
                .gap(10.0)
                .child(
                    El::text(shown, FS_SMALL, color)
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                )
                .child(button);
            (CLAIM_H, note)
        })
        .collect()
}

fn clock(ts: u64) -> String {
    format!("{:02}:{:02} UTC", ts / 3_600 % 24, ts / 60 % 60)
}

fn cost(usd: f64) -> String {
    if usd > 0.0 && usd < 0.01 {
        format!("${usd:.4}") // i18n-ignore
    } else {
        format!("${usd:.2}") // i18n-ignore
    }
}

fn purpose_text(purpose: &str) -> String {
    tr(match purpose {
        "explore" => "chat_agents.evidence.purpose_explore",
        "side" => "chat_agents.evidence.purpose_side",
        "compaction" => "chat_agents.evidence.purpose_compaction",
        "commit_message" => "chat_agents.evidence.purpose_commit",
        "agent" => "chat_agents.evidence.purpose_agent",
        _ => "chat_agents.evidence.purpose_turn",
    })
}

/// A line of a turn card: text on the left and an optional short state on the right.
struct Line {
    text: String,
    color: Color,
    state: Option<(String, Color)>,
}

impl Line {
    fn new(text: String, color: Color) -> Self {
        Self {
            text,
            color,
            state: None,
        }
    }
}

fn lines_of(record: &EvidenceRecord, out: &mut Vec<Line>) {
    match &record.item {
        EvidenceItem::Prompt { text, .. } => {
            let first = text.lines().next().unwrap_or_default();
            out.push(Line::new(reveal(first).into_owned(), fg_text()));
        }
        EvidenceItem::Tool {
            name,
            detail,
            status,
            command,
            exit,
            checks,
            passed,
            ..
        } => {
            let what = if command.is_empty() {
                lumen_core::session::tool_target(name, detail)
            } else {
                command
            };
            let what = what.lines().next().unwrap_or_default();
            if status == "denied" {
                let denied = tr_args("chat_agents.evidence.denied", &[("tool", Arg::Str(name))]);
                out.push(Line::new(format!("{denied}  {}", reveal(what)), red()));
                return;
            }
            let failed = status == "error" || *passed == Some(false);
            let mut state = if failed {
                Some((tr("chat_agents.evidence.failed"), red()))
            } else if checks.is_empty() {
                None
            } else if *passed == Some(true) {
                Some((tr("chat_agents.evidence.passed"), green()))
            } else {
                Some((tr("chat_agents.evidence.unclear"), yellow()))
            };
            if let Some(code) = exit {
                let code = tr_args(
                    "chat_agents.evidence.exit",
                    &[("code", Arg::Str(&code.to_string()))],
                );
                state = Some(match state {
                    Some((word, color)) => (format!("{word} · {code}"), color),
                    None => (code, muted()),
                });
            }
            out.push(Line {
                text: format!("{name}  {}", reveal(what)),
                color: muted(),
                state,
            });
        }
        EvidenceItem::File {
            path,
            added,
            removed,
        } => {
            let path = reveal(path);
            let text = tr_args("chat_agents.evidence.changed", &[("path", Arg::Str(&path))]);
            out.push(Line {
                text,
                color: muted(),
                state: Some((format!("+{added} −{removed}"), muted())),
            });
        }
        EvidenceItem::Approval {
            tool,
            detail,
            allowed,
        } => {
            let (id, color) = if *allowed {
                ("chat_agents.evidence.allowed", muted())
            } else {
                ("chat_agents.evidence.denied", red())
            };
            let answer = tr_args(id, &[("tool", Arg::Str(tool))]);
            let first = detail.lines().next().unwrap_or_default();
            out.push(Line::new(format!("{answer}  {}", reveal(first)), color));
        }
        EvidenceItem::Usage {
            model,
            purpose,
            input_tokens,
            output_tokens,
            cost_usd,
            ..
        } => {
            let text = tr_args(
                "chat_agents.evidence.usage",
                &[
                    ("model", Arg::Str(model)),
                    ("purpose", Arg::Str(&purpose_text(purpose))),
                    ("input", Arg::Str(&format_tokens(*input_tokens))),
                    ("output", Arg::Str(&format_tokens(*output_tokens))),
                    ("cost", Arg::Str(&cost(*cost_usd))),
                ],
            );
            out.push(Line::new(text, muted()));
        }
        EvidenceItem::Criterion {
            task,
            number,
            text,
            command,
            passed,
            by,
            ..
        } => {
            let line = tr_args(
                "chat_agents.evidence.criterion",
                &[
                    ("task", Arg::Str(task)),
                    ("number", Arg::Usize(*number as usize)),
                    ("text", Arg::Str(&reveal(text))),
                ],
            );
            let verdict = if *passed {
                (tr("chat_agents.evidence.passed"), green())
            } else {
                (tr("chat_agents.evidence.failed"), red())
            };
            out.push(Line {
                text: line,
                color: fg_text(),
                state: Some(verdict),
            });
            let how = if command.is_empty() {
                tr(if by == "person" {
                    "chat_agents.evidence.by_person"
                } else {
                    "chat_agents.evidence.by_session"
                })
            } else {
                reveal(command).into_owned()
            };
            out.push(Line::new(how, muted()));
        }
        EvidenceItem::Reply { ok, claims, .. } => {
            let (id, color) = if *ok {
                ("chat_agents.evidence.reply_ok", muted())
            } else {
                ("chat_agents.evidence.reply_failed", red())
            };
            out.push(Line::new(tr(id), color));
            let mut quoted = "";
            for claim in claims {
                // One sentence often makes several claims: quote it once, above them.
                if claim.quote != quoted {
                    quoted = &claim.quote;
                    out.push(Line::new(reveal(quoted).into_owned(), muted()));
                }
                let (verdict, color) = verdict_text(claim.verdict);
                out.push(Line::new(
                    format!("{} — {verdict}", claim_label(claim.kind)),
                    color,
                ));
            }
        }
    }
}

/// The records split into turns: each starts at its prompt. Newest turn first.
fn turns(records: &[EvidenceRecord]) -> Vec<&[EvidenceRecord]> {
    let mut starts: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, record)| matches!(record.item, EvidenceItem::Prompt { .. }))
        .map(|(index, _)| index)
        .collect();
    if starts.first() != Some(&0) && !records.is_empty() {
        starts.insert(0, 0);
    }
    let mut end = records.len();
    starts
        .into_iter()
        .rev()
        .map(|start| {
            let turn = &records[start..end];
            end = start;
            turn
        })
        .collect()
}

fn line_row(line: &Line, width: f32) -> El {
    let state_w = line.state.as_ref().map_or(0.0, |(state, _)| {
        text_width_px(state, FS_SMALL, false).ceil() + 8.0
    });
    let text = fit_text(&line.text, FS_SMALL, (width - state_w).max(60.0), false);
    let mut el = row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            El::text(text, FS_SMALL, line.color)
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    if let Some((state, color)) = &line.state {
        el = el.child(spacer()).child(
            El::text(state.clone(), FS_SMALL, *color)
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    }
    el
}

pub(super) fn evidence_body(state: &State, width: f32) -> (El, f32) {
    let records = state.evidence_records();
    let (mut commands, mut files, mut spent) = (0_usize, 0_usize, 0.0_f64);
    for record in records {
        match &record.item {
            EvidenceItem::Tool { command, .. } | EvidenceItem::Criterion { command, .. }
                if !command.is_empty() =>
            {
                commands += 1;
            }
            EvidenceItem::File { .. } => files += 1,
            EvidenceItem::Usage { cost_usd, .. } => spent += cost_usd,
            _ => {}
        }
    }
    let summary = tr_args(
        "chat_agents.evidence.summary",
        &[
            ("commands", Arg::Usize(commands)),
            ("files", Arg::Usize(files)),
            ("cost", Arg::Str(&cost(spent))),
        ],
    );
    let export = tr("chat_agents.evidence.export");
    let export_w = text_width_px(&export, FS_SMALL, false).ceil() + 28.0;
    let mut pills = vec![ToolPill::new(
        export,
        "evidence.export",
        export_w.max(80.0),
        false,
        |s: &mut State| {
            s.export_evidence();
        },
    )];
    // Offered for a finished chat; a run's ledger has no transcript to draft from.
    if state
        .evidence_session()
        .is_some_and(|session| state.can_save_as_skill(session))
    {
        let save = tr("sidebar_home.save_skill.button");
        let save_w = text_width_px(&save, FS_SMALL, false).ceil() + 28.0;
        pills.insert(
            0,
            ToolPill::new(
                save,
                "evidence.save_skill",
                save_w.max(80.0),
                false,
                State::save_shown_chat_as_skill,
            ),
        );
    }
    let mut blocks = vec![pill_toolbar(
        state,
        "evidence.toolbar",
        width,
        TOOLBAR_H,
        pills,
        Some((summary, FS_SMALL, muted(), 18.0)),
    )];
    let mut total = TOOLBAR_H + CARD_GAP;

    if records.is_empty() {
        let text = tr("chat_agents.evidence.nothing_recorded");
        blocks.push(
            col()
                .size(Size::Fixed(width), Size::Fixed(64.0))
                .fill(t().panel_surface)
                .border(t().border, 1.0)
                .radius(RADIUS_LG)
                .center()
                .child(fixed_label(&text, FS_SMALL, muted(), 16.0)),
        );
        total += 64.0 + CARD_GAP;
    }

    let inner = width - CARD_PAD * 2.0;
    let mut drawn = 0;
    let mut hidden = 0;
    for (turn_index, turn) in turns(records).into_iter().enumerate() {
        if drawn >= SHOWN_ROWS {
            hidden += turn.len();
            continue;
        }
        let mut lines = Vec::new();
        for record in turn {
            lines_of(record, &mut lines);
        }
        // A very long turn keeps its start and its latest records.
        if lines.len() > SHOWN_ROWS {
            hidden += lines.len() - SHOWN_ROWS;
            let cut = lines.len() - SHOWN_ROWS + 1;
            lines.drain(1..cut);
        }
        drawn += lines.len();
        let header = turn
            .first()
            .map_or_else(String::new, |record| match &record.item {
                EvidenceItem::Prompt {
                    provider, model, ..
                } => format!("{} · {provider}/{model}", clock(record.ts)),
                _ => clock(record.ts),
            });
        let header = fit_text(&header, FS_TINY, inner, false);
        let height = CARD_PAD * 2.0 + 18.0 + lines.len() as f32 * ROW_H;
        let mut card = col()
            .key(format!("evidence.turn.{turn_index}"))
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(t().panel_surface)
            .border(t().border, 1.0)
            .radius(RADIUS_LG)
            .padding(Edges::all(CARD_PAD))
            .child(fixed_label_medium(&header, FS_TINY, muted(), 18.0));
        for line in &lines {
            card = card.child(line_row(line, inner));
        }
        blocks.push(card);
        total += height + CARD_GAP;
    }
    if hidden > 0 {
        let text = tr_args("chat_agents.evidence.older", &[("n", Arg::Usize(hidden))]);
        blocks.push(fixed_label(&text, FS_SMALL, muted(), ROW_H));
        total += ROW_H + CARD_GAP;
    }
    total += 8.0;
    let body = col()
        .key("evidence.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(CARD_GAP)
        .children(blocks);
    (body, total)
}
