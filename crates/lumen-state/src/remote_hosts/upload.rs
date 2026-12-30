//! Copying local files to a host: a path typed into a remote shell, or given to a remote
//! agent, has to exist on that machine. Bytes go over `ssh` (sharing the open connection) into
//! `~/.lumen/drops/`.

use std::io::Write;
use std::path::{Path, PathBuf};

use lumen_provider::ImageAttachment;
use lumen_terminal::terminal_store::RemoteTerminal;

use super::store::HostKey;
use super::{RemoteConnect, classify_ssh_error};
use crate::State;
use crate::settings::RemoteHost;
use crate::status::StatusMessage;

/// Largest file copied to a host.
const MAX_UPLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// A file name that needs no quoting inside the upload script.
fn upload_file_name(name: &str) -> String {
    let mut safe: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let keep = safe.len().saturating_sub(80);
    safe.replace_range(..keep, "");
    let safe = safe.trim_start_matches(['.', '-']);
    if safe.is_empty() {
        "file".to_owned()
    } else {
        safe.to_owned()
    }
}

/// The POSIX script that stores stdin as `name` and prints the full path.
fn upload_script(name: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    format!(
        "sh -c 'umask 077; d=\"$HOME/.lumen/drops\"; mkdir -p \"$d\" && cat > \"$d/{stamp}-{name}\" \
         && printf %s \"$d/{stamp}-{name}\"'"
    )
}

/// Store `bytes` on the host and return the path there.
pub(crate) fn upload_bytes(
    connect: &RemoteConnect,
    name: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let script = upload_script(&upload_file_name(name));
    let args = connect.command_args(&script);
    let mut child = super::piped_command(&connect.program, &args, &connect.env)?
        .spawn()
        .map_err(|err| format!("could not run {}: {err}", connect.program))?;
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut stdin| stdin.write_all(bytes));
    let output = child
        .wait_with_output()
        .map_err(|err| format!("could not run {}: {err}", connect.program))?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || path.is_empty() {
        return Err(classify_ssh_error(
            &String::from_utf8_lossy(&output.stderr),
            &connect.host,
        ));
    }
    written.map_err(|err| format!("upload: {err}"))?;
    Ok(path)
}

/// Store an attached image on the host and return its path there.
pub(crate) fn upload_image(
    connect: &RemoteConnect,
    image: &ImageAttachment,
) -> Result<String, String> {
    let bytes = crate::attachments::decode_base64(&image.data)
        .ok_or_else(|| lumen_i18n::tr("terminal_browser.remote.image_unreadable"))?;
    let extension = image.media_type.rsplit('/').next().unwrap_or("png");
    let name = if Path::new(&image.name).extension().is_some() {
        image.name.clone()
    } else {
        format!("image.{extension}")
    };
    upload_bytes(connect, &name, &bytes)
}

/// The bytes and name of the local file to copy.
fn read_for_upload(path: &Path) -> Result<(Vec<u8>, String), String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let meta = std::fs::metadata(path).map_err(|err| err.to_string())?;
    if !meta.is_file() {
        return Err(lumen_i18n::tr("terminal_browser.remote.upload_files_only"));
    }
    if meta.len() > MAX_UPLOAD_BYTES {
        return Err(lumen_i18n::tr("terminal_browser.remote.upload_too_large"));
    }
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    Ok((bytes, name))
}

impl State {
    /// The saved host a remote terminal runs on, else one made from the tab's own address.
    pub(crate) fn connect_for_terminal(&mut self, remote: &RemoteTerminal) -> RemoteConnect {
        let key = HostKey::of_terminal(remote);
        let host = self
            .remote_host_index(&key)
            .and_then(|index| self.remote_hosts().get(index).cloned())
            .unwrap_or_else(|| RemoteHost {
                label: remote.host.clone(),
                host: remote.host.clone(),
                port: remote.port,
                jump_host: remote.jump_host.clone(),
                ..RemoteHost::default()
            });
        self.remote_connect_to(&host)
    }

    /// Copy the local file `source` to the terminal's host, then type its path there. A failed
    /// copy types nothing and says why.
    pub(crate) fn upload_to_remote_terminal(&mut self, remote: RemoteTerminal, source: PathBuf) {
        let connect = self.connect_for_terminal(&remote);
        let host = connect.host.clone();
        self.status = StatusMessage::info(lumen_i18n::tr_with(
            "terminal_browser.remote.uploading",
            &[("host", &host)],
        ));
        self.spawn_task(
            "upload",
            move || {
                read_for_upload(&source)
                    .and_then(|(bytes, name)| upload_bytes(&connect, &name, &bytes))
            },
            move |state, result| match result {
                Ok(path) if state.terminal_remote().as_ref() == Some(&remote) => {
                    let typed = format!("{} ", super::shell_quote(&path));
                    state.terminal_send(typed.as_bytes());
                    state.status = StatusMessage::success(lumen_i18n::tr_with(
                        "terminal_browser.remote.uploaded",
                        &[("path", &path), ("host", &host)],
                    ));
                }
                // The tab changed meanwhile: say where the file went, type nothing.
                Ok(path) => {
                    state.status = StatusMessage::success(lumen_i18n::tr_with(
                        "terminal_browser.remote.uploaded",
                        &[("path", &path), ("host", &host)],
                    ));
                }
                Err(err) => {
                    state.status = StatusMessage::error(lumen_i18n::tr_with(
                        "terminal_browser.remote.upload_failed",
                        &[("err", &err)],
                    ));
                }
            },
        );
    }
}
