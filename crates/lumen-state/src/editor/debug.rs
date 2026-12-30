//! Debugging the open file: breakpoints in the gutter, a debug-adapter session, the stopped
//! position, stack frames and a lazy variables tree, and an evaluate console.
//! Adapter I/O is [`lumen_editor::debug::Client`]; this module owns what the UI shows.

mod breakpoints;
mod launch;
mod session;
mod view;
mod watch;
pub use self::breakpoints::BpRow;
use self::breakpoints::{assigned_on, valid_ident};
use self::launch::parse_exception_filters;
use self::session::{Parked, Prelaunch, Session, StartError};
pub use self::view::{
    Category, ConsoleLine, DebugView, Frame, Section, ThreadRow, VarRow, WatchRow,
};

use lumen_editor::debug::config;
mod reverse;
use lumen_editor::debug::store::{self, BpMark, BpSpec, FunctionBp};

use lumen_platform::process::find_program;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use lumen_editor::debug::{
    ADAPTERS, AdapterSpec, Client, Message, adapter_for_extension, adapter_for_type,
    attach_arguments, launch_arguments,
};
use lumen_input::KeyInput;
use serde_json::{Value, json};

use crate::status::StatusMessage;
use crate::{PickerKind, State};

const CONSOLE_LINES: usize = 500;
const HISTORY_LINES: usize = 50;

/// Why a request was sent: what its answer is for.
#[derive(Clone, Debug)]
enum Purpose {
    Initialize,
    Launch,
    /// The answer to `setBreakpoints` for this file.
    Breakpoints(PathBuf),
    FunctionBreakpoints,
    ExceptionBreakpoints,
    ConfigurationDone,
    Threads,
    Stack,
    Scopes,
    Variables(u64),
    Evaluate,
    /// A watch expression (by watch id).
    Watch(u64),
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    Stopped,
    Ended,
}

/// Where `line` of `before` sits in `after`: unchanged lines around the edit keep their place
/// relative to it; a line inside it follows its own text, else stays where the edit is.
fn follow_line(before: &[&str], after: &[&str], line: usize) -> usize {
    let shared = before.len().min(after.len());
    let head = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let tail = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(shared - head)
        .take_while(|(a, b)| a == b)
        .count();
    if line < head {
        return line;
    }
    if line + tail >= before.len() {
        return (line + after.len()).saturating_sub(before.len());
    }
    let end = after.len() - tail;
    let text = before.get(line);
    (head..end)
        .filter(|at| after.get(*at) == text)
        .min_by_key(|at| at.abs_diff(line))
        .unwrap_or_else(|| line.min(end.saturating_sub(1).max(head)))
        .min(after.len().saturating_sub(1))
}

#[cfg(test)]
mod follow_line_tests {
    use super::follow_line;

    #[test]
    fn lines_follow_the_edits_around_them() {
        let before = ["a = 1", "b = 2", "charge(card)", "done()"];
        let pushed = ["", "a = 1", "b = 2", "charge(card)", "done()"];
        assert_eq!(follow_line(&before, &pushed, 2), 3);
        assert_eq!(follow_line(&before, &before[1..], 2), 1);
        let typed = ["a = 1", "b = 2", "charge(card, 1)", "done()"];
        assert_eq!(follow_line(&before, &typed, 2), 2);
        // Two separate edits at once, as multi-cursor typing makes them.
        let both = ["", "a = 1", "b = 2", "charge(card)", "", "done()"];
        assert_eq!(follow_line(&before, &both, 2), 3);
    }
}

