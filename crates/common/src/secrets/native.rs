//! OS credential stores driven through their command-line tools.
//!
//! - macOS: `/usr/bin/security -i` (commands on stdin, so the secret never appears in `ps`).
//! - Linux: `secret-tool` (libsecret; the secret goes through stdin).
//! - Windows: PowerShell calling the Credential Manager API (`CredWrite`/`CredRead`); the secret
//!   goes through stdin and the account through an environment variable.
//!
//! Every tool call goes through [`CommandRunner`] so tests drive the backends with a fake.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::{SecretBackend, SecretError};
use crate::proc::{CaptureLimits, WaitOutcome, capture, spawn_group};

/// Output of a finished tool.
#[derive(Clone, Debug, Default)]
pub struct CommandOutput {
    /// Exit code (`-1` when the process was killed).
    pub code: i32,
    /// Captured standard output.
    pub stdout: Vec<u8>,
    /// Captured standard error.
    pub stderr: Vec<u8>,
}

/// Runs a program with optional stdin. The only process boundary of this module.
pub trait CommandRunner: Send + Sync + std::fmt::Debug {
    /// Run `program args` with `stdin` and extra `env`, bounded in time and output.
    ///
    /// # Errors
    /// The program could not be started or did not finish in time.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, SecretError>;
}

/// Spawns real processes.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, SecretError> {
        let mut command = Command::new(crate::host::program(program));
        command
            .args(args)
            .envs(env.iter().copied())
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn_group(&mut command)
            .map_err(|err| SecretError::Tool(format!("{program}: {err}")))?;
        if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
            // A tool that exits early closes the pipe; its exit code carries the failure.
            let _ = pipe.write_all(bytes);
        }
        let limits = CaptureLimits {
            timeout: Duration::from_secs(15),
            max_bytes: 64 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_millis(200),
        };
        let captured = capture(&mut child, limits);
        match captured.outcome {
            WaitOutcome::Exited(status) => Ok(CommandOutput {
                code: status.code().unwrap_or(-1),
                stdout: captured.stdout,
                stderr: captured.stderr,
            }),
            WaitOutcome::TimedOut => Err(SecretError::Tool(format!("{program} timed out"))),
            WaitOutcome::Failed(err) => Err(SecretError::Tool(format!("{program}: {err}"))),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn trimmed(output: &CommandOutput) -> String {
    String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\n', '\r'])
        .to_owned()
}

fn failure(tool: &str, output: &CommandOutput) -> SecretError {
    let detail = String::from_utf8_lossy(&output.stderr);
    let detail = detail.trim();
    let detail: String = detail.chars().take(160).collect();
    SecretError::Tool(format!("{tool} exited {}: {detail}", output.code))
}

/// macOS Keychain through `security -i`.
#[derive(Debug)]
pub struct KeychainBackend {
    runner: Box<dyn CommandRunner>,
    service: String,
    program: String,
}

impl KeychainBackend {
    /// Backend for keychain `service`, running `program` (normally `/usr/bin/security`).
    #[must_use]
    pub fn new(runner: Box<dyn CommandRunner>, service: &str, program: &str) -> Self {
        Self {
            runner,
            service: service.to_owned(),
            program: program.to_owned(),
        }
    }

    fn interactive(&self, line: &str) -> Result<CommandOutput, SecretError> {
        self.runner
            .run(&self.program, &["-i"], Some(line.as_bytes()), &[])
    }
}

impl SecretBackend for KeychainBackend {
    fn name(&self) -> &'static str {
        "macOS Keychain"
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let out = self.runner.run(
            &self.program,
            &[
                "find-generic-password",
                "-s",
                &self.service,
                "-a",
                account,
                "-w",
            ],
            None,
            &[],
        )?;
        match out.code {
            0 => Ok(Some(trimmed(&out))),
            // errSecItemNotFound surfaces as exit 44.
            44 => Ok(None),
            _ => Err(failure("security", &out)),
        }
    }

    fn put(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        if !secret.bytes().all(|byte| (0x20..0x7f).contains(&byte)) {
            return Err(SecretError::Unsupported(
                "the Keychain path stores printable ASCII secrets only".into(),
            ));
        }
        let line = format!(
            "add-generic-password -U -s {} -a {account} -X {}\n",
            self.service,
            hex(secret.as_bytes())
        );
        let out = self.interactive(&line)?;
        if out.code != 0 {
            return Err(failure("security", &out));
        }
        // Interactive mode swallows per-command errors into its output; confirm by reading back.
        match self.get(account)? {
            Some(stored) if stored == secret => Ok(()),
            _ => Err(SecretError::Tool("security did not store the item".into())),
        }
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let line = format!("delete-generic-password -s {} -a {account}\n", self.service);
        self.interactive(&line).map(|_| ())
    }
}

