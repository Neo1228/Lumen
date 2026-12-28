//! A scripted model on the loopback interface, so the harness can run without a provider. It
//! follows each task's `fake` steps and counts usage from the size of what it is sent; the part of
//! a request that starts like an earlier one counts as cached. Its numbers exercise the harness
//! and say nothing about any real model.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use super::{FakeStep, Task};

/// Largest request read.
const MAX_REQUEST: usize = 8 * 1024 * 1024;
/// Requests remembered to find a shared prefix.
const REMEMBERED: usize = 64;

#[derive(Default)]
struct Served {
    /// Earlier request bodies, newest last.
    seen: Vec<Vec<u8>>,
    /// Runs started per task.
    runs: Vec<usize>,
}

/// Serve `tasks` on a loopback port until the process ends; returns the endpoint.
///
/// # Errors
///
/// When no loopback port can be bound.
pub fn serve(tasks: Vec<Task>) -> std::io::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}/v1", listener.local_addr()?);
    let served = Arc::new(Mutex::new(Served {
        seen: Vec::new(),
        runs: vec![0; tasks.len()],
    }));
    let tasks = Arc::new(tasks);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let (tasks, served) = (Arc::clone(&tasks), Arc::clone(&served));
            std::thread::spawn(move || answer(stream, &tasks, &served));
        }
    });
    Ok(base)
}

/// The body of one HTTP request.
fn read_body(stream: &mut TcpStream) -> Option<Vec<u8>> {
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .ok()?;
    let mut request = Vec::new();
    let mut chunk = [0_u8; 8192];
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 || request.len() + read > MAX_REQUEST {
            return None;
        }
        request.extend_from_slice(&chunk[..read]);
        let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))?
            .trim()
            .parse()
            .ok()?;
        if request.len() >= end + 4 + length {
            return Some(request[end + 4..end + 4 + length].to_vec());
        }
    }
}

fn answer(mut stream: TcpStream, tasks: &[Task], served: &Mutex<Served>) {
    let Some(body) = read_body(&mut stream) else {
        return;
    };
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return;
    };
    let messages = request["messages"].as_array().cloned().unwrap_or_default();
    let prompt = messages
        .iter()
        .find(|message| message["role"] == "user")
        .and_then(|message| message["content"].as_str())
        .unwrap_or_default();
    let step = messages
        .iter()
        .filter(|message| message["role"] == "assistant")
        .count();
    let found = tasks
        .iter()
        .enumerate()
        .find(|(_, task)| task.prompt == prompt);
    let (reply, cached) = {
        let mut served = served.lock().unwrap_or_else(PoisonError::into_inner);
        let cached = served
            .seen
            .iter()
            .map(|earlier| {
                earlier
                    .iter()
                    .zip(&body)
                    .take_while(|(a, b)| a == b)
                    .count()
            })
            .max()
            .unwrap_or(0);
        served.seen.push(body.clone());
        if served.seen.len() > REMEMBERED {
            served.seen.remove(0);
        }
        let reply = found.map(|(index, task)| {
            if step == 0 {
                served.runs[index] += 1;
            }
            let gives_up = task.fake_fails_every > 0
                && served.runs[index].is_multiple_of(task.fake_fails_every);
            match task.fake.get(step) {
                Some(FakeStep::Tool { name, arguments }) if !gives_up => json!({
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{
                        "id": format!("call_{step}"),
                        "type": "function",
                        "function": {"name": name, "arguments": arguments.to_string()},
                    }],
                }),
                Some(FakeStep::Say(text)) if !gives_up => {
                    json!({"role": "assistant", "content": text})
                }
                _ => json!({"role": "assistant", "content": "I could not finish the task."}),
            }
        });
        (reply, cached)
    };
    let (status, response) = match reply {
        Some(message) => {
            // About four bytes to a token.
            let input = body.len() / 4;
            let output = message.to_string().len() / 4;
            (
                "200 OK",
                json!({
                    "choices": [{"message": message}],
                    "usage": {
                        "prompt_tokens": input,
                        "completion_tokens": output,
                        "prompt_tokens_details": {"cached_tokens": (cached / 4).min(input)},
                    },
                }),
            )
        }
        None => (
            "400 Bad Request",
            json!({"error": {"message": "the fake model knows no such task"}}),
        ),
    };
    let text = response.to_string();
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{text}",
            text.len()
        )
        .as_bytes(),
    );
}
