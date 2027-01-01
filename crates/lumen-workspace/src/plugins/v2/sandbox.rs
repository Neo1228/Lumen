//! Operating-system sandbox for `command` plugins, built from the capabilities the user granted.
//!
//! The plugin process talks to Lumen over stdio and reaches the network, other programs and the
//! workspace through the host API, which already enforces scopes. The sandbox makes that the only
//! way: the child gets no sockets at all, can read only system files, its own folder and the
//! granted `fs:read`/`fs:write` roots, and can write only into granted `fs:write` roots plus its
//! own data folder.
//!
//! Mechanisms, all through helper programs (no `unsafe`, no extra dependencies):
//! * macOS: `sandbox-exec` with a generated profile (`deny default`).
//! * Linux: `bwrap` (bubblewrap) with a minimal mount namespace and no network; without it
//!   `unshare --user --net` (network only, reported as partial).
//! * Windows and everything else: not available; the consent dialog says so.
//!
//! When no mechanism is available the plugin still runs with the user's permissions and the
//! consent dialog shows that plainly. When a mechanism is available but fails to start the
//! plugin, the start fails: the host never silently falls back once it told the user it was on.

use super::caps::{Capability, CapabilityKind, FsRoot, Scope};
use lumen_common::sandbox::sbpl_quote;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;

/// How the child is confined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mechanism {
    /// macOS `sandbox-exec`.
    SandboxExec,
    /// Linux bubblewrap.
    Bwrap,
    /// Linux `unshare`: new network namespace only.
    UnshareNet,
    /// Nothing available on this system.
    None,
}

/// Whether to confine a plugin process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SandboxMode {
    /// Use the best mechanism the system has.
    #[default]
    Auto,
    /// Run unconfined (tests, or a system without a mechanism).
    Off,
}

/// What the host can promise on this system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxStatus {
    pub mechanism: Mechanism,
    /// `full`, `partial` or `none`.
    pub level: &'static str,
    /// One plain sentence naming what is enforced and what is not.
    pub summary: String,
}

impl SandboxStatus {
    fn of(mechanism: Mechanism) -> Self {
        let (level, summary) = match mechanism {
            Mechanism::SandboxExec => (
                "full",
                "Sandboxed by macOS (sandbox-exec): no direct network, files limited to the granted folders.",
            ),
            Mechanism::Bwrap => (
                "full",
                "Sandboxed by bubblewrap: no direct network, files limited to the granted folders.",
            ),
            Mechanism::UnshareNet => (
                "partial",
                "Partly sandboxed (Linux unshare): no direct network; files are NOT limited.",
            ),
            Mechanism::None => (
                "none",
                "Not sandboxed on this system: the program runs with your permissions and can reach any file and the network.",
            ),
        };
        Self {
            mechanism,
            level,
            summary: summary.to_owned(),
        }
    }
}

/// The mechanism this system offers, probed once.
pub fn detect() -> SandboxStatus {
    static STATUS: LazyLock<SandboxStatus> = LazyLock::new(probe);
    STATUS.clone()
}

fn probe() -> SandboxStatus {
    if cfg!(target_os = "macos") {
        let sandbox_exec = Path::new("/usr/bin/sandbox-exec");
        if sandbox_exec.is_file()
            && runs_ok(
                sandbox_exec,
                &["-p", "(version 1)(allow default)", "/usr/bin/true"],
            )
        {
            return SandboxStatus::of(Mechanism::SandboxExec);
        }
    } else if cfg!(target_os = "linux") {
        if let Some(bwrap) = lumen_common::sandbox::bwrap().map(PathBuf::from)
            && {
                // With the arguments of a plugin: a container may forbid some of them. `/bin/sh`
                // is on every system, `/usr/bin/true` is not on NixOS.
                let shell = Path::new("/bin/sh");
                let args = bwrap_args(&SandboxPlan::default(), shell, Path::exists);
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                runs_ok(&bwrap, &[&args[..], &["/bin/sh", "-c", ":"]].concat())
            }
        {
            return SandboxStatus::of(Mechanism::Bwrap);
        }
        if let Some(unshare) = lumen_common::proc::find_program("unshare")
            && runs_ok(&unshare, &["--user", "--net", "true"])
        {
            return SandboxStatus::of(Mechanism::UnshareNet);
        }
    }
    SandboxStatus::of(Mechanism::None)
}

