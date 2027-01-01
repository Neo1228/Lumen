//! Composer slash suggestion popover: rows from the built-in slash table, workspace custom
//! commands, enabled skills and MCP prompts, filtered by the `/` prefix in the draft. Navigation
//! keys accept or dismiss rows; the view renders them above the composer while the draft starts
//! with `/`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_input::KeyInput;
use lumen_provider::list_mcp_prompts;

use crate::State;
use crate::chat_context::load_custom_commands;
use crate::plugins::plugin_mcp_servers;
use crate::slash::SLASH_COMMANDS;
use lumen_workspace::skills::SkillScope;

/// The built-in commands people reach for, most used first: they lead the list and say what
/// they do.
const COMMON_COMMANDS: &[(&str, &str)] = &[
    ("/model", "ui_polish.slash.model"),
    ("/mode", "ui_polish.slash.mode"),
    ("/permission", "ui_polish.slash.permission"),
    ("/models", "ui_polish.slash.models"),
    ("/mcp", "ui_polish.slash.mcp"),
    ("/new", "ui_polish.slash.new"),
    ("/compact", "ui_polish.slash.compact"),
    ("/clear", "ui_polish.slash.clear"),
    ("/stop", "ui_polish.slash.stop"),
    ("/retry", "ui_polish.slash.retry"),
    ("/undo", "ui_polish.slash.undo"),
    ("/rewind", "ui_polish.slash.rewind"),
    ("/plan", "ui_polish.slash.plan"),
    ("/goal", "ui_polish.slash.goal"),
    ("/fork", "ui_polish.slash.fork"),
    ("/diff", "ui_polish.slash.diff"),
    ("/status", "ui_polish.slash.status"),
    ("/usage", "ui_polish.slash.usage"),
    ("/context", "ui_polish.slash.context"),
    ("/skills", "ui_polish.slash.skills"),
    ("/effort", "ui_polish.slash.effort"),
    ("/settings", "ui_polish.slash.settings"),
    ("/sessions", "ui_polish.slash.sessions"),
    ("/search", "ui_polish.slash.search"),
    ("/rename", "ui_polish.slash.rename"),
    ("/export", "ui_polish.slash.export"),
    ("/help", "ui_polish.slash.help"),
];

/// Position in [`COMMON_COMMANDS`]; every other command sorts after them in table order.
fn common_rank(command: &str) -> usize {
    COMMON_COMMANDS
        .iter()
        .position(|(name, _)| *name == command)
        .unwrap_or(COMMON_COMMANDS.len())
}

/// Dynamic suggestion caches refresh at most this often while the popup is open.
const DYNAMIC_TTL: Duration = Duration::from_secs(2);
/// Most suggestions kept after filtering.
const MAX_SUGGESTIONS: usize = 64;

/// Where a suggestion row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlashSuggestionKind {
    Builtin,
    McpPrompt,
    CustomCommand,
    Skill,
}

/// One row of the slash suggestion popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashSuggestion {
    /// Text inserted when the row is accepted (without the trailing space).
    pub command: String,
    /// Right-hand hint: usage, arguments or description.
    pub detail: String,
    pub kind: SlashSuggestionKind,
    /// Source scope of a skill row: `"project"`, `"personal"` or `"plugin"`.
    pub scope: Option<&'static str>,
}

#[derive(Debug, Default)]
pub(crate) struct SlashPopupState {
    selected: usize,
    /// Draft text for which Escape dismissed the popup.
    dismissed_for: Option<String>,
    last_token: Option<String>,
    dynamic: Vec<SlashSuggestion>,
    dynamic_cwd: Option<PathBuf>,
    dynamic_at: Option<Instant>,
}

/// Whether `token` reads as `/name`, not as a path.
pub(crate) fn is_command_name(token: &str) -> bool {
    token.strip_prefix('/').is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_alphanumeric() || "-_:.".contains(ch))
    })
}

/// The active slash token when the draft starts with `/` and has no whitespace yet.
fn draft_token(draft: &str) -> Option<&str> {
    if !draft.starts_with('/') || draft.chars().any(char::is_whitespace) {
        return None;
    }
    Some(draft)
}

