use super::*;

pub(super) fn push_remote_message(messages: &mut Vec<(Role, String)>, role: Role, content: String) {
    if let Some((last_role, last_content)) = messages.last_mut()
        && *last_role == role
    {
        last_content.push_str("\n\n");
        last_content.push_str(&content);
        return;
    }
    messages.push((role, content));
}

/// Split a measured total across the four estimate buckets in proportion to their estimates.
pub(super) fn scale_breakdown(parts: [usize; 4], total_est: usize, measured: usize) -> [usize; 4] {
    if total_est == 0 {
        return [measured, 0, 0, 0];
    }
    let mut out = [0usize; 4];
    let mut assigned = 0usize;
    for (index, part) in parts.iter().enumerate() {
        let scaled = part.saturating_mul(measured) / total_est;
        if let Some(slot) = out.get_mut(index) {
            *slot = scaled;
            assigned = assigned.saturating_add(scaled);
        }
    }
    if let Some((index, _)) = parts.iter().enumerate().max_by_key(|(_, value)| **value)
        && let Some(slot) = out.get_mut(index)
    {
        *slot = slot.saturating_add(measured.saturating_sub(assigned));
    }
    out
}

/// The Context panel rows for the project memory files.
pub(super) fn push_memory_rows(rows: &mut Vec<ContextPanelRow>, files: &[MemoryFileInfo]) {
    if files.is_empty() {
        rows.push(ContextPanelRow {
            key: "context.memory.none".into(),
            label: lumen_i18n::tr_source(&lumen_i18n::tr("korean.msg.memory_files")),
            value: lumen_i18n::tr(
                "korean.context.no_lumen_md_agents_md_or_claude_md_up_to_the_rep",
            ),
            emphasis: false,
        });
    } else {
        for (index, file) in files.iter().enumerate() {
            let mut value = lumen_i18n::tr_with(
                "korean.context.bytes",
                &[("file", &file.display), ("bytes", &file.bytes)],
            );
            if file.truncated {
                value = lumen_i18n::tr_with("korean.context.truncated", &[("base", &value)]);
            }
            value = lumen_i18n::tr_with(
                "sidebar_home.pins.memory_cost",
                &[
                    ("base", &value),
                    ("tokens", &format_context_tokens(file.tokens)),
                ],
            );
            if file.changed {
                value = lumen_i18n::tr_with("sidebar_home.pins.memory_held", &[("base", &value)]);
            }
            if !file.preview.is_empty() {
                value.push_str(&format!(" — {}", file.preview));
            }
            rows.push(ContextPanelRow {
                key: format!("context.memory.{index}"),
                label: lumen_i18n::tr("korean.context.memory_file"),
                value,
                emphasis: file.truncated || file.changed,
            });
        }
    }
}

impl State {
    /// Rows shown in the Context panel for the active session and model.
    pub fn context_panel_rows(&self) -> Vec<ContextPanelRow> {
        let summary = self.context_summary();
        let usage = summary.usage;
        let mut rows = vec![
            ContextPanelRow {
                key: "context.used".into(),
                label: lumen_i18n::tr_source("Context used"),
                value: lumen_i18n::tr_with(
                    "korean.context.tokens",
                    &[
                        ("used", &format_context_tokens(usage.used_tokens)),
                        ("window", &format_context_tokens(usage.window_tokens)),
                        ("percent", &usage.percent),
                        ("quality", &usage.quality()),
                    ],
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.budget".into(),
                label: lumen_i18n::tr_source("Input budget"),
                value: lumen_i18n::tr_with(
                    "korean.context.input_reserved_for_output",
                    &[
                        ("input", &format_context_tokens(usage.input_budget)),
                        ("reserved", &format_context_tokens(usage.output_reserve)),
                    ],
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.breakdown".into(),
                label: lumen_i18n::tr_source("Breakdown"),
                value: lumen_i18n::tr_with(
                    "korean.context.system_memory_history_draft",
                    &[
                        ("system", &summary.system_tokens),
                        ("memory", &summary.memory_tokens),
                        ("history", &summary.history_tokens),
                        ("draft", &summary.draft_tokens),
                    ],
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.session".into(),
                label: lumen_i18n::tr_source("Transcript"),
                value: {
                    let mut value = lumen_i18n::tr_with(
                        "korean.context.messages_tool_calls",
                        &[
                            ("messages", &summary.messages),
                            ("calls", &summary.tool_calls),
                        ],
                    );
                    if summary.compacted {
                        value = lumen_i18n::tr_with(
                            "korean.context.summary_pinned",
                            &[("base", &value)],
                        );
                    }
                    if summary.omitted > 0 {
                        value = lumen_i18n::tr_with(
                            "korean.context.window_notes",
                            &[("base", &value), ("n", &summary.omitted)],
                        );
                    }
                    value
                },
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.usage".into(),
                label: lumen_i18n::tr_source(&lumen_i18n::tr("korean.msg.session_usage")),
                value: lumen_i18n::tr_with(
                    "korean.context.tokens_cached",
                    &[
                        ("tokens", &summary.session_tokens),
                        ("cached", &summary.session_cached_tokens),
                        ("cost", &format!("{:.4}", summary.session_cost)),
                    ],
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.model".into(),
                label: lumen_i18n::tr_source("Model"),
                value: lumen_i18n::tr_with(
                    "korean.context.family_window",
                    &[
                        ("model", &summary.model_label),
                        ("family", &summary.family),
                        ("window", &format_context_tokens(usage.window_tokens)),
                    ],
                ),
                emphasis: false,
            },
        ];
        let (tokens, messages) = self.shaken_totals_cached();
        if messages > 0 {
            rows.push(ContextPanelRow {
                key: "context.shaken".into(),
                label: lumen_i18n::tr("shake.panel.label"),
                value: lumen_i18n::tr_args(
                    "shake.panel.value",
                    &[
                        (
                            "tokens",
                            lumen_i18n::Arg::Str(&format_context_tokens(tokens)),
                        ),
                        ("messages", lumen_i18n::Arg::Usize(messages)),
                    ],
                ),
                emphasis: false,
            });
        }
        push_memory_rows(&mut rows, &summary.memory_files);
        rows
    }

    /// `(tokens saved, messages)` of the shake marks in force on the chat on screen.
    pub(super) fn shaken_totals_cached(&self) -> (usize, usize) {
        let Some(session) = self.active_session() else {
            return (0, 0);
        };
        let key = (
            session.id.clone(),
            session.messages.len(),
            session.updated,
            self.models.provider.clone(),
            self.models.model.clone(),
        );
        if let Some(cache) = self.chat.context.shaken.borrow().as_ref()
            && cache.key == key
        {
            return cache.totals;
        }
        let totals = crate::chat_shake::shaken_totals(
            &session.messages,
            &self.models.provider,
            &self.models.model,
        );
        *self.chat.context.shaken.borrow_mut() = Some(ShakenCache { key, totals });
        totals
    }
}