fn runs_ok(program: &Path, args: &[&str]) -> bool {
    lumen_common::proc::command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Folders the sandboxed child may touch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SandboxPlan {
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    /// The folder of the copy Lumen starts agents through: never written.
    pub locked: Vec<PathBuf>,
    /// Its lock files: a handle for reading is enough to hold one.
    pub hidden: Vec<PathBuf>,
    /// Why these folders cannot be granted.
    pub refused: Option<String>,
}

fn canon(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    if !list.contains(&path) {
        list.push(path);
    }
}

/// Derive the folders from the granted capabilities. The plugin folder is always readable and the
/// data folder always writable; `workspace` roots only count when a workspace is open.
pub fn plan_for(
    granted: &[Capability],
    plugin_dir: &Path,
    data_dir: &Path,
    workspace: Option<&Path>,
) -> SandboxPlan {
    let mut plan = SandboxPlan::default();
    push_unique(&mut plan.read, canon(plugin_dir));
    push_unique(&mut plan.read, canon(data_dir));
    push_unique(&mut plan.write, canon(data_dir));
    for cap in granted {
        let Scope::Roots(roots) = &cap.scope else {
            continue;
        };
        let write = cap.kind == CapabilityKind::FsWrite;
        if !write && cap.kind != CapabilityKind::FsRead {
            continue;
        }
        for root in roots {
            let path = match root {
                FsRoot::Workspace => workspace.map(canon),
                FsRoot::PluginData => Some(canon(data_dir)),
                FsRoot::PluginDir => Some(canon(plugin_dir)),
            };
            if let Some(path) = path {
                push_unique(&mut plan.read, path.clone());
                if write {
                    push_unique(&mut plan.write, path);
                }
            }
        }
    }
    if let Some(home) = lumen_common::host::home_dir() {
        close_launcher(&mut plan, &home);
    }
    plan
}

/// The same rules as the command sandbox: Lumen starts what is in the launcher's folder
/// outside any sandbox.
fn close_launcher(plan: &mut SandboxPlan, home: &Path) {
    // Resolved as far as it exists, so that a link on the way counts.
    let root = lumen_common::scratch::launcher_root(home);
    let launcher = root
        .ancestors()
        .find_map(|there| {
            let real = lumen_common::paths::canonicalize(there).ok()?;
            let rest = root.strip_prefix(there).ok()?;
            // Joining nothing would leave a separator at the end.
            Some(if rest.as_os_str().is_empty() {
                real
            } else {
                real.join(rest)
            })
        })
        .unwrap_or_else(|| root.clone());
    if plan
        .write
        .iter()
        .any(|folder| launcher.starts_with(folder) || folder.starts_with(&launcher))
    {
        plan.refused = Some(
            "a folder the plugin may write holds the copy Lumen starts agents through".to_owned(),
        );
    }
    plan.hidden.push(launcher.join("locks"));
    plan.locked.push(launcher);
}

/// The macOS profile text: deny everything, then allow system files, the plan's folders and
/// execution of the plugin program and system programs. No `network*` rule: sockets are denied.
pub fn macos_profile(plan: &SandboxPlan, program: &Path) -> String {
    let mut text = String::from("(version 1)\n(deny default)\n(import \"system.sb\")\n");
    text.push_str("(allow process-fork)\n(allow sysctl-read)\n(allow file-read-metadata)\n");
    text.push_str("(allow file-read*\n");
    for system in [
        "/usr",
        "/bin",
        "/sbin",
        "/System",
        "/Library",
        "/private/etc",
        "/dev",
        "/opt/homebrew",
        "/private/var/db",
    ] {
        text.push_str(&format!("  (subpath {})\n", sbpl_quote(Path::new(system))));
    }
    text.push_str(&format!("  (subpath {})\n", sbpl_quote(&canon(program))));
    for path in &plan.read {
        text.push_str(&format!("  (subpath {})\n", sbpl_quote(path)));
    }
    text.push_str(")\n(allow process-exec*\n");
    for system in ["/usr", "/bin", "/sbin", "/System", "/opt/homebrew"] {
        text.push_str(&format!("  (subpath {})\n", sbpl_quote(Path::new(system))));
    }
    text.push_str(&format!("  (subpath {})\n", sbpl_quote(&canon(program))));
    for path in &plan.read {
        text.push_str(&format!("  (subpath {})\n", sbpl_quote(path)));
    }
    text.push_str(")\n(allow file-write*\n  (literal \"/dev/null\")\n  (literal \"/dev/tty\")\n");
    for path in &plan.write {
        text.push_str(&format!("  (subpath {})\n", sbpl_quote(path)));
    }
    text.push_str(")\n");
    // Later rules win: a hook written there would run outside the sandbox.
    text.push_str("(deny file-write* (regex #\"/\\.[gG][iI][tT](/|$)\"))\n");
    for path in &plan.locked {
        text.push_str(&format!(
            "(deny file-write* (subpath {}))\n",
            sbpl_quote(path)
        ));
    }
    for path in &plan.hidden {
        text.push_str(&format!(
            "(deny file-read* file-write* (subpath {}))\n",
            sbpl_quote(path)
        ));
    }
    text
}

/// Arguments for `bwrap` ahead of the program.
pub fn bwrap_args(
    plan: &SandboxPlan,
    program: &Path,
    exists: impl Fn(&Path) -> bool,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "--die-with-parent",
        "--new-session",
        "--unshare-net",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
    ]
    .map(str::to_owned)
    .to_vec();
    for system in [
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/etc/ssl",
        "/etc/ld.so.cache",
        // Where NixOS keeps its programs, and the names they have on PATH.
        "/nix/store",
        "/run/current-system",
    ] {
        if exists(Path::new(system)) {
            args.extend(["--ro-bind".into(), system.into(), system.into()]);
        }
    }
    // A bare name is looked up inside, in the system folders; there is no path to open for it.
    let named = program.is_relative();
    let program = canon(program);
    let mut bound: Vec<&PathBuf> = Vec::new();
    for path in &plan.read {
        if plan.write.contains(path) {
            continue;
        }
        args.extend([
            "--ro-bind".into(),
            path.display().to_string(),
            path.display().to_string(),
        ]);
        bound.push(path);
    }
    for path in &plan.write {
        args.extend([
            "--bind".into(),
            path.display().to_string(),
            path.display().to_string(),
        ]);
        // Over the writable bind: a hook written there would run outside the sandbox.
        let git = path.join(".git").display().to_string();
        // Not through a link: that would show the plugin whatever it points at.
        if !path.join(".git").is_symlink() {
            args.extend(["--ro-bind-try".into(), git.clone(), git]);
        }
    }
    // Only where a bound folder shows them is there anything to close.
    let shown = |path: &Path| {
        plan.read
            .iter()
            .chain(&plan.write)
            .any(|folder| path.starts_with(folder))
    };
    for path in plan
        .locked
        .iter()
        .filter(|path| shown(path) && exists(path))
    {
        let path = path.display().to_string();
        args.extend(["--ro-bind".into(), path.clone(), path]);
    }
    for path in plan
        .hidden
        .iter()
        .filter(|path| shown(path) && exists(path))
    {
        args.extend(["--tmpfs".into(), path.display().to_string()]);
    }
    if !named
        && !plan
            .read
            .iter()
            .chain(&plan.write)
            .any(|dir| program.starts_with(dir))
        && !["/usr", "/bin", "/sbin", "/lib"]
            .iter()
            .any(|dir| program.starts_with(dir))
    {
        args.extend([
            "--ro-bind".into(),
            program.display().to_string(),
            program.display().to_string(),
        ]);
    }
    args.push("--".into());
    args
}