/// Linux Secret Service through `secret-tool`.
#[derive(Debug)]
pub struct SecretToolBackend {
    runner: Box<dyn CommandRunner>,
    service: String,
}

impl SecretToolBackend {
    /// Backend using attribute `service=<service>`.
    #[must_use]
    pub fn new(runner: Box<dyn CommandRunner>, service: &str) -> Self {
        Self {
            runner,
            service: service.to_owned(),
        }
    }
}

impl SecretBackend for SecretToolBackend {
    fn name(&self) -> &'static str {
        "Secret Service (libsecret)"
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let out = self.runner.run(
            "secret-tool",
            &["lookup", "service", &self.service, "account", account],
            None,
            &[],
        )?;
        match (out.code, out.stdout.is_empty()) {
            (0, false) => Ok(Some(trimmed(&out))),
            // No match: exit 1 with nothing on stdout and nothing on stderr.
            (1, true) if out.stderr.iter().all(u8::is_ascii_whitespace) => Ok(None),
            (0, true) => Ok(None),
            _ => Err(failure("secret-tool", &out)),
        }
    }

    fn put(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        let label = format!("{} {account}", self.service);
        let out = self.runner.run(
            "secret-tool",
            &[
                "store",
                "--label",
                &label,
                "service",
                &self.service,
                "account",
                account,
            ],
            Some(secret.as_bytes()),
            &[],
        )?;
        if out.code == 0 {
            Ok(())
        } else {
            Err(failure("secret-tool", &out))
        }
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let out = self.runner.run(
            "secret-tool",
            &["clear", "service", &self.service, "account", account],
            None,
            &[],
        )?;
        if out.code == 0 || out.code == 1 {
            Ok(())
        } else {
            Err(failure("secret-tool", &out))
        }
    }
}

/// PowerShell script shared by the three Credential Manager operations. `$env:LUMEN_CRED_OP` is
/// `put`, `get` or `del`; the target name is `$env:LUMEN_CRED_TARGET`; `put` reads the secret from stdin.
/// Exit codes: 0 ok, 3 not found.
const CRED_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LumenCred {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct CREDENTIAL {
    public UInt32 Flags; public UInt32 Type; public string TargetName; public string Comment;
    public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
    public UInt32 CredentialBlobSize; public IntPtr CredentialBlob; public UInt32 Persist;
    public UInt32 AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName;
  }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredWrite(ref CREDENTIAL credential, UInt32 flags);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredRead(string target, UInt32 type, UInt32 flags, out IntPtr credential);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredDelete(string target, UInt32 type, UInt32 flags);
  [DllImport("advapi32.dll")] static extern void CredFree(IntPtr buffer);
  public static bool Write(string target, string secret) {
    byte[] bytes = System.Text.Encoding.Unicode.GetBytes(secret);
    IntPtr blob = Marshal.AllocCoTaskMem(bytes.Length);
    try {
      Marshal.Copy(bytes, 0, blob, bytes.Length);
      CREDENTIAL c = new CREDENTIAL();
      c.Type = 1; c.TargetName = target; c.CredentialBlobSize = (UInt32)bytes.Length;
      c.CredentialBlob = blob; c.Persist = 2; c.UserName = "lumen";
      return CredWrite(ref c, 0);
    } finally { Marshal.FreeCoTaskMem(blob); }
  }
  public static string Read(string target) {
    IntPtr ptr;
    if (!CredRead(target, 1, 0, out ptr)) return null;
    try {
      CREDENTIAL c = (CREDENTIAL)Marshal.PtrToStructure(ptr, typeof(CREDENTIAL));
      return Marshal.PtrToStringUni(c.CredentialBlob, (int)c.CredentialBlobSize / 2);
    } finally { CredFree(ptr); }
  }
  public static bool Delete(string target) { return CredDelete(target, 1, 0); }
}
'@
$target = $env:LUMEN_CRED_TARGET
switch ($env:LUMEN_CRED_OP) {
  'put' { $secret = [Console]::In.ReadToEnd(); if (-not [LumenCred]::Write($target, $secret)) { exit 2 } }
  'get' { $value = [LumenCred]::Read($target); if ($null -eq $value) { exit 3 }; [Console]::Out.Write($value) }
  'del' { [void][LumenCred]::Delete($target) }
  default { exit 4 }
}
"#;