#[derive(Default)]
pub(crate) struct DebugState {
    /// Absolute file path → zero-based line → what the breakpoint does.
    pub(crate) breakpoints: BTreeMap<PathBuf, BTreeMap<usize, BpSpec>>,
    pub(crate) function_bps: Vec<FunctionBp>,
    /// Exception filter ids (from the adapter's capabilities) that stop the program.
    pub(crate) exception_filters: BTreeSet<String>,
    exception_options: Vec<(String, String)>,
    pub(crate) watches: Vec<WatchRow>,
    next_watch: u64,
    /// Breakpoints the adapter could not verify: file and zero-based line.
    unverified: BTreeSet<(PathBuf, usize)>,
    bp_ids: HashMap<i64, (PathBuf, usize)>,
    /// Buffer text the breakpoint lines of each file were last placed against.
    placed_in: BTreeMap<PathBuf, String>,
    /// The workspace whose breakpoints are loaded (they are saved per workspace).
    loaded_for: Option<PathBuf>,
    client: Option<Client>,
    pub(crate) open: bool,
    adapter: String,
    program: String,
    phase: Option<Phase>,
    requests: HashMap<u64, Purpose>,
    next_token: u64,
    thread: i64,
    pub(crate) threads: Vec<ThreadRow>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) frame: usize,
    pub(crate) vars: Vec<VarRow>,
    next_var: u64,
    pub(crate) console: Vec<ConsoleLine>,
    pub(crate) console_input: String,
    pub(crate) console_focus: bool,
    history: Vec<String>,
    history_at: Option<usize>,
    pub(crate) section: Section,
    pub(crate) scroll: usize,
    session: Option<Session>,
    /// TCP port of the active adapter, when it was started in TCP mode.
    tcp_port: Option<u16>,
    /// Other sessions of a multi-session run, by slot; `parked[active]` is `None`.
    parked: Vec<Option<Parked>>,
    /// Slot index whose state the active fields above hold.
    active: usize,
    /// Child sessions requested by `startDebugging`, started after the current poll ends.
    pending_children: Vec<Session>,
    /// A pre-launch task running in the terminal before its sessions start.
    prelaunch: Option<Prelaunch>,
    next_task: u64,
    /// Locals of the stopped frame placed at their assignment lines in the open file.
    pub(crate) inline_values: Vec<(usize, String)>,
    /// True while polling sessions, so ending a session does not switch the active slot.
    polling: bool,
    /// Test hook: the adapter command line to use instead of a PATH lookup.
    pub(crate) adapter_override: Option<(PathBuf, Vec<String>)>,
}

impl DebugState {
    pub(crate) fn live(&self) -> bool {
        self.client.is_some()
    }

    pub(crate) fn phase(&self) -> Option<Phase> {
        self.phase
    }

    fn send(&mut self, command: &str, arguments: Value, purpose: Purpose) {
        self.next_token += 1;
        let token = self.next_token;
        let sent = self
            .client
            .as_mut()
            .and_then(|c| c.request(command, arguments, token));
        if sent.is_some() {
            self.requests.insert(token, purpose);
        }
    }

    fn log(&mut self, line: impl Into<String>) {
        self.log_as(Category::Console, line);
    }

    fn log_as(&mut self, category: Category, text: impl Into<String>) {
        self.console.push(ConsoleLine {
            category,
            text: text.into(),
        });
        if self.console.len() > CONSOLE_LINES {
            self.console.remove(0);
        }
    }
}

impl State {
    #[cfg(test)]
    pub(crate) fn set_debug_adapter_for_test(&mut self, command: PathBuf, args: Vec<String>) {
        self.code.tools.debug.adapter_override = Some((command, args));
    }