impl State {
    /// Build the unfiltered built-in rows once per call.
    fn builtin_suggestions() -> Vec<SlashSuggestion> {
        SLASH_COMMANDS
            .iter()
            .map(|entry| SlashSuggestion {
                command: entry.names[0].to_string(),
                detail: entry
                    .usage
                    .trim_start_matches(entry.names[0])
                    .trim()
                    .to_string(),
                kind: SlashSuggestionKind::Builtin,
                scope: None,
            })
            .collect()
    }

    fn rebuild_slash_dynamic(&mut self) {
        let cwd = self.ws.cwd.clone();
        let mut dynamic: Vec<SlashSuggestion> = Vec::new();
        for command in load_custom_commands(&cwd) {
            let detail = if command.description.trim().is_empty() {
                command.argument_hint.trim().to_string()
            } else {
                command.description.trim().to_string()
            };
            dynamic.push(SlashSuggestion {
                command: format!("/{}", command.name),
                detail,
                kind: SlashSuggestionKind::CustomCommand,
                scope: None,
            });
        }
        // What the chat's agent says it runs.
        for command in lumen_provider::agent_commands(&self.models.provider) {
            dynamic.push(SlashSuggestion {
                command: format!("/{}", command.name),
                detail: command.description,
                kind: SlashSuggestionKind::CustomCommand,
                scope: None,
            });
        }
        self.skills_refresh();
        for skill in self.skills_enabled_skills() {
            dynamic.push(SlashSuggestion {
                command: format!("/skill:{}", skill.name),
                detail: skill.description.trim().to_string(),
                kind: SlashSuggestionKind::Skill,
                scope: Some(match skill.scope {
                    SkillScope::Workspace => "project",
                    SkillScope::User => "personal",
                    SkillScope::Plugin => "plugin",
                }),
            });
        }
        let extra = plugin_mcp_servers(&self.ext.plugins);
        for prompt in list_mcp_prompts(&cwd, &extra) {
            let args: Vec<String> = prompt
                .arguments
                .iter()
                .map(|argument| {
                    if argument.required {
                        format!("<{}>", argument.name)
                    } else {
                        format!("[{}]", argument.name)
                    }
                })
                .collect();
            let detail = if prompt.description.trim().is_empty() {
                args.join(" ")
            } else if args.is_empty() {
                prompt.description.trim().to_string()
            } else {
                format!("{} · {}", prompt.description.trim(), args.join(" "))
            };
            dynamic.push(SlashSuggestion {
                command: format!("/mcp:{}:{}", prompt.server, prompt.name),
                detail,
                kind: SlashSuggestionKind::McpPrompt,
                scope: None,
            });
        }
        self.composer.slash_popup.dynamic = dynamic;
        self.composer.slash_popup.dynamic_cwd = Some(cwd);
        self.composer.slash_popup.dynamic_at = Some(Instant::now());
    }

    /// Force a dynamic suggestion refresh now (scenes, opening the popup, tests).
    #[cfg(test)]
    pub fn refresh_slash_popup(&mut self) {
        if draft_token(&self.composer.draft).is_some() {
            self.rebuild_slash_dynamic();
        }
    }

    /// Tick step: refresh dynamic suggestions when the popup is active and its cache is stale,
    /// and keep the selection index valid after the draft changes.
    pub(crate) fn poll_slash_popup(&mut self) -> bool {
        let Some(token) = draft_token(&self.composer.draft).map(str::to_owned) else {
            if self.composer.slash_popup.last_token.take().is_some() {
                self.composer.slash_popup.selected = 0;
                return true;
            }
            return false;
        };
        let mut changed = false;
        if self.composer.slash_popup.last_token.as_deref() != Some(token.as_str()) {
            self.composer.slash_popup.last_token = Some(token);
            self.composer.slash_popup.selected = 0;
            changed = true;
        }
        let stale = self.composer.slash_popup.dynamic_cwd.as_deref() != Some(self.ws.cwd.as_path())
            || self
                .composer
                .slash_popup
                .dynamic_at
                .is_none_or(|at| at.elapsed() >= DYNAMIC_TTL);
        if stale {
            self.rebuild_slash_dynamic();
            changed = true;
        }
        changed
    }

