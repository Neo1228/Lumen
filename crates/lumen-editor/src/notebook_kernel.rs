//! A Jupyter kernel kept alive behind a small Python driver (see `kernel_driver.py`). Finding
//! Python, starting it and talking to it all happen on a worker thread.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

use lumen_core::proc;
use serde_json::{Value, json};

const DRIVER: &str = include_str!("kernel_driver.py");
/// Longest reply line read from the driver.
const REPLY_LIMIT: u64 = 8 * 1024 * 1024;
/// How often a waiting worker checks whether it was told to stop.
const POLL: Duration = Duration::from_millis(30);
/// How long a kernel may take to shut down once its input is closed.
const SHUTDOWN: Duration = Duration::from_secs(3);

/// The interpreter that runs the driver: a program and the arguments before the kernel name.
pub type KernelProgram = (PathBuf, Vec<String>);

/// One code cell to run.
#[derive(Debug)]
pub struct CellRequest {
    /// Position of the cell in the notebook.
    pub index: usize,
    /// Source to execute.
    pub source: String,
}

/// What the kernel reports back.
#[derive(Debug)]
pub enum KernelEvent {
    /// A cell finished.
    Done {
        /// Position of the cell in the notebook.
        index: usize,
        /// The source that ran.
        source: String,
        /// Its outputs, as notebook JSON.
        outputs: Value,
        /// Execution count, when the kernel gave one.
        count: Option<u64>,
    },
    /// No Python interpreter was found.
    NoPython,
    /// The kernel cannot be used; `jupyter_client` when that package is missing.
    Failed(String),
}

/// A running kernel. Dropping it stops the worker and the kernel.
#[derive(Debug)]
pub struct KernelHost {
    requests: Sender<CellRequest>,
    events: Receiver<KernelEvent>,
}

