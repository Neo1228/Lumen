//! The `/git` command family.

use super::*;
use crate::State;
use crate::git::secrets::{self, Accepted, StopKind, Warnings};
use crate::util::keyword_arg;
use lumen_common::proc::shell_word;
use lumen_common::secrets::outgoing::Outgoing;
use lumen_common::secrets::scan::Leak;
use lumen_git::scm::operation;
use lumen_git::{GitError, git_command, run_git_in, run_shell_in};

const GIT_USAGE: &str = "Usage: /git status|panel|diff|log|stage [path]|unstage [path]|commit <msg>|amend [msg]|push|force-push|pull|fetch|sync|pr <title>";

impl State {
    pub(crate) fn handle_git_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() || trimmed == "status" {
            self.git_status();
        } else if let Some(rest) = keyword_arg(trimmed, "diff") {
            self.open_git_diff(rest);
        } else if trimmed == "panel" || trimmed == "scm" {
            self.set_inspector_tab(InspectorTab::SourceControl);
        } else if matches!(trimmed, "pull" | "fetch" | "sync") {
            self.git_remote_command(trimmed);
        } else if trimmed == "log" {
            self.git_task(&["log", "--oneline", "-8"], |s, result| match result {
                Ok(text) => s.push_system(text),
                Err(err) => s.push_system(lumen_i18n::tr_with(
                    "korean.msg.git_log_failed",
                    &[("err", &err)],
                )),
            });
        } else if let Some(path) = keyword_arg(trimmed, "stage") {
            self.git_stage(path.trim());
        } else if let Some(path) = keyword_arg(trimmed, "unstage") {
            self.git_unstage(path.trim());
        } else if let Some(message) = keyword_arg(trimmed, "amend") {
            self.git_amend(message.trim());
        } else if let Some(message) = keyword_arg(trimmed, "commit") {
            self.git_commit(message.trim());
        } else if trimmed == "push"
            || trimmed == "force-push"
            || trimmed == "push --force-with-lease"
        {
            self.git_push(trimmed != "push");
        } else if let Some(title) = keyword_arg(trimmed, "pr") {
            self.git_pull_request(title.trim());
        } else {
            self.push_system(lumen_i18n::tr_source(GIT_USAGE));
        }
    }

    /// `/git pull|fetch|sync`: the commands of the Source Control panel, with its queue and its
    /// honest error reporting.
    fn git_remote_command(&mut self, which: &str) {
        match which {
            "pull" => self.scm_pull(),
            "fetch" => self.scm_fetch(),
            _ => self.scm_sync(),
        }
    }

    fn git_status(&mut self) {
        self.git_task(
            &["status", "--short", "--branch"],
            |s, result| match result {
                Ok(text) => s.push_system(if text.trim().is_empty() {
                    "(clean)".to_owned()
                } else {
                    text
                }),
                Err(err) => s.push_system(lumen_i18n::tr_with(
                    "korean.msg.git_status_failed",
                    &[("err", &err)],
                )),
            },
        );
    }

    fn git_stage(&mut self, path: &str) {
        let args: Vec<&str> = if path.is_empty() {
            vec!["add", "-A"]
        } else {
            vec!["add", "--", path]
        };
        let shown = path.to_owned();
        self.git_task(&args, move |s, result| match result {
            Ok(_) => s.push_system(format!(
                "Staged {}",
                if shown.is_empty() {
                    lumen_i18n::tr_source("all changes")
                } else {
                    shown
                }
            )),
            Err(err) => s.push_system(lumen_i18n::tr_with(
                "korean.msg.git_add_failed",
                &[("err", &err)],
            )),
        });
    }

    fn git_unstage(&mut self, path: &str) {
        let args: Vec<&str> = if path.is_empty() {
            vec!["restore", "--staged", "."]
        } else {
            vec!["restore", "--staged", "--", path]
        };
        let shown = path.to_owned();
        self.git_task(&args, move |s, result| match result {
            Ok(_) => {
                s.push_system(format!(
                    "Unstaged {}",
                    if shown.is_empty() {
                        lumen_i18n::tr_source("all changes")
                    } else {
                        shown
                    }
                ));
                s.save();
            }
            Err(err) => s.push_system(lumen_i18n::tr_with(
                "korean.msg.git_unstage_failed",
                &[("err", &err)],
            )),
        });
    }

    fn git_amend(&mut self, message: &str) {
        let args: Vec<&str> = if message.is_empty() {
            vec!["commit", "--amend", "--no-edit"]
        } else {
            vec!["commit", "--amend", "-m", message]
        };
        self.gated_git(&args, Accepted::default(), |s, result| match result {
            Ok(text) => {
                s.push_system(if text.trim().is_empty() {
                    lumen_i18n::tr("korean.msg.amended_commit")
                } else {
                    text
                });
                s.save();
            }
            Err(err) => s.push_system(lumen_i18n::tr_with(
                "korean.msg.git_amend_failed",
                &[("err", &err)],
            )),
        });
    }

    fn git_commit(&mut self, message: &str) {
        if message.is_empty() {
            self.push_system(lumen_i18n::tr("korean.msg.usage_git_commit_message"));
            return;
        }
        let args = ["commit", "-m", message];
        self.gated_git(&args, Accepted::default(), |s, result| match result {
            Ok(text) => {
                s.push_system(text);
                s.save();
            }
            Err(err) => s.push_system(lumen_i18n::tr_with(
                "korean.msg.git_commit_failed",
                &[("err", &err)],
            )),
        });
    }

    fn git_push(&mut self, force: bool) {
        let args: Vec<&str> = if force {
            vec!["push", "--force-with-lease"]
        } else {
            vec!["push"]
        };
        self.gated_git(&args, Accepted::default(), move |s, result| match result {
            Ok(text) => {
                s.push_system(if text.trim().is_empty() {
                    if force {
                        "Force-pushed with lease".into()
                    } else {
                        "Pushed".into()
                    }
                } else {
                    text
                });
                s.save();
            }
            Err(err) => {
                s.push_system(lumen_i18n::tr_with(
                    "korean.msg.git_failed_3",
                    &[
                        ("a1", &(if force { "force-push" } else { "push" })),
                        ("err", &err),
                    ],
                ));
                // The hook belongs to the workspace that pushed, not the one now open.
                let current = s.task_workspace().unwrap_or(&s.ws.cwd).to_path_buf();
                let payload = serde_json::json!({
                    "event": "on_git_output",
                    "operation": if force { "force-push" } else { "push" },
                    "error": err.to_string(),
                })
                .to_string();
                s.run_event_hooks(&current, "on_git_output", payload);
            }
        });
    }

    fn git_pull_request(&mut self, title: &str) {
        if title.is_empty() {
            self.push_system(lumen_i18n::tr("korean.msg.usage_git_pr_title"));
            return;
        }
        self.git_pull_request_gated(title.to_owned(), Vec::new());
    }

    /// `gh pr create` behind the secret gate: the title and the commits it publishes.
    fn git_pull_request_gated(&mut self, title: String, accepted: Vec<Leak>) {
        let draft = if self.pane_prefs().pr_draft {
            " --draft"
        } else {
            ""
        };
        let command = format!("gh pr create --fill{draft} --title {}", shell_word(&title));
        let (cwd, timeout) = (self.ws.cwd.clone(), self.ws.shell_timeout);
        self.spawn_task(
            command.clone(),
            move || {
                let mut warnings = Warnings::default();
                let result = secrets::read(&cwd, Outgoing::Push(None))
                    .and_then(|mut found| {
                        secrets::add_request_text(&mut found, &title, "");
                        secrets::judge(found, &accepted, true, &mut warnings)
                    })
                    .and_then(|()| run_shell_in(&cwd, &command, timeout));
                (title, result, warnings)
            },
            |s, (title, result, warnings)| {
                if let Some(warning) = warnings.text() {
                    s.push_system(warning);
                }
                match result {
                    Ok(text) => s.push_system(if text.trim().is_empty() {
                        lumen_i18n::tr("korean.msg.pr_command_finished")
                    } else {
                        text
                    }),
                    Err(GitError::Secrets(blocked)) => {
                        s.push_system(GitError::Secrets(blocked.clone()).to_string());
                        s.open_secret_stop(StopKind::PullRequest, blocked.leaks, move |s, ok| {
                            s.git_pull_request_gated(title, ok);
                        });
                    }
                    Err(err) => s.push_system(lumen_i18n::tr_with(
                        "korean.msg.pull_request_create_failed",
                        &[("err", &err)],
                    )),
                }
            },
        );
    }

    /// [`State::git_task`] behind the secret gate of commit and push.
    fn gated_git<F>(&mut self, args: &[&str], accepted: Accepted, done: F)
    where
        F: FnOnce(&mut State, Result<String, GitError>) + Send + 'static,
    {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let command = git_command(&words);
        let (cwd, timeout) = (self.ws.cwd.clone(), self.ws.shell_timeout);
        let data_dir = self.host.data_dir.clone();
        let cancel = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        if lumen_git::scm::rewrites_work(&words) {
            self.scm.ops.cancel = Some(std::sync::Arc::clone(&cancel));
        }
        self.spawn_task(
            command,
            move || {
                let mut warnings = Warnings::default();
                let result =
                    secrets::git_gate(&cwd, &args, &accepted, &mut warnings).and_then(|()| {
                        let words: Vec<&str> = args.iter().map(String::as_str).collect();
                        let started = operation::before(&cwd, &words, &data_dir)?;
                        let ran = if lumen_git::scm::rewrites_work(&words) {
                            lumen_git::scm::git_text_cancellable(&cwd, &words, &cancel)
                        } else {
                            run_git_in(&cwd, &words, timeout)
                        };
                        operation::after(&cwd, &words, &data_dir, &started);
                        ran
                    });
                (args, result, warnings)
            },
            move |s, (args, result, warnings)| {
                if !s.scm.ops.running {
                    s.scm.ops.cancel = None;
                }
                if let Some(warning) = warnings.text() {
                    s.push_system(warning);
                }
                let Err(GitError::Secrets(blocked)) = result else {
                    done(s, result);
                    return;
                };
                let push = blocked.push;
                s.push_system(GitError::Secrets(blocked.clone()).to_string());
                let kind = if push {
                    StopKind::Push
                } else {
                    StopKind::Commit
                };
                s.open_secret_stop(kind, blocked.leaks, move |s, leaks| {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    s.gated_git(&args, Accepted { push, leaks }, done);
                });
            },
        );
    }
}
