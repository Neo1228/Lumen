//! Commands that talk to the running app over its local control endpoint (`ipc`, `workspaces`,
//! `approvals`, `open`), the MCP server (`mcp serve`), the release tooling (`update`) and the
//! local telemetry viewer (`telemetry`). The older queue-file commands (`session send`,
//! `file open`) try the endpoint first through [`try_live`] and fall back to the queue.

use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use lumen_platform::ipc::{Cap, Client};

use super::{invalid_argument, spec};
use crate::error::CliError;

fn data_dir(data_dir: Option<&Path>) -> PathBuf {
    data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

pub(super) fn find(path: &[&str]) -> Result<&'static spec::Command, CliError> {
    let owned: Vec<String> = path.iter().map(|word| (*word).to_owned()).collect();
    spec::find(&owned)
        .map(|(command, _)| command)
        .ok_or_else(|| {
            CliError::from(format!(
                "internal: `{}` is missing from the command table",
                path.join(" ")
            ))
        })
}

fn print_json(value: &Value) -> Result<(), CliError> {
    println!("{}", super::json_result(value)?);
    Ok(())
}

fn runtime_error(err: impl std::fmt::Display) -> CliError {
    CliError::coded("unavailable", err)
}

/// Call a method on the running app; `None` when no app answers (the caller falls back).
pub(super) fn try_live(
    data_dir: &Path,
    method: &str,
    params: Value,
) -> Option<Result<Value, CliError>> {
    let mut client = Client::connect(data_dir).ok()?;
    Some(client.call(method, params).map_err(runtime_error))
}

pub(super) fn live(data_dir: &Path, method: &str, params: Value) -> Result<Value, CliError> {
    let mut client = Client::connect(data_dir).map_err(runtime_error)?;
    client.call(method, params).map_err(runtime_error)
}