/// Whether the folders of `plan` still mean what the person granted.
fn confinable(plan: &SandboxPlan, program: &Path) -> Result<(), String> {
    if let Some(why) = &plan.refused {
        return Err(why.clone());
    }
    // A command may have made a link where git will look for hooks.
    if let Some(link) = plan
        .write
        .iter()
        .map(|folder| folder.join(".git"))
        .find(|git| git.is_symlink())
    {
        return Err(format!("`{}` is a symbolic link", link.display()));
    }
    // A plugin that writes its own folder must not point its program out of it: the target
    // would be shown to it.
    let Some(own) = plan.read.first().filter(|own| plan.write.contains(own)) else {
        return Ok(());
    };
    let inside = program
        .parent()
        .is_some_and(|parent| canon(parent).starts_with(own));
    if inside && program.is_symlink() && !canon(program).starts_with(own) {
        return Err(format!(
            "`{}` is a symbolic link out of the plugin folder, which the plugin may write",
            program.display()
        ));
    }
    Ok(())
}

/// Rewrite `program args` so the OS confines it. Returns the original pair when `mode` is off or
/// the system has no mechanism.
pub fn wrap(
    mode: SandboxMode,
    plan: &SandboxPlan,
    program: &Path,
    args: &[String],
) -> Result<(PathBuf, Vec<String>), String> {
    if mode == SandboxMode::Off {
        return Ok((program.to_path_buf(), args.to_vec()));
    }
    let status = detect();
    if matches!(status.mechanism, Mechanism::SandboxExec | Mechanism::Bwrap) {
        confinable(plan, program)?;
    }
    match status.mechanism {
        Mechanism::None => Ok((program.to_path_buf(), args.to_vec())),
        Mechanism::SandboxExec => {
            let mut out = vec![
                "-p".to_owned(),
                macos_profile(plan, program),
                program.display().to_string(),
            ];
            out.extend(args.iter().cloned());
            Ok((PathBuf::from("/usr/bin/sandbox-exec"), out))
        }
        Mechanism::Bwrap => {
            let bwrap = lumen_common::sandbox::bwrap()
                .map(PathBuf::from)
                .ok_or("bubblewrap disappeared")?;
            let mut out = bwrap_args(plan, program, |path| path.exists());
            out.push(program.display().to_string());
            out.extend(args.iter().cloned());
            Ok((bwrap, out))
        }
        Mechanism::UnshareNet => {
            let unshare =
                lumen_common::proc::find_program("unshare").ok_or("unshare disappeared")?;
            let mut out = vec!["--user".to_owned(), "--net".to_owned(), "--".to_owned()];
            out.push(program.display().to_string());
            out.extend(args.iter().cloned());
            Ok((unshare, out))
        }
    }
}

