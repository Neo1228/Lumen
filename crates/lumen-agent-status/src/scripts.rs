//! The managed hook script, its endpoint file and spool helpers.
//!
//! The script is written once per hook source into `<data>/agent-hooks/scripts/` and referenced
//! by absolute path from each CLI's own config. On every invocation it re-reads
//! `<data>/agent-hooks/endpoint.env` so a PTY that outlived an app restart reaches the live
//! server. It always prints `{}` first (permission hooks fail closed on empty stdout) and never
//! lets a failure of Lumen block the agent.

use std::path::{Path, PathBuf};

use super::agents::hooks;
use super::model::STATUS_HOOK_PROTOCOL_VERSION;

/// Directory under the Lumen data dir that holds hook state.
pub const AGENT_HOOKS_DIR: &str = "agent-hooks";
/// Endpoint file re-sourced by every hook call.
pub const ENDPOINT_FILE: &str = "endpoint.env";
/// Scripts directory.
pub const SCRIPTS_DIR: &str = "scripts";
/// Spool directory for events posted while the server was down.
pub const SPOOL_DIR: &str = "spool";

pub fn agent_hooks_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(AGENT_HOOKS_DIR)
}

pub fn endpoint_path(data_dir: &Path) -> PathBuf {
    agent_hooks_dir(data_dir).join(ENDPOINT_FILE)
}

pub fn spool_dir(data_dir: &Path) -> PathBuf {
    agent_hooks_dir(data_dir).join(SPOOL_DIR)
}

pub(crate) fn script_file_name(source: &str) -> String {
    if cfg!(windows) {
        format!("lumen-{source}-hook.cmd")
    } else {
        format!("lumen-{source}-hook.sh")
    }
}

pub fn script_path(data_dir: &Path, source: &str) -> PathBuf {
    agent_hooks_dir(data_dir)
        .join(SCRIPTS_DIR)
        .join(script_file_name(source))
}

/// Shell-quote one path for the command field of a hook config.
pub fn hook_command(script: &Path) -> String {
    let text = script.to_string_lossy();
    if cfg!(windows) {
        format!("\"{text}\"")
    } else {
        sh_quote(&text)
    }
}

/// The command field of `agent`'s hook config on this kind of system. Gemini CLI runs it in
/// PowerShell on Windows, which prints a quoted path instead of running it without `&`.
pub(super) fn hook_command_for(agent: &str, script: &Path, windows: bool) -> String {
    if windows && hooks(agent).is_some_and(|row| row.powershell_call) {
        format!("& '{}'", script.to_string_lossy().replace('\'', "''"))
    } else {
        hook_command(script)
    }
}