/// Windows Credential Manager through PowerShell.
#[derive(Debug)]
pub struct WindowsCredBackend {
    runner: Box<dyn CommandRunner>,
    service: String,
}

impl WindowsCredBackend {
    /// Backend whose targets are `<service>:<account>`.
    #[must_use]
    pub fn new(runner: Box<dyn CommandRunner>, service: &str) -> Self {
        Self {
            runner,
            service: service.to_owned(),
        }
    }

    fn call(
        &self,
        op: &str,
        account: &str,
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, SecretError> {
        let target = format!("{}:{account}", self.service);
        self.runner.run(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                CRED_SCRIPT,
            ],
            stdin,
            &[("LUMEN_CRED_OP", op), ("LUMEN_CRED_TARGET", &target)],
        )
    }
}

impl SecretBackend for WindowsCredBackend {
    fn name(&self) -> &'static str {
        "Windows Credential Manager"
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let out = self.call("get", account, None)?;
        match out.code {
            0 => Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned())),
            3 => Ok(None),
            _ => Err(failure("powershell", &out)),
        }
    }

    fn put(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        let out = self.call("put", account, Some(secret.as_bytes()))?;
        if out.code == 0 {
            Ok(())
        } else {
            Err(failure("powershell", &out))
        }
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let out = self.call("del", account, None)?;
        if out.code == 0 {
            Ok(())
        } else {
            Err(failure("powershell", &out))
        }
    }
}

#[cfg(test)]
pub(super) mod fakes {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;

    pub(crate) type Call = (String, Vec<String>, Option<Vec<u8>>);

    /// A fake OS tool that emulates `security -i`, `secret-tool` or the PowerShell script.
    #[derive(Debug, Default)]
    pub(crate) struct FakeTools {
        pub(crate) items: Mutex<BTreeMap<String, String>>,
        /// Every invocation: program, args, whether stdin was given and the env keys seen.
        pub(crate) calls: Mutex<Vec<Call>>,
    }