impl KernelHost {
    /// Start kernel `name` for the workspace `cwd`; `program` overrides the Python lookup. The
    /// caller has asked about a Python of the project.
    ///
    /// # Errors
    /// When the worker thread cannot be started.
    pub fn start(program: Option<KernelProgram>, name: &str, cwd: &Path) -> Result<Self, String> {
        let (requests, request_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let name = name.to_owned();
        let cwd = cwd.to_path_buf();
        std::thread::Builder::new()
            .name("lumen-kernel".to_owned())
            .spawn(move || {
                let Some(program) = program.or_else(|| find_python(&cwd)) else {
                    let _ = event_tx.send(KernelEvent::NoPython);
                    return;
                };
                if let Err(detail) = serve(&program, &name, &cwd, &request_rx, &event_tx) {
                    let _ = event_tx.send(KernelEvent::Failed(detail));
                }
            })
            .map_err(|err| err.to_string())?;
        Ok(Self { requests, events })
    }

    /// Queue a cell.
    pub fn run(&self, request: CellRequest) {
        // A closed channel means the worker already reported why it stopped.
        let _ = self.requests.send(request);
    }

    /// Everything reported since the last call.
    #[must_use]
    pub fn events(&self) -> Vec<KernelEvent> {
        self.events.try_iter().collect()
    }
}

/// `LUMEN_NOTEBOOK_PYTHON`, else the workspace's virtual environment, else Python on `PATH`.
pub fn find_python(cwd: &Path) -> Option<KernelProgram> {
    if let Some(program) =
        proc::login_env::var_os("LUMEN_NOTEBOOK_PYTHON").filter(|p| !p.is_empty())
    {
        return Some((PathBuf::from(program), Vec::new()));
    }
    let venv = if cfg!(windows) {
        cwd.join(".venv").join("Scripts").join("python.exe")
    } else {
        cwd.join(".venv").join("bin").join("python")
    };
    if venv.is_file() {
        return Some((venv, Vec::new()));
    }
    let path = proc::login_env::var_os("PATH").unwrap_or_default();
    ["python3", "python"]
        .iter()
        .find_map(|name| proc::find_on_path(name, &path))
        .map(|program| (program, Vec::new()))
}

/// The `fatal` reason among the lines a dead driver left behind, or nothing.
fn last_words(lines: &Receiver<Value>) -> String {
    while let Ok(reply) = lines.recv_timeout(SHUTDOWN) {
        if let Some(problem) = reply.get("fatal").and_then(Value::as_str) {
            return problem.to_owned();
        }
    }
    String::new()
}

/// Run the driver and relay cells until the host is dropped or the kernel fails.
fn serve(
    program: &KernelProgram,
    name: &str,
    cwd: &Path,
    requests: &Receiver<CellRequest>,
    events: &Sender<KernelEvent>,
) -> Result<(), String> {
    let mut command = proc::command(&program.0);
    proc::withhold_lumen_secrets(&mut command);
    command
        .args(&program.1)
        .arg("-c")
        .arg(DRIVER)
        .arg(name)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = proc::spawn_group(&mut command).map_err(|err| err.to_string())?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        proc::kill_tree(&mut child);
        let _ = child.wait();
        return Err("no pipes to the kernel".to_owned());
    };
    let (line_tx, lines) = mpsc::channel::<Value>();
    let reader = std::thread::Builder::new()
        .name("lumen-kernel-read".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                let mut limited = std::io::Read::take(&mut reader, REPLY_LIMIT);
                match limited.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                // A reply cut off at the limit would never parse, and its cell never end.
                if line.len() as u64 >= REPLY_LIMIT && !line.ends_with('\n') {
                    if line_tx.send(json!({"overlong": true})).is_err() {
                        return;
                    }
                    continue;
                }
                if let Ok(value) = serde_json::from_str(&line)
                    && line_tx.send(value).is_err()
                {
                    return;
                }
            }
        });
    if let Err(err) = reader {
        proc::kill_tree(&mut child);
        let _ = child.wait();
        return Err(err.to_string());
    }
    let mut waiting: VecDeque<CellRequest> = VecDeque::new();
    let mut sent: Option<CellRequest> = None;
    let mut id = 0u64;
    let outcome = loop {
        match requests.try_recv() {
            Ok(request) => {
                waiting.push_back(request);
                continue;
            }
            Err(TryRecvError::Disconnected) => break Ok(()),
            Err(TryRecvError::Empty) => {}
        }
        if sent.is_none()
            && let Some(next) = waiting.pop_front()
        {
            id += 1;
            let line = json!({"id": id, "code": next.source}).to_string();
            if writeln!(stdin, "{line}")
                .and_then(|()| stdin.flush())
                .is_err()
            {
                // A driver that gave up has usually said why before it closed the pipe.
                break Err(last_words(&lines));
            }
            sent = Some(next);
        }
        match lines.recv_timeout(POLL) {
            Ok(reply) => {
                if let Some(problem) = reply.get("fatal").and_then(Value::as_str) {
                    break Err(problem.to_owned());
                }
                if reply.get("overlong").is_some()
                    && let Some(request) = sent.take()
                {
                    let _ = events.send(KernelEvent::Done {
                        index: request.index,
                        source: request.source,
                        outputs: json!([{
                            "output_type": "error",
                            "ename": "OutputTooLarge",
                            "evalue": "the output is longer than one kernel reply may be",
                            "traceback": [],
                        }]),
                        count: None,
                    });
                }
                if reply.get("id").and_then(Value::as_u64) == Some(id)
                    && let Some(request) = sent.take()
                {
                    let _ = events.send(KernelEvent::Done {
                        index: request.index,
                        source: request.source,
                        outputs: reply.get("outputs").cloned().unwrap_or_else(|| json!([])),
                        count: reply.get("execution_count").and_then(Value::as_u64),
                    });
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Err(String::new()),
        }
    };
    // Closing stdin lets an idle driver shut its kernel down; a busy one is killed.
    drop(stdin);
    if sent.is_some() {
        proc::kill_tree(&mut child);
    }
    // Report a failure before waiting out the shutdown.
    if let Err(detail) = outcome {
        let _ = events.send(KernelEvent::Failed(detail));
    }
    let _ = proc::wait_bounded(&mut child, SHUTDOWN);
    Ok(())
}

#[cfg(test)]
#[cfg(unix)]
mod size_tests {
    use super::*;
    use std::time::Instant;

    fn first_event(host: &KernelHost) -> Option<KernelEvent> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Some(event) = host.events().into_iter().next() {
                return Some(event);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn run(program: KernelProgram, dir: &Path) -> Value {
        let host = KernelHost::start(Some(program), "python3", dir).expect("host");
        host.run(CellRequest {
            index: 0,
            source: "print('x' * 9_000_000)".to_owned(),
        });
        match first_event(&host) {
            Some(KernelEvent::Done { outputs, .. }) => outputs,
            _ => panic!("the cell never ended"),
        }
    }

    #[test]
    fn a_reply_line_over_the_limit_fails_the_cell() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-kernel", "long");
        let script = "read line; head -c 9000000 /dev/zero | tr '\\0' a; echo; read line";
        let outputs = run(("/bin/sh".into(), vec!["-c".into(), script.into()]), &dir);
        assert_eq!(outputs[0]["ename"], "OutputTooLarge");
    }

    #[test]
    fn the_driver_cuts_one_huge_chunk_of_output() {
        let path = proc::login_env::var_os("PATH").unwrap_or_default();
        let Some(python) = proc::find_on_path("python3", &path) else {
            return;
        };
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-kernel", "huge");
        let package = dir.join("jupyter_client");
        std::fs::create_dir_all(&package).expect("package");
        std::fs::write(package.join("__init__.py"), "").expect("init");
        std::fs::write(
            package.join("manager.py"),
            "class Client:\n    def execute_interactive(self, code, output_hook, **kw):\n        output_hook({'msg_type': 'stream', 'content': {'name': 'stdout', 'text': 'x' * 9000000}})\n        return {'content': {'execution_count': 1}}\n    def stop_channels(self):\n        pass\nclass Manager:\n    def shutdown_kernel(self, now):\n        pass\ndef start_new_kernel(**kw):\n    return Manager(), Client()\n",
        )
        .expect("manager");
        let outputs = run(
            (
                "/usr/bin/env".into(),
                vec![
                    format!("PYTHONPATH={}", dir.display()),
                    python.display().to_string(),
                ],
            ),
            &dir,
        );
        let text = outputs[0]["text"].as_str().unwrap_or_default();
        assert!(
            text.len() < 1_100_000 && text.contains("output cut"),
            "{}",
            text.len()
        );
    }
}

#[cfg(all(test, unix))]
mod env_secret_tests {
    use super::*;
    use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};

    #[test]
    fn a_notebook_kernel_gets_no_lumen_secret() {
        if rerun_with_secrets(module_path!(), "a_notebook_kernel_gets_no_lumen_secret") {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "editor");
        let program = env_dumper(&dir);
        let program = (program, Vec::new());
        let _host = KernelHost::start(Some(program), "python3", &dir).expect("host");
        assert_clean(&dir);
    }
}