/// `lumen ipc status|issue|tokens|revoke|rotate`
pub(super) fn run_ipc(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let dir = data_dir(dir);
    match sub {
        "status" => {
            let parsed = spec::parse(find(&["ipc", "status"])?, &args[1..])?;
            let endpoint = lumen_platform::ipc::Endpoint::read(&dir);
            let running = Client::is_running(&dir);
            let doc = json!({
                "running": running,
                "pid": endpoint.as_ref().map(|e| e.pid),
                "version": endpoint.as_ref().map(|e| e.version.clone()),
                "channel": endpoint.as_ref().map(|e| e.channel.clone()),
                "commit": endpoint.as_ref().map(|e| e.commit.clone()),
                "token_file": lumen_platform::ipc::endpoint::runtime_dir(&dir).join("token").display().to_string(),
            });
            if parsed.has("--json") {
                print_json(&doc)?;
            } else if running {
                println!(
                    "Lumen is running (pid {}); master token: {}",
                    doc["pid"],
                    doc["token_file"].as_str().unwrap_or("")
                );
            } else {
                println!("Lumen is not running for this data directory");
            }
            Ok(i32::from(!running))
        }
        "watch" => {
            let parsed = spec::parse(find(&["ipc", "watch"])?, &args[1..])?;
            let json_out = parsed.has("--json");
            let once = parsed.has("--once");
            let topics: Vec<&str> = parsed
                .value("--topics")
                .map(|list| {
                    list.split(',')
                        .map(str::trim)
                        .filter(|topic| !topic.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let mut client = Client::connect(&dir)
                .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
            let subscribed = client
                .subscribe(&topics)
                .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
            if !json_out {
                println!(
                    "watching {}",
                    subscribed["available"]
                        .as_array()
                        .map(|topics| topics
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                );
            }
            for event in client.take_events() {
                if json_out {
                    print_json(&event)?;
                } else {
                    println!(
                        "{} {}",
                        event["event"].as_str().unwrap_or(""),
                        event["data"]
                    );
                }
                if once {
                    return Ok(0);
                }
            }
            loop {
                match client.recv_event(std::time::Duration::from_millis(250)) {
                    Ok(Some(event)) => {
                        if json_out {
                            print_json(&event)?;
                        } else {
                            println!(
                                "{} {}",
                                event["event"].as_str().unwrap_or(""),
                                event["data"]
                            );
                        }
                        if once {
                            return Ok(0);
                        }
                    }
                    Ok(None) => continue,
                    Err(err) => {
                        return Err(CliError::coded("unavailable", err.to_string()));
                    }
                }
            }
        }
        "issue" => {
            let parsed = spec::parse(find(&["ipc", "issue"])?, &args[1..])?;
            let caps = parsed.value("--caps").unwrap_or("read");
            let caps = Cap::parse_list(caps).ok_or_else(|| invalid_argument(format!("unknown capability in --caps {caps}; valid: read, open, prompt, approve, workspaces, notes, browser, orchestrate, admin")))?;
            let mut params =
                json!({ "label": parsed.value("--label").unwrap_or("cli"), "caps": caps });
            if let Some(ttl) = parsed.value("--ttl") {
                params["ttl_secs"] = json!(
                    ttl.parse::<u64>()
                        .map_err(|_| invalid_argument("--ttl expects seconds"))?
                );
            }
            let issued = live(&dir, "tokens.issue", params)?;
            if parsed.has("--json") {
                print_json(&issued)?;
            } else {
                println!(
                    "token id: {}\ntoken:    {}\n(shown once; export it as LUMEN_IPC_TOKEN)",
                    issued["id"].as_str().unwrap_or(""),
                    issued["token"].as_str().unwrap_or("")
                );
            }
            Ok(0)
        }
        "tokens" => {
            let parsed = spec::parse(find(&["ipc", "tokens"])?, &args[1..])?;
            let listed = live(&dir, "tokens.list", json!({}))?;
            if parsed.has("--json") {
                print_json(&listed)?;
            } else {
                for token in listed["tokens"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}  caps={}  expires={}",
                        token["id"].as_str().unwrap_or(""),
                        token["label"].as_str().unwrap_or(""),
                        token["caps"],
                        token["expires"]
                    );
                }
            }
            Ok(0)
        }
        "revoke" => {
            let parsed = spec::parse(find(&["ipc", "revoke"])?, &args[1..])?;
            let [id] = parsed.positionals.as_slice() else {
                return Err(invalid_argument("usage: lumen ipc revoke <token-id>"));
            };
            let result = live(&dir, "tokens.revoke", json!({ "id": id }))?;
            if parsed.has("--json") {
                print_json(&result)?;
            } else {
                println!(
                    "{}",
                    if result["revoked"] == json!(true) {
                        "revoked"
                    } else {
                        "no such token"
                    }
                );
            }
            Ok(i32::from(result["revoked"] != json!(true)))
        }
        "rotate" => {
            let _ = spec::parse(find(&["ipc", "rotate"])?, &args[1..])?;
            lumen_platform::ipc::client::master_token(&dir)
                .and_then(|_| {
                    lumen_platform::ipc::TokenStore::new(
                        &lumen_platform::ipc::endpoint::runtime_dir(&dir),
                    )
                    .rotate_master()
                })
                .map_err(runtime_error)?;
            println!("master token replaced; clients holding the old one are locked out");
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown ipc subcommand '{other}'. Try: lumen help"
        ))),
    }
}

/// `lumen workspaces`
pub(super) fn run_workspaces(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["workspaces"])?, args)?;
    let dir = data_dir(dir);
    let listed = live(&dir, "workspaces.list", json!({}))?;
    if parsed.has("--json") {
        print_json(&listed)?;
    } else {
        println!("current: {}", listed["current"].as_str().unwrap_or(""));
        for window in listed["windows"].as_array().into_iter().flatten() {
            println!("window:  {}", window["path"].as_str().unwrap_or(""));
        }
        for project in listed["projects"].as_array().into_iter().flatten() {
            println!(
                "project: {} ({} repos)",
                project["name"].as_str().unwrap_or(""),
                project["members"].as_array().map_or(0, Vec::len)
            );
        }
    }
    Ok(0)
}

