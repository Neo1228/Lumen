//! `lumen mcp proxy --server <name> --root <dir>`: one of Lumen's configured MCP servers for an
//! external agent, over stdio. Lumen's chats start it; its sign-in tokens never leave Lumen.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use lumen_provider::{McpProxyGates, McpProxyOptions};

use super::invalid_argument;
use crate::error::CliError;

const USAGE: &str = "usage: lumen mcp proxy --server <name> --root <dir> [--agent <id>] \
                     [--gates host|deny|pre] [--extra-root <dir>]...";

pub(super) fn run(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let data_dir = data_dir.map_or_else(lumen_provider::lumen_data_dir, Path::to_path_buf);
    lumen_core::scratch::sweep_in_background();
    serve(
        args,
        data_dir,
        std::io::stdin(),
        &mut std::io::stdout().lock(),
    )?;
    Ok(0)
}

fn serve(
    args: &[String],
    data_dir: PathBuf,
    input: impl Read + Send + 'static,
    output: &mut dyn Write,
) -> Result<(), CliError> {
    let options = parse(args, data_dir)?;
    lumen_state::install_mcp_token_source(options.data_dir.clone());
    lumen_provider::run_mcp_proxy(options, input, output)
        .map_err(|err| CliError::from(format!("mcp proxy: {err}")))
}

fn parse(args: &[String], data_dir: PathBuf) -> Result<McpProxyOptions, CliError> {
    let mut server = None;
    let mut root = None;
    let mut agent = "external".to_owned();
    let mut extra_roots = Vec::new();
    let mut gates = McpProxyGates::All;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or_else(|| invalid_argument(USAGE))?;
        match flag.as_str() {
            "--server" => server = Some(value.clone()),
            "--root" => root = Some(PathBuf::from(value)),
            "--extra-root" => extra_roots.push(PathBuf::from(value)),
            "--agent" => agent.clone_from(value),
            "--gates" => {
                gates = match value.as_str() {
                    "host" => McpProxyGates::Host,
                    "deny" => McpProxyGates::Deny,
                    "pre" => McpProxyGates::Pre,
                    _ => return Err(invalid_argument(USAGE)),
                };
            }
            _ => return Err(invalid_argument(USAGE)),
        }
    }
    let (Some(server), Some(root)) = (server, root) else {
        return Err(invalid_argument(USAGE));
    };
    Ok(McpProxyOptions {
        server,
        root,
        extra_roots,
        data_dir,
        agent,
        gates,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use lumen_common::testutil::TestDir;

    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn mcp_proxy_arguments_are_checked() {
        let options = parse(
            &words("--server a --root /w --gates deny --extra-root /x"),
            PathBuf::from("/d"),
        )
        .expect("options");
        assert_eq!(options.gates, McpProxyGates::Deny);
        assert_eq!(options.extra_roots, [PathBuf::from("/x")]);
        for bad in [
            "--server a",
            "--root /w",
            "--server a --root /w --mode full",
            "--server",
        ] {
            assert!(parse(&words(bad), PathBuf::from("/d")).is_err(), "{bad}");
        }
    }

    /// Answer each request of a loopback HTTP server and report its `Authorization` header.
    fn http_server(listener: TcpListener, seen: mpsc::Sender<String>) {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let (mut length, mut authorization) = (0, String::new());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(value) = lower.strip_prefix("content-length:") {
                    length = value.trim().parse().expect("length");
                }
                if lower.starts_with("authorization:") {
                    authorization = line[14..].trim().to_owned();
                }
            }
            let mut body = vec![0; length];
            Read::read_exact(&mut reader, &mut body).expect("body");
            let _ = seen.send(authorization);
            let answer = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    }

    #[test]
    fn mcp_proxy_sends_the_stored_sign_in_to_the_server() {
        let dir = TestDir::with_prefix("lumen-mcp-proxy", "token");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/mcp", listener.local_addr().expect("address"));
        let (seen, authorizations) = mpsc::channel();
        std::thread::spawn(move || http_server(listener, seen));
        std::fs::write(
            dir.join("mcp.json"),
            format!(r#"{{"mcpServers":{{"remote":{{"url":"{url}"}}}}}}"#),
        )
        .expect("config");
        let record = serde_json::json!({&url: {
            "server": url, "resource": url, "issuer": "", "authorization_endpoint": "",
            "token_endpoint": "", "registration_endpoint": "", "client_id": "c", "scope": "",
            "access_token": "stored-token", "expires_at": 0, "token_type": "Bearer",
        }});
        std::fs::write(dir.join("tool-oauth.json"), record.to_string()).expect("record");
        let root = dir.to_string_lossy().into_owned();
        let args = vec![
            "--server".to_owned(),
            "remote".to_owned(),
            "--root".to_owned(),
            root,
        ];
        let (input, mut to_proxy) = std::io::pipe().expect("pipe");
        let (from_proxy, mut output) = std::io::pipe().expect("pipe");
        let data = dir.to_path_buf();
        let proxy =
            std::thread::spawn(move || serve(&args, data, input, &mut output).map_err(drop));
        writeln!(to_proxy, r#"{{"jsonrpc":"2.0","id":1,"method":"ping"}}"#).expect("write");
        let mut answer = String::new();
        BufReader::new(from_proxy)
            .read_line(&mut answer)
            .expect("answer");
        assert!(answer.contains("\"result\""), "{answer}");
        assert!(!answer.contains("stored-token"));
        assert_eq!(
            authorizations.recv().expect("request"),
            "Bearer stored-token"
        );
        drop(to_proxy);
        proxy.join().expect("join").expect("proxy");
    }
}
