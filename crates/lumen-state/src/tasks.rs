//! Slow commands (git, shell, forge, browser) run on worker threads.
//!
//! A command handler validates its input, spawns the blocking part with
//! [`State::spawn_task`] and returns. `tick` polls the workers; when one finishes its
//! continuation runs on the UI thread and reports exactly the message the synchronous
//! code used to. While any task runs the status line reads `Working… <label>`.
//!
//! A task is never refused: past [`MAX_TASKS`] it waits for a slot. Callers set "loading" flags
//! that only the continuation clears, so a dropped continuation would leave them set for good.
//!
//! A task remembers the session and workspace that issued it. Its continuation runs with that
//! session as the active one, so `push_system` and friends post where the command was typed even
//! if the user has since moved on; the user's own session is restored afterwards. Continuations
//! that depend on the workspace ask [`State::task_workspace_is_current`].

use std::any::Any;
use std::path::{Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};

use crate::status::{StatusKind, StatusMessage};
use crate::{CenterTab, State};

/// Most background commands running at once; a runaway loop of `/git` must not spawn a thread
/// and a child process per line forever. The rest queue in order.
pub(crate) const MAX_TASKS: usize = 16;

enum TaskPoll {
    Pending,
    Lost,
    /// Finished: the continuation, with the result already bound.
    Done(Box<dyn FnOnce(&mut State)>),
}

/// Session and workspace that issued a task.
#[derive(Clone)]
pub(crate) struct TaskOrigin {
    session_id: String,
    workspace: PathBuf,
    /// Set while the continuation runs: the issuing session is the one the user is looking at.
    foreground: bool,
}

type Poll = Box<dyn FnMut() -> TaskPoll>;

/// A task's result with its type erased, so that queueing and polling are compiled once.
type Output = Box<dyn Any + Send>;

/// What reports a task's result on the UI thread.
type Report = Box<dyn FnOnce(&mut State, Output)>;

enum Work {
    /// Waiting for a slot; starting it spawns the worker.
    Queued(Box<dyn FnOnce() -> Poll>),
    Running(Poll),
}

/// A command for a worker thread, with the continuation that reports it.
pub(crate) struct Task {
    label: String,
    origin: TaskOrigin,
    work: Work,
}

