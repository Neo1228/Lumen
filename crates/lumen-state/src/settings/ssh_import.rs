//! Import of saved hosts from the user's `~/.ssh/config`: every concrete `Host` alias becomes a
//! saved remote host. Only the alias is stored, so `ssh` applies the whole configuration (`User`,
//! `Port`, `HostName`, `IdentityFile`, `ProxyJump`, wildcard blocks) on every connect.

use std::path::{Path, PathBuf};

use super::experimental::{MAX_REMOTE_HOSTS, RemoteHost, host_address, valid_host};
use crate::State;

/// Largest config file read; anything larger is not a hand-written config.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
/// Most files followed through `Include`, the main one included.
const MAX_CONFIG_FILES: usize = 64;

/// The text of `path`, unless it is unreadable or too large.
fn read_config(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= MAX_CONFIG_BYTES)
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
}

/// Whether `name` matches `pattern`, where `*` is any run and `?` one character.
fn matches_glob(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|at| matches_glob(rest, &name[at..])),
        Some((&head, rest)) => name.split_first().is_some_and(|(&first, tail)| {
            (head == b'?' || head == first) && matches_glob(rest, tail)
        }),
    }
}

/// Files named by one `Include` word. Relative paths start at `~/.ssh`; wildcards are expanded in
/// the file name only.
fn include_paths(word: &str, home: &Path) -> Vec<PathBuf> {
    let path = match word.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => home.join(".ssh").join(word),
    };
    let Some(pattern) = path.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    if !pattern.contains(['*', '?']) {
        return vec![path];
    }
    let entries = path.parent().and_then(|dir| std::fs::read_dir(dir).ok());
    let mut found: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && matches_glob(pattern.as_bytes(), name.as_bytes())
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// Hosts declared by `~/.ssh/config` under `home` and the files it includes; `None` without one.
fn load_ssh_config(home: &Path) -> Option<Vec<RemoteHost>> {
    let main = read_config(&home.join(".ssh").join("config"))?;
    let mut hosts = Vec::new();
    let mut files = 1;
    let mut pending = vec![main];
    while let Some(text) = pending.pop() {
        for word in included(&text) {
            for path in include_paths(word, home) {
                if files < MAX_CONFIG_FILES
                    && let Some(text) = read_config(&path)
                {
                    files += 1;
                    pending.push(text);
                }
            }
        }
        for host in parse_ssh_config(&text) {
            if !hosts
                .iter()
                .any(|other: &RemoteHost| other.host == host.host)
            {
                hosts.push(host);
            }
        }
    }
    Some(hosts)
}

/// The words of every `Include` line of `text`.
fn included(text: &str) -> impl Iterator<Item = &str> {
    directives(text)
        .filter(|(key, _)| key.eq_ignore_ascii_case("include"))
        .flat_map(|(_, value)| value.split_whitespace())
        .map(|word| word.trim_matches('"'))
}

/// `Key value` and `Key=value` lines of `text`, without comments.
fn directives(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|raw| {
        let line = raw.split('#').next().unwrap_or("").trim();
        let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
        let (key, rest) = line.split_at(end);
        let value = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
        (!key.is_empty() && !value.is_empty()).then_some((key, value))
    })
}

/// Aliases declared by `text`, in file order. Patterns (`*`, `?`, `!`) and aliases that are not
/// valid host names are skipped.
#[must_use]
pub(super) fn parse_ssh_config(text: &str) -> Vec<RemoteHost> {
    let mut hosts: Vec<RemoteHost> = Vec::new();
    for (key, value) in directives(text) {
        if !key.eq_ignore_ascii_case("host") {
            continue;
        }
        for alias in value.split_whitespace() {
            let alias = alias.trim_matches('"');
            if alias.contains(['*', '?', '!'])
                || !valid_host(alias)
                || hosts.iter().any(|host| host.host == alias)
            {
                continue;
            }
            hosts.push(RemoteHost {
                label: alias.to_owned(),
                host: alias.to_owned(),
                ..RemoteHost::default()
            });
        }
    }
    hosts
}

impl State {
    /// Merge the hosts of `~/.ssh/config` into the saved list: the pane's **Sync** action.
    pub fn settings_remote_import_ssh_config(&mut self) {
        let found = std::env::var_os("HOME").and_then(|home| load_ssh_config(Path::new(&home)));
        let Some(found) = found else {
            self.settings_note(crate::i18n::tr("korean.msg.no_ssh_config_found"));
            return;
        };
        self.settings_remote_merge_hosts(found);
    }

    /// Add the hosts of `found` that are not saved yet, up to the list limit.
    pub fn settings_remote_merge_hosts(&mut self, found: Vec<RemoteHost>) {
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        let mut added = 0_usize;
        for candidate in found {
            if hosts.len() >= MAX_REMOTE_HOSTS {
                break;
            }
            // An earlier import may have saved the alias with a login in front of it.
            if hosts.iter().any(|h| {
                h.host == candidate.host
                    || (h.label == candidate.label && host_address(&h.host) == candidate.host)
            }) {
                continue;
            }
            hosts.push(candidate);
            added += 1;
        }
        if added > 0 {
            self.save_workflow();
        }
        let en = crate::i18n::tr_with(
            "korean.msg.imported_hosts_from_ssh_config",
            &[("added", &added)],
        );
        self.settings_note(en);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn only_concrete_aliases_are_stored_and_ssh_keeps_the_rest() {
        let text = "Host build gpu\n  HostName 10.0.0.5\n  Port 2200\n  User me\n\nHost *\n  User all\n\nHost !bad web?\nHost=edge # comment\nMatch user x\n Port 99\n";
        let hosts = parse_ssh_config(text);
        let saved: Vec<String> = hosts.iter().map(RemoteHost::ssh_command).collect();
        assert_eq!(saved, ["ssh build", "ssh gpu", "ssh edge"]);
    }

    #[test]
    fn included_files_are_read() {
        let home = TestDir::new("ssh-include");
        let ssh = home.join(".ssh");
        std::fs::create_dir_all(ssh.join("conf.d")).expect("dirs");
        std::fs::write(
            ssh.join("config"),
            "Include conf.d/*.conf missing\nHost main\n",
        )
        .expect("config");
        std::fs::write(
            ssh.join("conf.d/a.conf"),
            "Host extra\nInclude ~/.ssh/config\n",
        )
        .expect("include");
        std::fs::write(ssh.join("conf.d/skip.txt"), "Host skipped\n").expect("other");
        let names: Vec<String> = load_ssh_config(&home)
            .expect("config")
            .into_iter()
            .map(|host| host.host)
            .collect();
        assert_eq!(names, ["main", "extra"]);
        assert!(load_ssh_config(&ssh).is_none());
    }
}
