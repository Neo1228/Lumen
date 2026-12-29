use super::*;

/// The ledger as a report a person can read.
pub(super) fn markdown(records: &[EvidenceRecord]) -> String {
    let mut out = String::from("# Evidence ledger\n");
    for record in records {
        match &record.item {
            EvidenceItem::Prompt {
                text,
                provider,
                model,
            } => {
                out.push_str(&format!(
                    "\n## Turn at {} UTC on {provider}/{model}\n\n",
                    utc(record.ts)
                ));
                for line in text.lines() {
                    out.push_str(&format!("> {line}\n"));
                }
                out.push('\n');
            }
            EvidenceItem::Tool {
                name,
                detail,
                status,
                command,
                exit,
                ..
            } => {
                let what = if command.is_empty() {
                    lumen_core::session::tool_target(name, detail)
                } else {
                    command
                };
                let exit = exit.map_or_else(String::new, |code| format!(", exit {code}"));
                out.push_str(&format!("- {name} `{}`: {status}{exit}\n", one_line(what)));
            }
            EvidenceItem::File {
                path,
                added,
                removed,
                during_turn,
            } => {
                let whose = if *during_turn {
                    ", changed during the turn, not by the agent"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "- changed `{path}` (+{added} -{removed}){whose}\n"
                ));
            }
            EvidenceItem::Approval {
                tool,
                detail,
                allowed,
                by,
            } => {
                let answer = if *allowed { "allowed" } else { "denied" };
                let by = if by.is_empty() {
                    String::new()
                } else {
                    format!(" (by {})", one_line(by))
                };
                out.push_str(&format!("- {answer} {tool}: `{}`{by}\n", one_line(detail)));
            }
            EvidenceItem::Usage {
                model,
                purpose,
                input_tokens,
                output_tokens,
                cached_tokens,
                cost_usd,
                ..
            } => out.push_str(&format!(
                "- usage {model} ({purpose}): {input_tokens} in ({cached_tokens} cached), \
                 {output_tokens} out, ${cost_usd:.6}\n"
            )),
            EvidenceItem::CacheBreak { cause, model, .. } => {
                out.push_str(&format!("- cache miss ({cause}) for {model}\n"));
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
                let verdict = if *passed { "passed" } else { "failed" };
                let how = if command.is_empty() {
                    by.clone()
                } else {
                    format!("`{}`", one_line(command))
                };
                out.push_str(&format!(
                    "- task {task}, criterion {number} {verdict} ({how}): {}\n",
                    one_line(text)
                ));
            }
            EvidenceItem::Reply { ok, claims, .. } => {
                let end = if *ok { "finished" } else { "failed" };
                out.push_str(&format!("- turn {end}\n"));
                for claim in claims {
                    out.push_str(&format!(
                        "  - claim {:?}: {:?} — \"{}\"\n",
                        claim.kind,
                        claim.verdict,
                        one_line(&claim.quote)
                    ));
                }
            }
        }
    }
    out
}

pub(super) fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ").replace('`', "'")
}

/// `YYYY-MM-DD HH:MM` for a Unix timestamp.
pub(super) fn utc(ts: u64) -> String {
    format!(
        "{} {:02}:{:02}",
        crate::stats::day_key(ts),
        ts / 3_600 % 24,
        ts / 60 % 60
    )
}

impl State {
    /// Write the shown chat's ledger as JSON lines and as a readable Markdown report under
    /// `<data dir>/exports/`. Returns the report's path.
    pub fn export_evidence(&mut self) -> Option<PathBuf> {
        let (session, records) = self.chat.evidence.page.as_ref()?;
        if records.is_empty() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("chat_agents.evidence.nothing_recorded"));
            return None;
        }
        let dir = self.host.data_dir.join("exports");
        let stem = format!(
            "evidence-{}-{}",
            file_name(session).trim_end_matches(".jsonl"),
            now_secs()
        );
        let mut lines = String::new();
        for record in records {
            if let Ok(line) = serde_json::to_string(record) {
                lines.push_str(&line);
                lines.push('\n');
            }
        }
        let report = dir.join(format!("{stem}.md"));
        let written = fs::create_dir_all(&dir)
            .and_then(|()| {
                lumen_core::fsutil::write_private(&dir.join(format!("{stem}.jsonl")), lines)
            })
            .and_then(|()| lumen_core::fsutil::write_private(&report, markdown(records)));
        match written {
            Ok(()) => {
                let shown = report.display().to_string();
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "chat_agents.evidence.exported",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&shown)),
                    )],
                ));
                Some(report)
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "chat_agents.evidence.export_failed",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                None
            }
        }
    }

    /// A chat was deleted: set its ledger aside while the delete can be undone.
    pub(crate) fn evidence_trash(&mut self, session: &str) {
        self.chat.evidence.cache.get_mut().remove(session);
        if self
            .chat
            .evidence
            .page
            .as_ref()
            .is_some_and(|(shown, _)| shown == session)
        {
            self.chat.evidence.page = None;
        }
        let path = ledger_path(&self.host.data_dir, session);
        if path.exists() {
            // Written first: the trashed ledger must never look abandoned to another process.
            let _ = fs::write(path.with_extension(UNDOABLE), b"");
            let _ = fs::rename(&path, path.with_extension(TRASH));
        }
    }

    pub(crate) fn evidence_restore(&mut self, session: &str) {
        let path = ledger_path(&self.host.data_dir, session);
        let trashed = path.with_extension(TRASH);
        if trashed.exists() {
            self.chat.evidence.cache.get_mut().remove(session);
            let _ = fs::remove_file(path.with_extension(UNDOABLE));
            let _ = fs::rename(trashed, path);
        }
    }

    /// Earlier deletes can no longer be undone.
    pub(crate) fn evidence_purge_deleted(&mut self) {
        let given_up = self
            .deleted_transcripts()
            .map(|session| file_name(&session.id).replace(".jsonl", ""))
            .collect();
        purge_trash(&self.host.data_dir, &given_up);
    }
}
