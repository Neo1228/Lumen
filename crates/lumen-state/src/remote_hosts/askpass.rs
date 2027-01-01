//! Passphrase, password and host-key questions of `ssh`, asked in the app.
//!
//! A window has no terminal for `ssh` to prompt on, so its `ssh` processes get the app itself as
//! `SSH_ASKPASS`. That helper process asks this one over a loopback socket guarded by a random
//! token, and prints the answer for `ssh`. The secret is never written to disk or logged.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use lumen_common::secrets::constant_time_eq;

use crate::State;

/// Set on `ssh` (and inherited by its askpass): `address#token` of the running app.
const ENV: &str = "LUMEN_ASKPASS";
/// How long a question waits for the user.
pub(crate) const ASKPASS_WAIT: Duration = Duration::from_secs(150);
/// Longest question accepted, in bytes.
const MAX_REQUEST: u64 = 8 * 1024;
/// Character shown instead of each typed one.
const MASK: char = '•';

/// One question from `ssh`, waiting for the user.
pub struct AskpassPrompt {
    /// The text `ssh` asks, such as `Enter passphrase for key '…':`.
    pub prompt: String,
    /// False for a yes/no question such as trusting a new host key.
    pub secret: bool,
    input: String,
    reply: Sender<Option<String>>,
}

impl std::fmt::Debug for AskpassPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskpassPrompt")
            .field("prompt", &self.prompt)
            .finish_non_exhaustive()
    }
}

impl AskpassPrompt {
    /// A secret question with a few characters typed, for scenes.
    pub(super) fn seeded(prompt: &str, reply: Sender<Option<String>>) -> Self {
        Self {
            prompt: prompt.to_owned(),
            secret: true,
            input: "secret".to_owned(),
            reply,
        }
    }

    /// The field's content: the answer itself, or one mask per character of a secret.
    #[must_use]
    pub fn shown(&self) -> String {
        if self.secret {
            self.input.chars().map(|_| MASK).collect()
        } else {
            self.input.clone()
        }
    }
}

#[derive(Debug)]
pub(crate) struct AskpassServer {
    address: String,
    questions: Receiver<AskpassPrompt>,
}

impl AskpassServer {
    pub(crate) fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let token = format!("{:032x}", rand::random::<u128>());
        let address = format!("127.0.0.1:{port}#{token}");
        // Unbounded: each helper connection asks once and waits for its answer.
        let (sender, questions) = mpsc::channel();
        std::thread::Builder::new()
            .name("lumen-askpass".to_owned())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (sender, token) = (sender.clone(), token.clone());
                    std::thread::spawn(move || serve(stream, &token, &sender));
                }
            })?;
        Ok(Self { address, questions })
    }
}

/// Answer one helper connection.
fn serve(mut stream: TcpStream, token: &str, questions: &Sender<AskpassPrompt>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    let read = stream
        .try_clone()
        .and_then(|clone| BufReader::new(clone.take(MAX_REQUEST)).read_line(&mut line));
    let Ok(request) = read
        .map_err(serde_json::Error::io)
        .and_then(|_| serde_json::from_str::<Value>(&line))
    else {
        return;
    };
    let sent = request.get("token").and_then(Value::as_str);
    if !sent.is_some_and(|sent| constant_time_eq(sent.as_bytes(), token.as_bytes())) {
        return;
    }
    let prompt = request
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // Unbounded: one answer.
    let (reply, answer) = mpsc::channel();
    let question = AskpassPrompt {
        secret: !prompt.contains("(yes/no"),
        prompt,
        input: String::new(),
        reply,
    };
    if questions.send(question).is_err() {
        return;
    }
    let answer = answer.recv_timeout(ASKPASS_WAIT).ok().flatten();
    let _ = writeln!(stream, "{}", json!({"answer": answer}));
}

/// Ask the app behind `target` (`address#token`); `None` when it was cancelled.
pub(crate) fn ask(target: &str, prompt: &str) -> Option<String> {
    let (address, token) = target.split_once('#')?;
    let mut stream = TcpStream::connect(address).ok()?;
    stream
        .set_read_timeout(Some(ASKPASS_WAIT + Duration::from_secs(5)))
        .ok()?;
    writeln!(stream, "{}", json!({"token": token, "prompt": prompt})).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str::<Value>(&line)
        .ok()?
        .get("answer")?
        .as_str()
        .map(str::to_owned)
}

/// Run as `ssh`'s askpass when the app started this process for that; the exit code.
/// `args` are the process arguments after the program name.
#[must_use]
pub fn askpass_helper(args: &[String]) -> Option<i32> {
    let target = lumen_common::proc::login_env::var(ENV).ok()?;
    let [prompt] = args else {
        return None;
    };
    let Some(answer) = ask(&target, prompt) else {
        return Some(1);
    };
    let printed = writeln!(std::io::stdout(), "{answer}");
    Some(i32::from(printed.is_err()))
}