/// What `lumen approvals` has printed in full, request id to the digest of what was printed, so
/// that a yes is only given for words that were on this terminal.
const PRINTED_FILE: &str = "approvals.cli-seen.json";

fn printed(dir: &Path) -> std::collections::BTreeMap<String, String> {
    std::fs::read(dir.join(PRINTED_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Whether the app sent all of request `row`.
fn whole(row: &Value) -> bool {
    row["cut"].as_bool() != Some(true)
}

/// Note the rows just printed in full; requests that no longer wait are forgotten.
fn note_printed(dir: &Path, listed: &[Value], shown: &[&Value]) -> Result<(), CliError> {
    let mut known = printed(dir);
    known.retain(|id, _| {
        let id = id.parse::<u64>().ok();
        listed.iter().any(|row| row["id"].as_u64() == id)
    });
    for row in shown.iter().filter(|row| whole(row)) {
        let digest = row["seen"].as_str().unwrap_or("").to_owned();
        known.insert(row["id"].to_string(), digest);
    }
    let text = serde_json::to_string(&known).map_err(|err| CliError::from(err.to_string()))?;
    std::fs::write(dir.join(PRINTED_FILE), text)
        .map_err(|err| CliError::from(format!("could not write {PRINTED_FILE}: {err}")))
}

/// Request `row` with everything it would run or write; hidden characters are shown, so that
/// nothing in it can rewrite what the terminal displays.
fn print_request(row: &Value) {
    let shown =
        |key: &str| lumen_core::visible::reveal(row[key].as_str().unwrap_or("")).into_owned();
    let detail = shown("detail");
    let mut lines = detail.lines();
    println!(
        "{}  {}  {}",
        row["id"],
        shown("tool"),
        lines.next().unwrap_or("")
    );
    for line in lines {
        println!("    {line}");
    }
    for line in shown("diff").lines() {
        println!("    {line}");
    }
    if !whole(row) {
        println!("    (not all of this request can be shown here: answer it in the app, or deny)");
    }
}

fn pending(dir: &Path) -> Result<(Value, Vec<Value>), CliError> {
    let listed = live(dir, "approvals.list", json!({}))?;
    let rows = listed["approvals"].as_array().cloned().unwrap_or_default();
    Ok((listed, rows))
}

/// `lumen approvals [approve|deny <id>]`
pub(super) fn run_approvals(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let dir = data_dir(dir);
    let decision = args
        .first()
        .map(String::as_str)
        .filter(|word| matches!(*word, "approve" | "deny"));
    if let Some(decision) = decision {
        let parsed = spec::parse(find(&["approvals", decision])?, &args[1..])?;
        let [id] = parsed.positionals.as_slice() else {
            return Err(invalid_argument(format!(
                "usage: lumen approvals {decision} <id>"
            )));
        };
        let id: u64 = id
            .parse()
            .map_err(|_| invalid_argument("approval ids are numbers"))?;
        let mut params = json!({ "id": id, "decision": decision });
        if parsed.has("--without-viewing") {
            params["without_viewing"] = json!(true);
        }
        if decision == "approve" {
            match printed(&dir).get(&id.to_string()) {
                Some(digest) if !digest.is_empty() => params["seen"] = json!(digest),
                Some(_) => {}
                None => {
                    // Never printed here: print it now, and approve on the next run.
                    let (_, rows) = pending(&dir)?;
                    let row = rows.iter().find(|row| row["id"].as_u64() == Some(id));
                    let Some(row) = row else {
                        return Err(invalid_argument(format!("no pending request {id}")));
                    };
                    print_request(row);
                    note_printed(&dir, &rows, &[row])?;
                    return Err(CliError::coded(
                        "unread",
                        if whole(row) {
                            format!(
                                "not approved: read request {id} above, then run the command again"
                            )
                        } else {
                            format!("not approved: request {id} cannot be shown in full here")
                        },
                    ));
                }
            }
        }
        let result = live(&dir, "approvals.resolve", params)?;
        if parsed.has("--json") {
            print_json(&result)?;
        } else {
            println!("{decision}d request {id}");
        }
        return Ok(0);
    }
    let parsed = spec::parse(find(&["approvals"])?, args)?;
    let (listed, rows) = pending(&dir)?;
    if parsed.has("--json") {
        print_json(&listed)?;
    } else if rows.is_empty() {
        println!("no approvals pending");
    } else {
        rows.iter().for_each(print_request);
    }
    note_printed(&dir, &rows, &rows.iter().collect::<Vec<_>>())?;
    Ok(0)
}

/// `lumen open <path>...`: through the endpoint, else the queue file.
pub(super) fn run_open(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(find(&["open"])?, args)?;
    if parsed.positionals.is_empty() {
        return Err(invalid_argument("usage: lumen open <path>..."));
    }
    let dir = data_dir(dir);
    let targets = crate::open::parse_open_targets(&parsed.positionals)
        .map_err(|err| CliError::from(err.to_string()))?;
    let mut via = "queue";
    if Client::is_running(&dir) {
        for request in crate::open::open_target_requests(&targets) {
            let (method, params) = match request {
                lumen_companion::cli_queue::CliRequest::OpenFile { path } => {
                    ("open.file", json!({ "path": path }))
                }
                lumen_companion::cli_queue::CliRequest::OpenWorkspace { path } => {
                    ("open.workspace", json!({ "path": path }))
                }
                lumen_companion::cli_queue::CliRequest::OpenLink { url } => {
                    ("open.link", json!({ "url": url }))
                }
                _ => continue,
            };
            live(&dir, method, params)?;
        }
        via = "ipc";
    } else {
        crate::open::queue_open_targets(&dir, &targets).map_err(CliError::from)?;
    }
    if parsed.has("--json") {
        print_json(&json!({ "opened": parsed.positionals.len(), "via": via }))?;
    } else {
        println!(
            "Asked Lumen to open {} target(s) via {via}",
            parsed.positionals.len()
        );
    }
    Ok(0)
}

/// `lumen mcp serve`: MCP over stdio. Live app first; read-only and notes tools fall back to a
/// headless state when the app is not running.
pub(super) fn run_mcp(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    if args.first().map(String::as_str) != Some("serve") {
        return Err(invalid_argument(
            "usage: lumen mcp serve [--caps read,prompt,...]",
        ));
    }
    let parsed = spec::parse(find(&["mcp", "serve"])?, &args[1..])?;
    let caps = parsed.value("--caps").unwrap_or("read");
    let allowed = Cap::parse_list(caps)
        .ok_or_else(|| invalid_argument(format!("unknown capability in --caps {caps}")))?;
    let backend = mcp_backend::Backend::new(data_dir(dir));
    let mut server = lumen_platform::mcp::Server::new(backend, allowed, env!("CARGO_PKG_VERSION"));
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    server
        .serve(BufReader::new(stdin), stdout)
        .map_err(runtime_error)?;
    Ok(0)
}

mod mcp_backend {
    //! The MCP backend of the CLI: the live endpoint, with a headless fallback.

    use std::path::PathBuf;

    use serde_json::Value;

    use lumen_platform::PlatformError;
    use lumen_platform::ipc::{Cap, Client};
    use lumen_platform::mcp::Backend as McpBackend;

    /// Methods a headless state can answer without the desktop app.
    const HEADLESS: [&str; 8] = [
        "status",
        "sessions.list",
        "sessions.read",
        "notes.list",
        "notes.add",
        "orchestration.list",
        "orchestration.status",
        "orchestration.config",
    ];

    pub(super) struct Backend {
        data_dir: PathBuf,
        client: Option<Client>,
        headless: Option<lumen_state::State>,
    }

    impl Backend {
        pub(super) fn new(data_dir: PathBuf) -> Self {
            Self {
                data_dir,
                client: None,
                headless: None,
            }
        }

        fn client(&mut self) -> Option<&mut Client> {
            if self.client.is_none() {
                self.client = Client::connect(&self.data_dir).ok();
            }
            self.client.as_mut()
        }
    }

    impl McpBackend for Backend {
        fn caps(&mut self) -> Vec<Cap> {
            match self.client() {
                Some(client) => McpBackend::caps(client),
                // No running app: a no-tools server stays alive and advertises no tools, like
                // the reference bridge, instead of exposing calls that only fail at call time.
                None => Vec::new(),
            }
        }

        fn call(&mut self, method: &str, params: Value) -> Result<Value, PlatformError> {
            if let Some(client) = self.client() {
                match client.call(method, params.clone()) {
                    Err(PlatformError::Io(_)) => self.client = None,
                    other => return other,
                }
            }
            if !HEADLESS.contains(&method) {
                return Err(PlatformError::Io(format!(
                    "{method} needs the Lumen desktop app to be running"
                )));
            }
            if self.headless.is_none() {
                let mut state = lumen_state::State::headless_with_data_dir(self.data_dir.clone());
                state.set_external_polling(false);
                self.headless = Some(state);
            }
            let Some(state) = self.headless.as_mut() else {
                return Err(PlatformError::Io("headless state unavailable".to_owned()));
            };
            state
                .ipc_dispatch(method, &params)
                .map_err(|err| PlatformError::Protocol(format!("{}: {}", err.code, err.message)))
        }
    }
}

/// `lumen update check|keygen|sign|verify`
pub(super) fn run_update(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    use lumen_platform::updater::{self, verify};
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "check" => {
            let parsed = spec::parse(find(&["update", "check"])?, &args[1..])?;
            let dir = data_dir(dir);
            let state = lumen_state::State::headless_with_data_dir(dir);
            let channel = match parsed.value("--channel") {
                Some(name) => updater::Channel::parse(name)
                    .ok_or_else(|| invalid_argument("--channel expects stable or beta"))?,
                None => state.update_settings().channel,
            };
            let url = parsed
                .value("--url")
                .map_or_else(|| state.feed_url(), str::to_owned);
            let key =
                updater::trust_key(&state.update_settings().public_key).map_err(runtime_error)?;
            let current = lumen_platform::version::Version::parse(env!("CARGO_PKG_VERSION"))
                .map_err(runtime_error)?;
            let outcome =
                updater::check(&url, channel, &current, key.as_ref()).map_err(runtime_error)?;
            let doc = match &outcome {
                updater::CheckOutcome::UpToDate { latest } => {
                    json!({ "update": false, "latest": latest.to_string() })
                }
                updater::CheckOutcome::Available(release) => json!({
                    "update": true, "latest": release.version.to_string(), "assurance": format!("{:?}", release.assurance),
                    "installable": updater::require_trusted(release, state.update_settings().allow_unsigned).is_ok(),
                    "notes_url": release.page_url, "notes": release.notes,
                }),
            };
            if parsed.has("--json") {
                print_json(&doc)?;
            } else if doc["update"] == json!(true) && doc["installable"] == json!(false) {
                println!(
                    "Lumen {} is available but not signed with a trusted key. Download it from the release page: {}",
                    doc["latest"].as_str().unwrap_or(""),
                    doc["notes_url"].as_str().unwrap_or("")
                );
            } else if doc["update"] == json!(true) {
                println!(
                    "Lumen {} is available ({}). Install it from the app: the update pill appears in the sidebar.",
                    doc["latest"].as_str().unwrap_or(""),
                    doc["assurance"].as_str().unwrap_or("")
                );
            } else {
                println!("Lumen {} is up to date", env!("CARGO_PKG_VERSION"));
            }
            Ok(0)
        }
        "keygen" => {
            let parsed = spec::parse(find(&["update", "keygen"])?, &args[1..])?;
            let out = PathBuf::from(
                parsed
                    .value("--out")
                    .ok_or_else(|| invalid_argument("--out DIR is required"))?,
            );
            lumen_core::fsutil::ensure_private_dir(&out).map_err(runtime_error)?;
            let secret_path = out.join("lumen-update.key");
            if secret_path.exists() {
                return Err(CliError::coded(
                    "already_exists",
                    format!(
                        "{} exists; refusing to overwrite a signing key",
                        secret_path.display()
                    ),
                ));
            }
            let (secret, seed) = verify::SecretKey::generate();
            lumen_core::fsutil::write_private(&secret_path, lumen_core::hash::hex_encode(&seed))
                .map_err(runtime_error)?;
            let public = secret.public().to_minisign();
            std::fs::write(out.join("lumen-update.pub"), &public).map_err(runtime_error)?;
            println!(
                "wrote {} (keep private) and {}\npublic key:\n{public}",
                secret_path.display(),
                out.join("lumen-update.pub").display()
            );
            Ok(0)
        }
        "sign" => {
            let parsed = spec::parse(find(&["update", "sign"])?, &args[1..])?;
            let [file] = parsed.positionals.as_slice() else {
                return Err(invalid_argument(
                    "usage: lumen update sign --key FILE <file>",
                ));
            };
            let key_path = parsed
                .value("--key")
                .ok_or_else(|| invalid_argument("--key FILE is required"))?;
            let seed_hex = std::fs::read_to_string(key_path).map_err(runtime_error)?;
            let seed = (0..64)
                .step_by(2)
                .map(|at| u8::from_str_radix(seed_hex.trim().get(at..at + 2).unwrap_or("zz"), 16))
                .collect::<Result<Vec<u8>, _>>()
                .ok()
                .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                .ok_or_else(|| invalid_argument("the key file is not a Lumen update key"))?;
            let data = std::fs::read(file).map_err(runtime_error)?;
            let comment = parsed.value("--comment").map_or_else(
                || {
                    format!(
                        "file:{}",
                        Path::new(file)
                            .file_name()
                            .map_or("", |n| n.to_str().unwrap_or(""))
                    )
                },
                str::to_owned,
            );
            let signature = verify::SecretKey::from_seed(seed).sign(&data, &comment);
            let out = format!("{file}.minisig");
            std::fs::write(&out, signature).map_err(runtime_error)?;
            println!("wrote {out}");
            Ok(0)
        }
        "verify" => {
            let parsed = spec::parse(find(&["update", "verify"])?, &args[1..])?;
            let [file] = parsed.positionals.as_slice() else {
                return Err(invalid_argument(
                    "usage: lumen update verify --pub FILE --sig FILE <file>",
                ));
            };
            let key = verify::PublicKey::parse(
                &std::fs::read_to_string(
                    parsed
                        .value("--pub")
                        .ok_or_else(|| invalid_argument("--pub FILE is required"))?,
                )
                .map_err(runtime_error)?,
            )
            .map_err(runtime_error)?;
            let sig_path = parsed
                .value("--sig")
                .map_or_else(|| format!("{file}.minisig"), str::to_owned);
            let signature = std::fs::read_to_string(sig_path).map_err(runtime_error)?;
            verify::verify_detached(
                &key,
                &std::fs::read(file).map_err(runtime_error)?,
                &signature,
            )
            .map_err(runtime_error)?;
            println!("signature is valid");
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown update subcommand '{other}'. Try: lumen help"
        ))),
    }
}