    fn ok(stdout: &str) -> Result<CommandOutput, SecretError> {
        Ok(CommandOutput {
            code: 0,
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }

    fn code(code: i32) -> Result<CommandOutput, SecretError> {
        Ok(CommandOutput {
            code,
            ..CommandOutput::default()
        })
    }

    fn arg_after<'a>(args: &[&'a str], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| *arg == flag)
            .and_then(|index| args.get(index + 1).copied())
    }

    impl CommandRunner for std::sync::Arc<FakeTools> {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            stdin: Option<&[u8]>,
            env: &[(&str, &str)],
        ) -> Result<CommandOutput, SecretError> {
            if let Ok(mut calls) = self.calls.lock() {
                calls.push((
                    program.to_owned(),
                    args.iter().map(|arg| (*arg).to_owned()).collect(),
                    stdin.map(<[u8]>::to_vec),
                ));
            }
            let mut items = self
                .items
                .lock()
                .map_err(|_poisoned| SecretError::Tool("lock".into()))?;
            if program.ends_with("security") {
                if args == ["-i"] {
                    let line = String::from_utf8_lossy(stdin.unwrap_or_default()).into_owned();
                    let words: Vec<&str> = line.split_whitespace().collect();
                    let account = arg_after(&words, "-a").unwrap_or_default().to_owned();
                    match words.first().copied() {
                        Some("add-generic-password") => {
                            let data = arg_after(&words, "-X").unwrap_or_default();
                            let bytes: Vec<u8> = (0..data.len() / 2)
                                .filter_map(|i| {
                                    u8::from_str_radix(&data[i * 2..i * 2 + 2], 16).ok()
                                })
                                .collect();
                            items.insert(account, String::from_utf8_lossy(&bytes).into_owned());
                            return ok("");
                        }
                        Some("delete-generic-password") => {
                            items.remove(&account);
                            return ok("");
                        }
                        _ => return code(1),
                    }
                }
                let account = arg_after(args, "-a").unwrap_or_default();
                return match items.get(account) {
                    Some(value) => ok(&format!("{value}\n")),
                    None => code(44),
                };
            }
            if program == "secret-tool" {
                let account = args.last().copied().unwrap_or_default();
                return match args.first().copied() {
                    Some("store") => {
                        items.insert(
                            account.to_owned(),
                            String::from_utf8_lossy(stdin.unwrap_or_default()).into_owned(),
                        );
                        ok("")
                    }
                    Some("lookup") => match items.get(account) {
                        Some(value) => ok(value),
                        None => code(1),
                    },
                    Some("clear") => {
                        items.remove(account);
                        ok("")
                    }
                    _ => code(2),
                };
            }
            // PowerShell
            let op = env
                .iter()
                .find(|(k, _)| *k == "LUMEN_CRED_OP")
                .map(|(_, v)| *v);
            let target = env
                .iter()
                .find(|(k, _)| *k == "LUMEN_CRED_TARGET")
                .map(|(_, v)| (*v).to_owned())
                .unwrap_or_default();
            match op {
                Some("put") => {
                    items.insert(
                        target,
                        String::from_utf8_lossy(stdin.unwrap_or_default()).into_owned(),
                    );
                    ok("")
                }
                Some("get") => match items.get(&target) {
                    Some(value) => ok(value),
                    None => code(3),
                },
                Some("del") => {
                    items.remove(&target);
                    ok("")
                }
                _ => code(4),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::fakes::FakeTools;
    use super::*;

    fn runner(tools: &Arc<FakeTools>) -> Box<dyn CommandRunner> {
        Box::new(Arc::clone(tools))
    }

    #[test]
    fn keychain_round_trips_and_never_puts_the_secret_on_argv() {
        let tools = Arc::new(FakeTools::default());
        let backend = KeychainBackend::new(runner(&tools), "lumen", "/usr/bin/security");
        assert_eq!(backend.get("github.main").unwrap(), None);
        backend.put("github.main", "ghp_secret123").unwrap();
        assert_eq!(
            backend.get("github.main").unwrap().as_deref(),
            Some("ghp_secret123")
        );
        backend.delete("github.main").unwrap();
        assert_eq!(backend.get("github.main").unwrap(), None);
        for (_, args, _) in tools.calls.lock().unwrap().iter() {
            assert!(
                args.iter().all(|arg| !arg.contains("ghp_secret123")),
                "secret leaked to argv: {args:?}"
            );
        }
    }

    #[test]
    fn keychain_refuses_non_printable_secrets() {
        let tools = Arc::new(FakeTools::default());
        let backend = KeychainBackend::new(runner(&tools), "lumen", "/usr/bin/security");
        assert!(matches!(
            backend.put("a", "line\nbreak"),
            Err(SecretError::Unsupported(_))
        ));
        assert!(matches!(
            backend.put("a", "héllo"),
            Err(SecretError::Unsupported(_))
        ));
    }

    #[test]
    fn secret_tool_round_trips_through_stdin() {
        let tools = Arc::new(FakeTools::default());
        let backend = SecretToolBackend::new(runner(&tools), "lumen");
        assert_eq!(backend.get("linear.acme").unwrap(), None);
        backend.put("linear.acme", "lin_api_x").unwrap();
        assert_eq!(
            backend.get("linear.acme").unwrap().as_deref(),
            Some("lin_api_x")
        );
        backend.delete("linear.acme").unwrap();
        assert_eq!(backend.get("linear.acme").unwrap(), None);
        for (_, args, _) in tools.calls.lock().unwrap().iter() {
            assert!(args.iter().all(|arg| !arg.contains("lin_api_x")));
        }
    }

    #[test]
    fn windows_backend_passes_secret_on_stdin_and_target_in_env() {
        let tools = Arc::new(FakeTools::default());
        let backend = WindowsCredBackend::new(runner(&tools), "lumen");
        backend.put("jira.site", "tok").unwrap();
        assert_eq!(backend.get("jira.site").unwrap().as_deref(), Some("tok"));
        assert_eq!(backend.get("missing").unwrap(), None);
        backend.delete("jira.site").unwrap();
        assert_eq!(backend.get("jira.site").unwrap(), None);
        for (program, args, _) in tools.calls.lock().unwrap().iter() {
            assert_eq!(program, "powershell.exe");
            assert!(args.iter().all(|arg| !arg.contains("tok\n")));
        }
    }

    /// Talks to the real login keychain with a throwaway item; run with `--ignored` on a Mac.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses the real macOS login keychain; run with LUMEN_TEST_REAL_HOST=1"]
    fn real_keychain_round_trip() {
        let backend = KeychainBackend::new(
            Box::new(SystemRunner),
            "lumen-selftest",
            "/usr/bin/security",
        );
        backend.put("selftest.acct", "tok_real_123").unwrap();
        assert_eq!(
            backend.get("selftest.acct").unwrap().as_deref(),
            Some("tok_real_123")
        );
        backend.put("selftest.acct", "tok_real_456").unwrap();
        assert_eq!(
            backend.get("selftest.acct").unwrap().as_deref(),
            Some("tok_real_456")
        );
        backend.delete("selftest.acct").unwrap();
        assert_eq!(backend.get("selftest.acct").unwrap(), None);
    }
}