/// Consent-dialog text: the sandbox status plus what the granted capabilities open inside it.
pub fn consent_line(granted: &[Capability], status: &SandboxStatus) -> String {
    if status.mechanism == Mechanism::None {
        return status.summary.clone();
    }
    let writes = granted
        .iter()
        .any(|cap| cap.kind == CapabilityKind::FsWrite);
    format!(
        "{} {}",
        status.summary,
        if writes {
            "Network, web and program access go through Lumen and stay limited to what you grant."
        } else {
            "Network, web and program access go through Lumen and stay limited to what you grant; it cannot write outside its own folder."
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(kind: CapabilityKind, scope: Scope) -> Capability {
        Capability { kind, scope }
    }

    #[test]
    fn plan_follows_grants() {
        let dir = lumen_common::testutil::TestDir::new("sandbox");
        let (plugin, data, ws) = (dir.join("p"), dir.join("d"), dir.join("w"));
        for path in [&plugin, &data, &ws] {
            std::fs::create_dir_all(path).unwrap();
        }
        let none = plan_for(&[], &plugin, &data, Some(&ws));
        assert_eq!(none.write, vec![canon(&data)]);
        assert!(!none.read.contains(&canon(&ws)));
        let read = plan_for(
            &[cap(
                CapabilityKind::FsRead,
                Scope::Roots(vec![FsRoot::Workspace]),
            )],
            &plugin,
            &data,
            Some(&ws),
        );
        assert!(read.read.contains(&canon(&ws)));
        assert!(!read.write.contains(&canon(&ws)));
        let write = plan_for(
            &[cap(
                CapabilityKind::FsWrite,
                Scope::Roots(vec![FsRoot::Workspace]),
            )],
            &plugin,
            &data,
            Some(&ws),
        );
        assert!(write.write.contains(&canon(&ws)));
        let closed = plan_for(
            &[cap(
                CapabilityKind::FsWrite,
                Scope::Roots(vec![FsRoot::Workspace]),
            )],
            &plugin,
            &data,
            None,
        );
        assert_eq!(closed.write, vec![canon(&data)]);
    }

    #[test]
    fn profile_has_no_network_and_quotes_paths() {
        let plan = SandboxPlan {
            read: vec![PathBuf::from("/x/a\"b")],
            write: vec![PathBuf::from("/x/data")],
            ..SandboxPlan::default()
        };
        let text = macos_profile(&plan, Path::new("/x/bin/run"));
        assert!(text.contains("(deny default)"));
        assert!(!text.contains("network"));
        assert!(text.contains("a\\\"b"));
        assert!(text.contains("(subpath \"/x/data\")"));
    }

    #[test]
    fn bwrap_arguments_isolate() {
        let plan = SandboxPlan {
            read: vec![PathBuf::from("/p/plugin"), PathBuf::from("/p/data")],
            write: vec![PathBuf::from("/p/data")],
            ..SandboxPlan::default()
        };
        let args = bwrap_args(&plan, Path::new("/p/plugin/run"), |_| true);
        assert!(args.contains(&"--unshare-net".to_owned()));
        let joined = args.join(" ");
        assert!(joined.contains("--ro-bind /p/plugin /p/plugin"));
        assert!(joined.contains("--bind /p/data /p/data"));
        assert!(!joined.contains("--ro-bind /p/data"));
        assert_eq!(args.last().map(String::as_str), Some("--"));
        assert!(joined.contains("--ro-bind /nix/store /nix/store"));
        assert!(joined.contains("--ro-bind /run/current-system /run/current-system"));
        let named = bwrap_args(&plan, Path::new("python3"), |_| true).join(" ");
        assert!(!named.contains("python3"), "{named}");
    }

    #[test]
    fn off_mode_and_status_text() {
        let plan = SandboxPlan::default();
        let (program, args) = wrap(
            SandboxMode::Off,
            &plan,
            Path::new("/bin/true"),
            &["a".into()],
        )
        .unwrap();
        assert_eq!(program, Path::new("/bin/true"));
        assert_eq!(args, vec!["a".to_owned()]);
        let none = SandboxStatus::of(Mechanism::None);
        assert!(consent_line(&[], &none).contains("Not sandboxed"));
        let full = SandboxStatus::of(Mechanism::Bwrap);
        assert!(consent_line(&[], &full).contains("through Lumen"));
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;
        use std::io::Read as _;

        fn run(plan: &SandboxPlan, script: &str) -> (String, bool) {
            let (program, args) = wrap(
                SandboxMode::Auto,
                plan,
                Path::new("/bin/sh"),
                &["-c".into(), script.into()],
            )
            .unwrap();
            let mut child = lumen_common::proc::command(program)
                .args(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut out = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                let _ = stdout.read_to_string(&mut out);
            }
            let ok = child.wait().unwrap().success();
            (out, ok)
        }

        #[test]
        fn enforces_files_and_network() {
            if detect().mechanism != Mechanism::SandboxExec {
                return;
            }
            let dir = lumen_common::testutil::TestDir::new("sandbox");
            let data = canon(&{
                let path = dir.join("data");
                std::fs::create_dir_all(&path).unwrap();
                path
            });
            let outside = canon(&dir).join("outside.txt");
            std::fs::write(&outside, "secret").unwrap();
            let plan = SandboxPlan {
                read: vec![data.clone()],
                write: vec![data.clone()],
                ..SandboxPlan::default()
            };
            let script = format!(
                "echo ok > {d}/a.txt && echo wrote; cat {o} 2>/dev/null && echo LEAK; echo x > {p}/b.txt 2>/dev/null && echo ESCAPED; echo end",
                d = data.display(),
                o = outside.display(),
                p = canon(&dir).display(),
            );
            let (out, _) = run(&plan, &script);
            assert!(out.contains("wrote"), "{out}");
            assert!(out.contains("end"), "{out}");
            assert!(!out.contains("LEAK"), "{out}");
            assert!(!out.contains("ESCAPED"), "{out}");
            assert!(!canon(&dir).join("b.txt").exists());
        }

        #[test]
        fn blocks_sockets() {
            if detect().mechanism != Mechanism::SandboxExec {
                return;
            }
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let script =
                format!("/usr/bin/curl -s -m 3 http://127.0.0.1:{port}/ >/dev/null; echo done");
            let (out, _) = run(&SandboxPlan::default(), &script);
            assert!(out.contains("done"));
            assert!(
                listener.accept().is_err(),
                "the sandboxed child reached a local socket"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_plugin_may_not_write_a_folder_that_holds_the_launcher() {
        let dir = lumen_common::testutil::TestDir::new("sandbox-launcher");
        let home = canon(&dir);
        let cache = home.join(".cache");
        std::fs::create_dir_all(cache.join("lumen-launcher/locks")).unwrap();
        let mut plan = SandboxPlan {
            write: vec![cache.clone()],
            ..SandboxPlan::default()
        };
        close_launcher(&mut plan, &home);
        assert!(confinable(&plan, Path::new("/bin/sh")).is_err());
        let profile = macos_profile(&plan, Path::new("/bin/sh"));
        let launcher = sbpl_quote(&cache.join("lumen-launcher"));
        assert!(
            profile.contains(&format!("(deny file-write* (subpath {launcher}))")),
            "{profile}"
        );

        // A folder that only reads it, as the home folder, sees no lock file either.
        let mut plan = SandboxPlan {
            read: vec![home.clone()],
            ..SandboxPlan::default()
        };
        close_launcher(&mut plan, &home);
        assert_eq!(plan.refused, None);
        let args = bwrap_args(&plan, Path::new("/bin/sh"), |_| true).join(" ");
        let locks = cache.join("lumen-launcher/locks").display().to_string();
        assert!(args.contains(&format!("--tmpfs {locks}")), "{args}");
    }

    #[cfg(unix)]
    #[test]
    fn a_plugin_is_not_bound_or_started_through_a_link() {
        let dir = lumen_common::testutil::TestDir::new("sandbox-link");
        let root = canon(&dir);
        let (own, ws) = (root.join("plugin"), root.join("ws"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::os::unix::fs::symlink("..", ws.join(".git")).unwrap();
        let read = SandboxPlan {
            read: vec![own.clone(), ws.clone()],
            ..SandboxPlan::default()
        };
        let write = SandboxPlan {
            write: vec![ws.clone()],
            ..read
        };
        let args = bwrap_args(&write, Path::new("/bin/sh"), |_| true);
        let git = ws.join(".git").display().to_string();
        assert!(!args.contains(&git), "{args:?}");
        assert!(confinable(&write, Path::new("/bin/sh")).is_err());

        std::os::unix::fs::symlink("/etc/hosts", own.join("run")).unwrap();
        let mut plan = SandboxPlan {
            read: vec![own.clone()],
            ..SandboxPlan::default()
        };
        assert!(confinable(&plan, &own.join("run")).is_ok());
        plan.write.push(own.clone());
        assert!(confinable(&plan, &own.join("run")).is_err());
    }

    #[test]
    fn bwrap_keeps_git_folders_read_only() {
        let plan = SandboxPlan {
            read: Vec::new(),
            write: vec![PathBuf::from("/w")],
            ..SandboxPlan::default()
        };
        let args = bwrap_args(&plan, Path::new("/usr/bin/true"), |_| true);
        let git = PathBuf::from("/w").join(".git").display().to_string();
        let ro = args
            .windows(3)
            .position(|w| w[0] == "--ro-bind-try" && w[1] == git);
        let rw = args
            .windows(3)
            .position(|w| w[0] == "--bind" && w[1] == "/w");
        assert!(rw.zip(ro).is_some_and(|(rw, ro)| rw < ro), "{args:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_sandbox_refuses_writes_into_git() {
        let dir = lumen_common::testutil::TestDir::new("sandbox-git");
        let ws = canon(&dir);
        std::fs::create_dir_all(ws.join(".git/hooks")).unwrap();
        let plan = SandboxPlan {
            read: vec![ws.clone()],
            write: vec![ws.clone()],
            ..SandboxPlan::default()
        };
        let shell = Path::new("/bin/sh");
        let write = |name: &str| {
            lumen_common::proc::command("/usr/bin/sandbox-exec")
                .args(["-p", &macos_profile(&plan, shell), "/bin/sh", "-c"])
                .arg(format!("echo x > '{}'", ws.join(name).display()))
                .status()
                .is_ok_and(|status| status.success())
        };
        assert!(write("notes.txt"));
        assert!(!write(".git/hooks/pre-commit"));
        assert!(!write(".GIT/hooks/post-commit"));
    }
}