/// `lumen telemetry status|log|preview|delete`: the local view of what telemetry holds.
pub(super) fn run_telemetry(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let (sub, rest) = match args.first().map(String::as_str) {
        Some(sub) if !sub.starts_with('-') => (sub, args.get(1..).unwrap_or(&[])),
        _ => ("status", args),
    };
    let dir = data_dir(dir);
    let mut telemetry = lumen_platform::telemetry::Telemetry::open(&dir);
    let parsed = spec::parse(find(&["telemetry"])?, rest)?;
    match sub {
        "status" => {
            let view = telemetry.view();
            let doc = json!({ "enabled": view.effective.enabled(), "endpoint": view.endpoint, "logged": view.logged, "queued": view.queued });
            if parsed.has("--json") {
                print_json(&doc)?;
            } else {
                println!(
                    "telemetry: {}; {} event(s) logged locally, {} queued for the endpoint ({})",
                    if view.effective.enabled() {
                        "on"
                    } else {
                        "off"
                    },
                    view.logged,
                    view.queued,
                    if view.endpoint.is_empty() {
                        "no endpoint configured: nothing is ever sent"
                    } else {
                        &view.endpoint
                    }
                );
            }
        }
        "log" => {
            let events = telemetry.log();
            if parsed.has("--json") {
                print_json(&json!({ "events": events }))?;
            } else {
                for event in events {
                    println!(
                        "{}  {}  {}",
                        event.ts,
                        event.event,
                        Value::Object(event.props)
                    );
                }
            }
        }
        "preview" => match telemetry.preview() {
            Some(text) => println!("{text}"),
            None => println!("nothing queued"),
        },
        "endpoint" => {
            let url = parsed.positionals.first().map_or("", String::as_str);
            telemetry.set_endpoint(url).map_err(runtime_error)?;
            println!(
                "{} (takes effect the next time Lumen starts)",
                if url.is_empty() {
                    "telemetry endpoint cleared"
                } else {
                    "telemetry endpoint saved"
                }
            );
        }
        "delete" => {
            telemetry.delete_all();
            std::io::stdout().flush().map_err(runtime_error)?;
            println!("local telemetry log and outbox deleted");
        }
        other => {
            return Err(invalid_argument(format!(
                "unknown telemetry subcommand '{other}'. Try: lumen help"
            )));
        }
    }
    Ok(0)
}