/// `text` as one `sh` word, quoted only when it needs it.
fn sh_quote(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.' | '~'))
    {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

fn write_private(parent: &Path, path: &Path, content: &str) -> Result<(), String> {
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    lumen_core::fsutil::write_atomic(path, content).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Write the endpoint file every hook script re-reads; owner-only (0600).
pub fn write_endpoint_file(
    data_dir: &Path,
    port: u16,
    token: &str,
    env_label: &str,
) -> Result<PathBuf, String> {
    let dir = agent_hooks_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = dir.join(ENDPOINT_FILE);
    // Events spooled while no server ran are stale and nothing reads them.
    let _ = std::fs::remove_dir_all(spool_dir(data_dir));
    // `sh` sources this file; `cmd` reads each value up to the end of its line.
    let word = |value: &str| {
        if cfg!(windows) {
            value.to_owned()
        } else {
            sh_quote(value)
        }
    };
    let content = format!(
        "LUMEN_AGENT_HOOK_PORT={port}\nLUMEN_AGENT_HOOK_TOKEN={}\nLUMEN_AGENT_HOOK_ENV={}\nLUMEN_AGENT_HOOK_VERSION={STATUS_HOOK_PROTOCOL_VERSION}\nLUMEN_AGENT_HOOK_TRANSPORT=raw-json\nLUMEN_AGENT_HOOK_ENDPOINT={}\n",
        word(token),
        word(env_label),
        word(&path.to_string_lossy()),
    );
    write_private(&dir, &path, &content)?;
    Ok(path)
}

/// The POSIX hook script for `source`.
pub fn posix_script(source: &str) -> String {
    let spool_name = format!("$spool_dir/{source}-$(date +%s)-$$.json");
    format!(
        r#"#!/bin/sh
# Lumen agent hook ({source}). Prints {{}} first so a failed hook never blocks the agent.
printf '{{}}\n'
payload=$(cat)
[ -n "$payload" ] || payload='{{}}'
if [ -n "$LUMEN_AGENT_HOOK_ENDPOINT" ] && [ -r "$LUMEN_AGENT_HOOK_ENDPOINT" ]; then
  . "$LUMEN_AGENT_HOOK_ENDPOINT" 2>/dev/null || :
fi
spool_dir="${{LUMEN_AGENT_HOOK_ENDPOINT%/*}}/spool"
spool_hook() {{
  [ -n "$spool_dir" ] || return 0
  set -- "$spool_dir"/*.json
  [ "$#" -lt 100 ] || return 0
  mkdir -p "$spool_dir" 2>/dev/null || return 0
  umask 077
  printf '%s' "$payload" > "{spool_name}" 2>/dev/null || :
}}
if [ -z "$LUMEN_AGENT_HOOK_PORT" ] || [ -z "$LUMEN_AGENT_HOOK_TOKEN" ]; then
  spool_hook
  exit 0
fi
cfg=$(mktemp "${{TMPDIR:-/tmp}}/lumen-hook.XXXXXX" 2>/dev/null) || {{ spool_hook; exit 0; }}
umask 077
printf 'header = "X-Lumen-Agent-Hook-Token: %s"\nheader = "X-Lumen-Pane-Key: %s"\n' \
  "$LUMEN_AGENT_HOOK_TOKEN" "${{LUMEN_PANE_KEY:-}}" > "$cfg" 2>/dev/null || {{ rm -f "$cfg"; spool_hook; exit 0; }}
printf '%s' "$payload" | curl -sS -X POST "http://127.0.0.1:${{LUMEN_AGENT_HOOK_PORT}}/hook/{source}" \
  --connect-timeout 0.5 --max-time 2 --noproxy "127.0.0.1" -K "$cfg" \
  -H "Content-Type: application/json" --data-binary @- >/dev/null 2>&1 || spool_hook
rm -f "$cfg" 2>/dev/null || :
exit 0
"#
    )
}

/// The Windows hook script for `source` (uses curl.exe bundled with Windows 10+).
pub fn windows_script(source: &str) -> String {
    format!(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\nchcp 65001 >nul\r\necho {{}}\r\nif not \"%LUMEN_AGENT_HOOK_ENDPOINT%\"==\"\" if exist \"%LUMEN_AGENT_HOOK_ENDPOINT%\" (for /f \"usebackq tokens=1,* delims==\" %%A in (\"%LUMEN_AGENT_HOOK_ENDPOINT%\") do set \"%%A=%%B\")\r\nif \"%LUMEN_AGENT_HOOK_PORT%\"==\"\" exit /b 0\r\nif \"%LUMEN_AGENT_HOOK_TOKEN%\"==\"\" exit /b 0\r\ncurl.exe -sS -X POST \"http://127.0.0.1:%LUMEN_AGENT_HOOK_PORT%/hook/{source}\" --connect-timeout 1 --max-time 2 --noproxy \"127.0.0.1\" -H \"Content-Type: application/json\" -H \"X-Lumen-Agent-Hook-Token: %LUMEN_AGENT_HOOK_TOKEN%\" -H \"X-Lumen-Pane-Key: %LUMEN_PANE_KEY%\" --data-binary @- >nul 2>&1\r\nexit /b 0\r\n"
    )
}

/// The marker file, beside the scripts' folder, that applies the gates outside Lumen's panes too.
pub const GATE_EVERYWHERE: &str = "gate-everywhere";

pub(crate) fn gate_file_name(source: &str) -> String {
    if cfg!(windows) {
        format!("lumen-{source}-gate.cmd")
    } else {
        format!("lumen-{source}-gate.sh")
    }
}

/// What a hook that has nothing to say prints: Kimi adds any output to the model's context.
fn silence(source: &str) -> &'static str {
    if hooks(source).is_some_and(|row| row.silent_reply) {
        ""
    } else {
        "{}"
    }
}

/// The POSIX gate script for `source`: hands the call to `lumen hook gate` inside a Lumen pane
/// or after the user's opt-in. A removed Lumen blocks nothing; a gate that fails blocks.
pub(super) fn posix_gate_script(source: &str, lumen: &Path, data_dir: &Path) -> String {
    let pass = match silence(source) {
        "" => "exit 0",
        _ => "{ printf '{}\\n'; exit 0; }",
    };
    let lumen = sh_quote(&lumen.to_string_lossy());
    let marker = sh_quote(
        &agent_hooks_dir(data_dir)
            .join(GATE_EVERYWHERE)
            .to_string_lossy(),
    );
    let data = sh_quote(&data_dir.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         # Lumen gate hook ({source}): the workspace's pre-tool gates.\n\
         [ -n \"$LUMEN_PANE_KEY\" ] || [ -e {marker} ] || {pass}\n\
         [ -x {lumen} ] || {pass}\n\
         {lumen} hook gate --agent {source} --data-dir {data} && exit 0\n\
         echo 'Lumen could not check this call against the workspace gates' >&2\n\
         exit 2\n"
    )
}

/// The Windows form of [`posix_gate_script`].
pub(super) fn windows_gate_script(source: &str, lumen: &Path, data_dir: &Path) -> String {
    // `cmd` expands `%` even inside quotes.
    let word = |path: &Path| path.to_string_lossy().replace('%', "%%");
    let pass = match silence(source) {
        "" => "exit /b 0".to_owned(),
        text => format!("(echo {text}& exit /b 0)"),
    };
    let lumen = word(lumen);
    let marker = word(&agent_hooks_dir(data_dir).join(GATE_EVERYWHERE));
    let data = word(data_dir);
    format!(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\n\
         chcp 65001 >nul\r\n\
         if \"%LUMEN_PANE_KEY%\"==\"\" if not exist \"{marker}\" {pass}\r\n\
         if not exist \"{lumen}\" {pass}\r\n\
         \"{lumen}\" hook gate --agent {source} --data-dir \"{data}\" && exit /b 0\r\n\
         echo Lumen could not check this call against the workspace gates 1>&2\r\n\
         exit /b 2\r\n"
    )
}

/// Write the gate script for `source`, which runs the Lumen program `lumen`.
pub(super) fn write_gate_script(
    data_dir: &Path,
    source: &str,
    lumen: &Path,
) -> Result<PathBuf, String> {
    let dir = agent_hooks_dir(data_dir).join(SCRIPTS_DIR);
    let path = dir.join(gate_file_name(source));
    let content = if cfg!(windows) {
        windows_gate_script(source, lumen, data_dir)
    } else {
        posix_gate_script(source, lumen, data_dir)
    };
    write_private(&dir, &path, &content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| err.to_string())?;
    }
    Ok(path)
}

/// Write the hook script for `source` and return its path.
pub fn write_hook_script(data_dir: &Path, source: &str) -> Result<PathBuf, String> {
    let path = script_path(data_dir, source);
    let parent = path
        .parent()
        .ok_or_else(|| "hook script has no parent".to_owned())?;
    let content = if cfg!(windows) {
        windows_script(source)
    } else {
        posix_script(source)
    };
    write_private(parent, &path, &content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| err.to_string())?;
    }
    Ok(path)
}

/// One queued hook request read from the loopback server.
#[derive(Clone, Debug)]
pub struct HookIngress {
    pub source: String,
    pub pane_key: String,
    pub body: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_gate_script_is_safe_for_a_non_ascii_profile() {
        let text = windows_gate_script(
            "claude",
            Path::new(r"C:\Users\주완\lumen.exe"),
            Path::new(r"C:\Users\주완\data"),
        );
        let utf8 = text.find("chcp 65001").expect("code page");
        assert!(text[..utf8].is_ascii(), "{text}");
    }

    #[test]
    fn scripts_embed_the_source_and_fail_open() {
        let sh = posix_script("claude");
        assert!(sh.starts_with("#!/bin/sh"));
        assert!(sh.contains("printf '{}"));
        assert!(sh.contains("/hook/claude"));
        assert!(sh.contains("LUMEN_AGENT_HOOK_ENDPOINT"));
        assert!(sh.contains("spool"));
        assert!(sh.contains("X-Lumen-Agent-Hook-Token"));
        let cmd = windows_script("gemini");
        assert!(cmd.contains("echo {}"));
        assert!(cmd.contains("/hook/gemini"));
    }

    #[cfg(unix)]
    #[test]
    fn a_data_dir_with_spaces_is_sourced_as_one_value() {
        let root = tempdir("spaces");
        let dir = root.join("My Data's");
        let path = write_endpoint_file(&dir, 1, "tok", "dev").expect("endpoint");
        let out = lumen_common::proc::command("/bin/sh")
            .arg("-c")
            .arg(". \"$1\" && printf %s \"$LUMEN_AGENT_HOOK_ENDPOINT\"")
            .arg("sh")
            .arg(&path)
            .current_dir(&root)
            .output()
            .expect("sh");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), path.to_string_lossy());
    }

    #[test]
    fn endpoint_file_is_owner_only_and_re_readable() {
        let dir = tempdir("endpoint");
        let path = write_endpoint_file(&dir, 43111, "tok123", "dev").expect("endpoint");
        assert_eq!(path, endpoint_path(&dir));
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains("LUMEN_AGENT_HOOK_PORT=43111"));
        assert!(text.contains("LUMEN_AGENT_HOOK_TOKEN=tok123"));
        assert!(text.contains(&format!("LUMEN_AGENT_HOOK_ENDPOINT={}", path.display())));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    fn tempdir(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-hook", tag)
    }
}