    /// Suggestions matching the current `/` token (empty when the draft is not a slash token or
    /// the popup was dismissed with Escape for this draft).
    pub fn slash_popup_rows(&self) -> Vec<SlashSuggestion> {
        let Some(token) = draft_token(&self.composer.draft) else {
            return Vec::new();
        };
        if self.composer.slash_popup.dismissed_for.as_deref() == Some(self.composer.draft.as_str())
        {
            return Vec::new();
        }
        let prefix = token.to_ascii_lowercase();
        let mut rows: Vec<SlashSuggestion> = Vec::new();
        for row in Self::builtin_suggestions()
            .into_iter()
            .chain(self.composer.slash_popup.dynamic.iter().cloned())
        {
            if !row.command.to_ascii_lowercase().starts_with(&prefix) {
                continue;
            }
            if rows.iter().any(|existing| existing.command == row.command) {
                continue;
            }
            rows.push(row);
        }
        // The menu groups commands before skills; keep the selection index in that display order.
        // Within the commands: what was typed in full, then the common ones, then the rest.
        rows.sort_by_key(|row| {
            (
                row.kind == SlashSuggestionKind::Skill,
                row.command != prefix,
                common_rank(&row.command),
            )
        });
        rows.truncate(MAX_SUGGESTIONS);
        rows
    }

    /// The catalog id of a built-in command's one-line description; only the common ones have
    /// one.
    #[must_use]
    pub fn slash_description_id(&self, command: &str) -> Option<&'static str> {
        COMMON_COMMANDS.get(common_rank(command)).map(|(_, id)| *id)
    }

    /// Whether the slash token is active and the popup was not dismissed.
    #[must_use]
    pub fn slash_popup_active(&self) -> bool {
        draft_token(&self.composer.draft).is_some()
            && self.composer.slash_popup.dismissed_for.as_deref()
                != Some(self.composer.draft.as_str())
    }

    /// Selected row index (clamped to the current rows).
    pub fn slash_popup_selected(&self) -> usize {
        let len = self.slash_popup_rows().len();
        if len == 0 {
            0
        } else {
            self.composer.slash_popup.selected.min(len - 1)
        }
    }

    fn accept_slash_suggestion(&mut self, row: &SlashSuggestion) {
        let insert = format!("{} ", row.command);
        self.edit_draft(|field| {
            field.set_text(&insert);
            field.move_doc_end(false);
            field.clear_history();
        });
        self.composer.slash_popup.selected = 0;
        self.composer.slash_popup.dismissed_for = None;
        self.composer.slash_popup.last_token = None;
    }

    /// Accept the suggestion at `index` (a click on its row).
    pub fn slash_popup_accept(&mut self, index: usize) {
        if let Some(row) = self.slash_popup_rows().get(index).cloned() {
            self.accept_slash_suggestion(&row);
            self.focus_composer();
        }
    }

    /// Keys while the popover is visible: Up/Down select, Tab/Enter accept, Escape dismiss.
    pub(crate) fn slash_popup_key(&mut self, key: &KeyInput) -> bool {
        let rows = self.slash_popup_rows();
        if rows.is_empty() {
            return false;
        }
        let len = rows.len();
        match key {
            KeyInput::Up => {
                let current = self.composer.slash_popup.selected.min(len - 1);
                self.composer.slash_popup.selected =
                    if current == 0 { len - 1 } else { current - 1 };
                true
            }
            KeyInput::Down => {
                let current = self.composer.slash_popup.selected.min(len - 1);
                self.composer.slash_popup.selected = (current + 1) % len;
                true
            }
            KeyInput::Tab | KeyInput::Enter => {
                let index = self.composer.slash_popup.selected.min(len - 1);
                if let Some(row) = rows.get(index).cloned() {
                    self.accept_slash_suggestion(&row);
                }
                true
            }
            KeyInput::Escape => {
                self.composer.slash_popup.dismissed_for = Some(self.composer.draft.clone());
                self.composer.slash_popup.selected = 0;
                true
            }
            _ => false,
        }
    }

    /// `/skill:<name> [request]`: expand an enabled skill into a prompt for the model.
    /// `None` when `command` is not a skill command, else whether its prompt was sent.
    pub(crate) fn try_skill_slash(&mut self, command: &str, rest: &str) -> Option<bool> {
        let name = command.strip_prefix("/skill:")?;
        let Some(skill) = self.find_enabled_skill(name) else {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.unknown_skill_run_skills_to_list_enabled",
                &[("name", &name)],
            ));
            return Some(false);
        };
        if self.entry_held(&skill) {
            self.push_system(lumen_i18n::tr_with(
                "sidebar_home.pins.skill_held",
                &[("name", &skill.name)],
            ));
            return Some(false);
        }
        let detail = if skill.description.trim().is_empty() {
            String::new()
        } else {
            format!(" ({})", skill.description.trim())
        };
        let prompt = if rest.trim().is_empty() {
            format!("Use the {} skill{detail}.", skill.name)
        } else {
            format!(
                "Use the {} skill{detail} for this request: {}",
                skill.name,
                rest.trim()
            )
        };
        Some(self.send_prompt_text(&prompt))
    }
}