/// `lumen crash list|show|delete|endpoint`: the local crash reports.
pub(super) fn run_crash(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    use lumen_platform::crash::{Store, upload};
    let (sub, rest) = match args.first().map(String::as_str) {
        Some(sub) if !sub.starts_with('-') => (sub, args.get(1..).unwrap_or(&[])),
        _ => ("list", args),
    };
    let dir = data_dir(dir);
    let store = Store::new(&dir);
    let parsed = spec::parse(find(&["crash"])?, rest)?;
    match sub {
        "list" => {
            let reports = store.all();
            if parsed.has("--json") {
                print_json(&json!({ "reports": reports }))?;
            } else if reports.is_empty() {
                println!("no crash reports");
            }
            if !parsed.has("--json") {
                for report in reports {
                    println!(
                        "{}  {:?}  {}  {}",
                        report.id,
                        report.status,
                        report.version,
                        report.message.lines().next().unwrap_or("")
                    );
                }
            }
        }
        "show" => {
            let id = parsed
                .positionals
                .first()
                .ok_or_else(|| invalid_argument("usage: lumen crash show <id>"))?;
            let report = store
                .all()
                .into_iter()
                .find(|report| &report.id == id)
                .ok_or_else(|| CliError::coded("not_found", format!("no crash report {id}")))?;
            println!("{}", report.text());
        }
        "delete" => match parsed.positionals.first() {
            Some(id) => store.delete(id).map_err(runtime_error)?,
            None => store.clear(),
        },
        "endpoint" => {
            let url = parsed.positionals.first().map_or("", String::as_str);
            upload::set_endpoint(&dir, url).map_err(runtime_error)?;
            println!(
                "{}",
                if url.is_empty() {
                    "crash endpoint cleared"
                } else {
                    "crash endpoint saved; reports upload only when you click Send in the crash dialog"
                }
            );
        }
        other => {
            return Err(invalid_argument(format!(
                "unknown crash subcommand '{other}'. Try: lumen help"
            )));
        }
    }
    Ok(0)
}
