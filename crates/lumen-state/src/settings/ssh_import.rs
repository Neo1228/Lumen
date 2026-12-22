//! Import of saved hosts from the user's `~/.ssh/config`: every concrete `Host` alias becomes a
//! saved remote host (its `User` and `Port` when set; ssh resolves the rest of the block from the
//! alias), so the list needs no retyping.

use super::experimental::{MAX_REMOTE_HOSTS, RemoteHost, valid_host};
use crate::State;
/// Port `ssh` uses when the config names none.
const SSH_DEFAULT_PORT: u16 = 22;

/// Largest `~/.ssh/config` read; anything larger is not a hand-written config.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Hosts declared by `text`, in file order. Patterns (`*`, `?`, `!`) and aliases that are not
/// valid host names are skipped; `Match` blocks end the current `Host` block.
#[must_use]
pub(super) fn parse_ssh_config(text: &str) -> Vec<RemoteHost> {
    let mut hosts: Vec<RemoteHost> = Vec::new();
    // Aliases of the current `Host` line, as indexes into `hosts`.
    let mut current: Vec<usize> = Vec::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = split_directive(line) else {
            continue;
        };
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                current.clear();
                for alias in value.split_whitespace() {
                    let alias = alias.trim_matches('"');
                    if alias.contains(['*', '?', '!']) || !valid_host(alias) {
                        continue;
                    }
                    if hosts.iter().any(|host| host.label == alias) {
                        continue;
                    }
                    current.push(hosts.len());
                    hosts.push(RemoteHost {
                        label: alias.to_owned(),
                        host: alias.to_owned(),
                        port: SSH_DEFAULT_PORT,
                    });
                }
            }
            "match" => current.clear(),
            // The saved host stays the alias, so ssh applies the whole block (HostName,
            // IdentityFile, ProxyJump...); a `User` becomes the login in front of it.
            "user" => {
                let login = value.trim().trim_matches('"');
                for &index in &current {
                    let alias = hosts[index].label.clone();
                    let candidate = format!("{login}@{alias}");
                    if valid_host(&candidate) {
                        hosts[index].host = candidate;
                    }
                }
            }
            "port" => {
                if let Ok(port) = value.trim().parse::<u16>()
                    && port != 0
                {
                    for &index in &current {
                        hosts[index].port = port;
                    }
                }
            }
            _ => {}
        }
    }
    hosts
}

/// `Key value` or `Key=value`.
fn split_directive(line: &str) -> Option<(&str, &str)> {
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let (key, rest) = line.split_at(end);
    let value = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    (!key.is_empty() && !value.is_empty()).then_some((key, value))
}

impl State {
    /// Merge the hosts of `~/.ssh/config` into the saved list: the pane's **Sync** action.
    pub fn settings_remote_import_ssh_config(&mut self) {
        let path = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|home| home.join(".ssh").join("config"));
        let text = path
            .filter(|path| {
                std::fs::metadata(path)
                    .map(|meta| meta.len() <= MAX_CONFIG_BYTES)
                    .unwrap_or(false)
            })
            .and_then(|path| std::fs::read_to_string(path).ok());
        let Some(text) = text else {
            self.workflow_note(
                "No ~/.ssh/config found",
                "~/.ssh/config 파일을 찾지 못했습니다",
            );
            return;
        };
        self.settings_remote_merge_hosts(parse_ssh_config(&text));
    }

    /// Add the hosts of `found` that are not saved yet (same address and port), up to the list limit.
    pub fn settings_remote_merge_hosts(&mut self, found: Vec<RemoteHost>) {
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        let mut added = 0_usize;
        for candidate in found {
            if hosts.len() >= MAX_REMOTE_HOSTS {
                break;
            }
            if hosts
                .iter()
                .any(|h| h.host == candidate.host && h.port == candidate.port)
            {
                continue;
            }
            hosts.push(candidate);
            added += 1;
        }
        if added > 0 {
            self.save_workflow();
        }
        let en = format!("Imported {added} hosts from ~/.ssh/config");
        let ko = format!("~/.ssh/config에서 호스트 {added}개를 가져왔습니다");
        self.workflow_note(&en, &ko);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aliases_with_user_and_port() {
        let text = "Host build gpu\n  HostName 10.0.0.5\n  Port 2200\n  User me\n\nHost *\n  ServerAliveInterval 30\n\nHost !bad web?\nHost edge # comment\nHostName=edge.internal\n";
        let hosts = parse_ssh_config(text);
        let names: Vec<(&str, &str, u16)> = hosts
            .iter()
            .map(|h| (h.label.as_str(), h.host.as_str(), h.port))
            .collect();
        assert_eq!(
            names,
            vec![
                ("build", "me@build", 2200),
                ("gpu", "me@gpu", 2200),
                ("edge", "edge", SSH_DEFAULT_PORT),
            ]
        );
    }

    #[test]
    fn match_blocks_end_a_host_block() {
        let hosts = parse_ssh_config("Host a\nMatch user x\n HostName other\nPort 99\n");
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].host, "a");
        assert_eq!(hosts[0].port, SSH_DEFAULT_PORT);
    }
}