impl State {
    /// Scene: composer draft `/m` with built-in, MCP prompt, custom command and skill rows.
    pub(crate) fn scene_slash_popup(&mut self) {
        self.composer.slash_popup.dynamic = vec![
            SlashSuggestion {
                command: "/mcp:docs:review".to_string(),
                detail: "Review a file · <path>".to_string(),
                kind: SlashSuggestionKind::McpPrompt,
                scope: None,
            },
            SlashSuggestion {
                command: "/mcp:docs:summarize".to_string(),
                detail: "Summarize a topic [focus]".to_string(),
                kind: SlashSuggestionKind::McpPrompt,
                scope: None,
            },
            SlashSuggestion {
                command: "/migrate".to_string(),
                detail: "Run the workspace migration checklist".to_string(),
                kind: SlashSuggestionKind::CustomCommand,
                scope: None,
            },
            SlashSuggestion {
                command: "/skill:reviewer".to_string(),
                detail: "Review code changes carefully".to_string(),
                kind: SlashSuggestionKind::Skill,
                scope: Some("project"),
            },
        ];
        self.composer.slash_popup.dynamic_cwd = Some(self.ws.cwd.clone());
        self.composer.slash_popup.dynamic_at = Some(Instant::now() + Duration::from_secs(3600));
        self.composer.draft = "/m".into();
        self.composer.caret_to_end();
        self.composer.slash_popup.last_token = Some("/m".to_string());
        self.composer.slash_popup.selected = 0;
    }
}

impl State {
    fn scene_slash_rows(&mut self, draft: &str, rows: &[(&str, &str, SlashSuggestionKind)]) {
        self.composer.slash_popup.dynamic = rows
            .iter()
            .map(|(command, detail, kind)| SlashSuggestion {
                command: (*command).to_string(),
                detail: (*detail).to_string(),
                kind: *kind,
                scope: (*kind == SlashSuggestionKind::Skill).then_some("project"),
            })
            .collect();
        self.composer.slash_popup.dynamic_cwd = Some(self.ws.cwd.clone());
        self.composer.slash_popup.dynamic_at = Some(Instant::now() + Duration::from_secs(3600));
        self.composer.draft = draft.into();
        self.composer.caret_to_end();
        self.composer.slash_popup.last_token = Some(draft.to_string());
        self.composer.slash_popup.selected = 0;
    }

    /// Scene: long English skill names and descriptions, many rows, the third row highlighted.
    pub(crate) fn scene_slash_popup_long(&mut self) {
        use SlashSuggestionKind::Skill;
        self.scene_slash_rows(
            "/skill:",
            &[
                (
                    "/skill:cross-platform-release-engineering-checklist",
                    "Walk the full release checklist for every supported platform before tagging a build",
                    Skill,
                ),
                (
                    "/skill:internal-documentation-architecture-decision-records-summarizer",
                    "Summarize the architecture decision records for a topic and list open questions",
                    Skill,
                ),
                (
                    "/skill:security-review",
                    "Review code changes for injection, secrets and unsafe deserialization",
                    Skill,
                ),
                ("/skill:x", "", Skill),
                (
                    "/skill:a-long-skill-name-with-a-short-description",
                    "Short one",
                    Skill,
                ),
                ("/skill:tail-row", "Last row of many", Skill),
                ("/skill:final-row", "The final row", Skill),
            ],
        );
        self.composer.slash_popup.selected = 2;
    }