impl State {
    /// Run `work` on a worker thread, then `done` on the UI thread with its result.
    #[track_caller]
    pub(crate) fn spawn_task<T: Send + 'static>(
        &mut self,
        label: impl Into<String>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut State, T) + 'static,
    ) {
        self.queue_task(
            label.into(),
            Box::new(move || Box::new(work()) as Output),
            Box::new(move |state, output| {
                // `work` made the value just above, so it is always a `T`.
                if let Ok(value) = output.downcast() {
                    done(state, *value);
                }
            }),
        );
    }

    fn queue_task(
        &mut self,
        label: String,
        work: Box<dyn FnOnce() -> Output + Send>,
        done: Report,
    ) {
        self.status = StatusMessage::working(&label);
        let language = self.lang();
        let start = move || -> Poll {
            let job = Job::spawn(move || {
                lumen_i18n::set_current(language);
                work()
            });
            let mut done = Some(done);
            Box::new(move || match job.poll() {
                JobPoll::Pending => TaskPoll::Pending,
                JobPoll::Lost => TaskPoll::Lost,
                JobPoll::Done(value) => match done.take() {
                    Some(done) => TaskPoll::Done(Box::new(move |state| done(state, value))),
                    None => TaskPoll::Lost,
                },
            })
        };
        let origin = TaskOrigin {
            session_id: self
                .active_session()
                .map(|session| session.id.clone())
                .unwrap_or_default(),
            workspace: self.ws.cwd.clone(),
            foreground: false,
        };
        self.host.tasks.push(Task {
            label,
            origin,
            work: Work::Queued(Box::new(start)),
        });
        self.start_queued_tasks();
    }

    /// Give waiting tasks the free slots, oldest first.
    fn start_queued_tasks(&mut self) {
        let mut running = self
            .host
            .tasks
            .iter()
            .filter(|task| matches!(task.work, Work::Running(_)))
            .count();
        for index in 0..self.host.tasks.len() {
            if running >= MAX_TASKS {
                return;
            }
            if matches!(self.host.tasks[index].work, Work::Running(_)) {
                continue;
            }
            let task = self.host.tasks.remove(index);
            let work = match task.work {
                Work::Queued(start) => Work::Running(start()),
                running @ Work::Running(_) => running,
            };
            self.host.tasks.insert(index, Task { work, ..task });
            running += 1;
        }
    }

    /// False when a new task would have to wait for a slot; periodic refreshes skip then.
    pub(crate) fn can_spawn_task(&self) -> bool {
        self.host.tasks.len() < MAX_TASKS
    }

    /// True while a background command is still running.
    #[cfg(test)]
    pub(crate) fn has_running_tasks(&self) -> bool {
        !self.host.tasks.is_empty()
    }

    /// Apply finished tasks. Returns true when any continuation ran.
    pub(crate) fn poll_tasks(&mut self) -> bool {
        if self.host.tasks.is_empty() {
            return false;
        }
        let mut changed = false;
        for mut task in std::mem::take(&mut self.host.tasks) {
            let poll = match &mut task.work {
                Work::Running(poll) => poll(),
                Work::Queued(_) => TaskPoll::Pending,
            };
            match poll {
                TaskPoll::Pending => self.host.tasks.push(task),
                TaskPoll::Done(done) => {
                    self.run_in_origin(task.origin, done);
                    changed = true;
                }
                TaskPoll::Lost => {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.background_command_failed_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(task.label))),
                        )],
                    ));
                    self.record_error(
                        &lumen_i18n::tr("state.msg.background_command_failed"),
                        &task.label,
                    );
                    changed = true;
                }
            }
        }
        self.start_queued_tasks();
        if changed && self.host.tasks.is_empty() && self.status.kind() == StatusKind::Working {
            self.status = StatusMessage::ready();
        }
        changed
    }

    /// Run a finished task's continuation with its issuing session active (falling back to the
    /// current one when that session is gone). The user's session is restored afterwards unless
    /// the continuation itself moved to another one (`/worktree new` opens a session).
    fn run_in_origin(&mut self, mut origin: TaskOrigin, done: Box<dyn FnOnce(&mut State)>) {
        let user = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let target = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == origin.session_id);
        let moved = target.filter(|index| *index != self.active_index());
        if let Some(index) = moved {
            self.chats.active = index;
            self.follow_draft(&user);
        }
        origin.foreground = moved.is_none();
        let issuing = origin.session_id.clone();
        let user_on_chat = self.center_tab() == CenterTab::Chat;
        let messages_before = self.message_count_of(&issuing);
        self.host.task_origin = Some(origin);
        done(self);
        self.host.task_origin = None;
        // Unread dot: output that lands where the user is not looking waits for them.
        let off_screen = moved.is_some() || !user_on_chat;
        if off_screen && self.message_count_of(&issuing) > messages_before {
            self.mark_unread(&issuing);
        }
        let still_there = moved.is_some()
            && self
                .active_session()
                .is_some_and(|session| session.id == issuing);
        if still_there && let Some(index) = self.chats.sessions.iter().position(|s| s.id == user) {
            self.chats.active = index;
            self.follow_draft(&issuing);
        }
    }

    fn message_count_of(&self, session_id: &str) -> usize {
        self.chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .map_or(0, |session| session.messages.len())
    }

    fn mark_unread(&mut self, session_id: &str) {
        if let Some(session) = self
            .chats
            .sessions
            .iter_mut()
            .find(|session| session.id == session_id)
        {
            session.unread = true;
        }
    }

    /// Workspace that issued the task whose continuation is running; `None` outside one.
    pub(crate) fn task_workspace(&self) -> Option<&Path> {
        self.host
            .task_origin
            .as_ref()
            .map(|origin| origin.workspace.as_path())
    }

    /// False when the workspace changed while the running task's command was in flight.
    pub(crate) fn task_workspace_is_current(&self) -> bool {
        self.task_workspace()
            .is_none_or(|workspace| workspace == self.ws.cwd)
    }

    /// True when the running continuation's session is on screen (also true outside a task).
    pub(crate) fn task_in_foreground(&self) -> bool {
        self.host
            .task_origin
            .as_ref()
            .is_none_or(|origin| origin.foreground)
    }
}