    /// `/debug [adapter program args…|run [name]|attach <adapter> <target>|continue|next|in|out|
    /// pause|stop|restart|disconnect|eval <expr>|break|fbreak|exception|watch|unwatch|thread|
    /// frame|configs|panel]`.
    pub fn handle_debug_command(&mut self, rest: &str) {
        self.ensure_debug_loaded();
        let rest = rest.trim();
        let (word, tail) = rest
            .split_once(char::is_whitespace)
            .map_or((rest, ""), |(w, t)| (w, t.trim()));
        match word {
            "" | "panel" => {
                let dbg = &mut self.code.tools.debug;
                dbg.open = if word.is_empty() {
                    !dbg.live() || !dbg.open
                } else {
                    !dbg.open
                };
                if self.code.tools.debug.open {
                    self.status = StatusMessage::info(self.debug_usage());
                }
            }
            "break" | "b" => self.debug_break_command(tail),
            "fbreak" | "function" => self.debug_function_break(tail),
            "exception" | "exceptions" => self.debug_exception_command(tail),
            "watch" => self.debug_watch_command(tail, false),
            "unwatch" => self.debug_watch_command(tail, true),
            "clear" => {
                let dbg = &mut self.code.tools.debug;
                let paths: Vec<PathBuf> = dbg.breakpoints.keys().cloned().collect();
                dbg.breakpoints.clear();
                dbg.function_bps.clear();
                self.save_debug_state();
                if self.code.tools.debug.live() {
                    for path in &paths {
                        self.send_breakpoints(path);
                    }
                    self.send_function_breakpoints();
                }
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.all_breakpoints_removed"));
            }
            "continue" | "c" => self.debug_control("continue"),
            "next" | "over" | "n" => self.debug_control("next"),
            "in" | "stepin" | "step" => self.debug_control("stepIn"),
            "out" | "stepout" => self.debug_control("stepOut"),
            "pause" => self.debug_control("pause"),
            "stop" | "quit" => self.debug_stop(&lumen_i18n::tr("state.msg.debug_session_stopped")),
            "disconnect" | "detach" => {
                self.debug_end_active(&lumen_i18n::tr("state.msg.debugger_disconnected"), false)
            }
            "restart" => self.debug_restart(),
            "eval" => self.debug_evaluate(tail),
            "thread" => match tail.parse::<i64>() {
                Ok(id) => self.debug_select_thread(id),
                Err(_) => {
                    self.status = StatusMessage::info(lumen_i18n::tr("state.msg.debug_thread_id"))
                }
            },
            "frame" => match tail.parse::<usize>() {
                Ok(n) => self.debug_select_frame(n.saturating_sub(1)),
                Err(_) => {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.debug_frame_number"))
                }
            },
            "configs" | "configurations" => self.debug_list_configs(),
            "run" | "launch" => self.debug_run(tail),
            "attach" => {
                let (adapter, target) = tail
                    .split_once(char::is_whitespace)
                    .map_or((tail, ""), |(a, t)| (a, t.trim()));
                self.debug_attach(adapter, target);
            }
            adapter => {
                let mut parts = tail.split_whitespace();
                let program = parts.next().map(str::to_owned);
                let args: Vec<String> = parts.map(str::to_owned).collect();
                match program {
                    Some(program) => self.debug_start(adapter, &program, &args),
                    None => self.status = StatusMessage::info(self.debug_usage()),
                }
            }
        }
    }

    fn debug_usage(&self) -> String {
        let found: Vec<&str> = ADAPTERS
            .iter()
            .filter(|a| find_program(a.command).is_some())
            .map(|a| a.name)
            .collect();
        let installed = if found.is_empty() {
            lumen_i18n::tr("state.msg.none_found_on_path")
        } else {
            found.join(", ")
        };
        lumen_i18n::tr_args(
            "state.msg.debug_adapters_adapters_debug_run_configuration_debug_ad_0f4b683",
            &[(
                "adapters",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&installed)),
            )],
        )
    }
}

#[cfg(test)]
use self::breakpoints::parse_bp_tail;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoint_options_are_read_in_any_order() {
        let (line, spec) = parse_bp_tail("12 if i > 3 && ok hit 4 log value is {i}");
        assert_eq!(line, Some(11));
        assert_eq!(spec.condition.as_deref(), Some("i > 3 && ok"));
        assert_eq!(spec.hit_count.as_deref(), Some("4"));
        assert_eq!(spec.log_message.as_deref(), Some("value is {i}"));
        let (line, spec) = parse_bp_tail("hit >= 2");
        assert_eq!(line, None);
        assert_eq!(spec.hit_count.as_deref(), Some(">= 2"));
        assert_eq!(parse_bp_tail("").1, BpSpec::default());
        assert_eq!(parse_bp_tail("7").0, Some(6));
        assert_eq!(
            parse_bp_tail("if").1,
            BpSpec::default(),
            "a keyword alone is empty"
        );
    }
}