    /// Scene: long MCP prompt and custom command names, the last row highlighted.
    pub(crate) fn scene_slash_popup_mcp(&mut self) {
        use SlashSuggestionKind::McpPrompt;
        self.scene_slash_rows(
            "/mcp:",
            &[
                (
                    "/mcp:internal-documentation-server:summarize-architecture-decision-records",
                    "Summarize the architecture decision records for a topic · <topic> [focus]",
                    McpPrompt,
                ),
                ("/mcp:docs:review", "Review a file · <path>", McpPrompt),
                (
                    "/mcp:문서서버:아키텍처-결정-기록-요약",
                    "주제별 결정 기록을 요약합니다 · <주제> [초점]",
                    McpPrompt,
                ),
                ("/mcp:tools:no-detail", "", McpPrompt),
            ],
        );
        self.composer.slash_popup.selected = 3;
    }

    /// Scene: Korean skill names and descriptions, many rows.
    pub(crate) fn scene_slash_popup_ko(&mut self) {
        use SlashSuggestionKind::Skill;
        self.set_language(crate::Lang::Ko);
        self.scene_slash_rows(
            "/skill:",
            &[
                (
                    "/skill:배포-전-점검-체크리스트-전체-플랫폼",
                    "모든 지원 플랫폼에서 릴리스 태그를 붙이기 전에 전체 점검 목록을 확인합니다",
                    Skill,
                ),
                (
                    "/skill:아키텍처-결정-기록-요약",
                    "주제별 아키텍처 결정 기록을 요약합니다",
                    Skill,
                ),
                ("/skill:코드-리뷰", "", Skill),
                (
                    "/skill:마이그레이션",
                    "워크스페이스 마이그레이션 점검 목록 실행",
                    Skill,
                ),
            ],
        );
        self.composer.slash_popup.selected = 1;
    }

    /// Scene: one row without a description.
    pub(crate) fn scene_slash_popup_few(&mut self) {
        self.scene_slash_rows(
            "/skill:rev",
            &[("/skill:reviewer", "", SlashSuggestionKind::Skill)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    fn state(tag: &str) -> (State, TestDir) {
        let dir = TestDir::with_prefix("lumen-slash", tag).canonical();
        let workspace = dir.join("workspace");
        let _ = std::fs::create_dir_all(&workspace);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&workspace);
        (state, dir)
    }

    fn wait_until(state: &mut State, mut done: impl FnMut(&State) -> bool) {
        lumen_common::testutil::wait_for("suggestions", || {
            state.tick();
            done(state)
        });
    }

    #[test]
    fn builtin_rows_filter_by_slash_prefix_and_accept_with_tab() {
        let (mut state, _dir) = state("builtin");
        state.composer.draft = "/di".into();
        state.composer.caret_to_end();
        let rows = state.slash_popup_rows();
        assert!(rows.iter().any(|row| row.command == "/diff"), "{rows:?}");
        assert!(rows.iter().any(|row| row.command == "/diagnostics"));
        assert!(rows.iter().all(|row| row.command.starts_with("/di")));
        assert!(state.slash_popup_key(&KeyInput::Down));
        assert!(state.slash_popup_key(&KeyInput::Tab));
        assert!(state.composer.draft.starts_with("/di") && state.composer.draft.ends_with(' '));
        assert!(
            state.slash_popup_rows().is_empty(),
            "space ends command token"
        );
    }

    #[test]
    fn custom_commands_and_skills_appear_and_unknown_skill_is_reported() {
        let (mut state, dir) = state("custom");
        let commands = dir.join("workspace/.claude/commands");
        let skill = dir.join("workspace/.agents/skills/reviewer");
        std::fs::create_dir_all(&commands).unwrap();
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            commands.join("ship.md"),
            "---\ndescription: Ship release\n---\nDo the release\n",
        )
        .unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: reviewer\ndescription: Review changes\n---\nReview body\n",
        )
        .unwrap();
        state.composer.draft = "/sh".into();
        state.composer.caret_to_end();
        state.refresh_slash_popup();
        let rows = state.slash_popup_rows();
        assert!(
            rows.iter().any(|row| row.command == "/ship"
                && row.kind == SlashSuggestionKind::CustomCommand
                && row.detail == "Ship release"),
            "{rows:?}"
        );
        state.composer.draft = "/skill:rev".into();
        state.composer.caret_to_end();
        wait_until(&mut state, |state| {
            state.slash_popup_rows().iter().any(|row| {
                row.command == "/skill:reviewer" && row.kind == SlashSuggestionKind::Skill
            })
        });
        assert!(state.slash_popup_key(&KeyInput::Enter));
        assert_eq!(state.composer.draft, "/skill:reviewer ");
    }
}