impl State {
    /// Environment that makes `ssh` ask its questions in this window. Empty without a window,
    /// and when the user already configured an askpass program.
    pub(crate) fn askpass_env(&mut self) -> Vec<(String, String)> {
        if self.host.headless || lumen_common::proc::login_env::var_os("SSH_ASKPASS").is_some() {
            return Vec::new();
        }
        let ui = &mut self.app.settings_ui.remote;
        if ui.askpass.is_none() {
            ui.askpass = AskpassServer::start().ok();
        }
        let (Some(server), Ok(program)) = (ui.askpass.as_ref(), std::env::current_exe()) else {
            return Vec::new();
        };
        vec![
            ("SSH_ASKPASS".to_owned(), program.display().to_string()),
            // Ask here even when the app was started from a terminal.
            ("SSH_ASKPASS_REQUIRE".to_owned(), "force".to_owned()),
            (ENV.to_owned(), server.address.clone()),
        ]
    }

    /// The question on screen, if any.
    #[must_use]
    pub fn askpass_prompt(&self) -> Option<&AskpassPrompt> {
        self.app.settings_ui.remote.question.as_ref()
    }

    /// The field now shows `shown`: leading masks are kept characters, the rest was typed.
    pub fn askpass_set_input(&mut self, shown: &str) {
        let Some(question) = self.app.settings_ui.remote.question.as_mut() else {
            return;
        };
        if !question.secret {
            question.input = shown.to_owned();
            return;
        }
        let kept = shown.chars().take_while(|ch| *ch == MASK).count();
        let mut input: String = question.input.chars().take(kept).collect();
        input.extend(shown.chars().skip(kept));
        question.input = input;
    }

    /// Hand the answer to `ssh` (`accept`) or cancel the question.
    pub fn askpass_answer(&mut self, accept: bool) {
        if let Some(question) = self.app.settings_ui.remote.question.take() {
            let _ = question.reply.send(accept.then_some(question.input));
        }
    }

    /// Put the next waiting question on screen. True when it changed.
    pub(crate) fn poll_askpass(&mut self) -> bool {
        let ui = &mut self.app.settings_ui.remote;
        if ui.question.is_some() {
            return false;
        }
        let Some(question) = ui
            .askpass
            .as_ref()
            .and_then(|server| server.questions.try_recv().ok())
        else {
            return false;
        };
        ui.question = Some(question);
        self.layout.pending_focus_key = Some("remote.askpass.input".to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_helper_gets_the_typed_secret_and_a_wrong_token_gets_nothing() {
        let server = AskpassServer::start().expect("server");
        let target = server.address.clone();
        let (address, _) = target.split_once('#').expect("token");
        assert_eq!(ask(&format!("{address}#wrong"), "Password:"), None);

        let helper = std::thread::spawn(move || ask(&target, "Enter passphrase for key 'k': "));
        let question = server
            .questions
            .recv_timeout(Duration::from_secs(10))
            .expect("question");
        assert!(question.secret);
        assert_eq!(question.prompt, "Enter passphrase for key 'k': ");
        question
            .reply
            .send(Some("open sesame".to_owned()))
            .expect("reply");
        assert_eq!(
            helper.join().expect("helper"),
            Some("open sesame".to_owned())
        );
    }

    #[test]
    fn a_wrong_token_of_the_same_length_asks_nothing() {
        let server = AskpassServer::start().expect("server");
        let (address, token) = server.address.split_once('#').expect("token");
        let mut wrong = token.to_owned();
        let last = wrong.pop().expect("token is not empty");
        wrong.push(if last == '0' { '1' } else { '0' });
        assert_eq!(wrong.len(), token.len());
        assert_eq!(ask(&format!("{address}#{wrong}"), "Password:"), None);
        assert!(server.questions.try_recv().is_err());
    }

    #[test]
    fn secrets_are_masked_while_typed_and_yes_no_answers_are_not() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-askpass", "mask");
        let mut state = State::headless_with_data_dir(dir.join("data"), crate::HeadlessRun::STORED);
        let (reply, answer) = mpsc::channel();
        state.app.settings_ui.remote.question = Some(AskpassPrompt {
            prompt: "Password:".to_owned(),
            secret: true,
            input: String::new(),
            reply,
        });
        state.askpass_set_input("ab");
        state.askpass_set_input("••c");
        state.askpass_set_input("••");
        let shown = state.askpass_prompt().expect("prompt").shown();
        assert_eq!(shown, "••");
        state.askpass_answer(true);
        assert_eq!(answer.recv().expect("answer"), Some("ab".to_owned()));
        assert!(state.askpass_prompt().is_none());
    }
}
