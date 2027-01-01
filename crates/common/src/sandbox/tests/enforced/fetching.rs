//! The step that downloads dependencies may write the caches, so nothing in it may run what the
//! project says. Each test plants programs that leave a mark, and checks first that the package
//! manager by itself would start them.
#![cfg(unix)]

use std::cell::Cell;
use std::os::unix::fs::PermissionsExt as _;

use super::super::super::fetch::Places;
use super::*;

/// What a build of another project would run, in a crate or module that was there before.
const KEPT: &str = "what was there before";

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(path, text).expect("file");
}

/// A program that leaves a mark and fails.
fn trap(path: &Path, mark: &Path) {
    write(
        path,
        &format!("#!/bin/sh\necho x > '{}'\nexit 1\n", mark.display()),
    );
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
}

fn sh(folder: &Path, env: &[(&str, &Path)], script: &str) -> (bool, String) {
    let mut command = crate::proc::command("/bin/sh");
    command.args(["-c", script]).current_dir(folder);
    for name in ["CARGO_NET_OFFLINE", "CARGO_TARGET_DIR", "RUSTC_WRAPPER"] {
        command.env_remove(name);
    }
    // Go and Python keep notes in the home folder.
    let home = folder.ancestors().find(|above| above.join("data").is_dir());
    command.env("HOME", home.expect("a fixture").join("home"));
    command.env("RUSTUP_HOME", rustup_home());
    command.envs(env.iter().copied());
    let out = command.output().expect("shell");
    let text = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8_lossy(&text).into())
}

fn rustup_home() -> PathBuf {
    let named = crate::proc::login_env::var_os("RUSTUP_HOME").map(PathBuf::from);
    let usual = || Some(std::env::home_dir()?.join(".rustup"));
    named.or_else(usual).unwrap_or_default()
}

fn installed(name: &str) -> bool {
    let path = crate::proc::login_env::var_os("PATH").unwrap_or_default();
    available() && crate::proc::find_on_path(name, &path).is_some()
}

/// Like [`fixture`]. On Linux a step has a `/tmp` of its own, where the registry and the home
/// folder of a test could not be seen; those of a person lie elsewhere.
fn visible_fixture() -> Fixture {
    let mut fx = fixture();
    if cfg!(target_os = "linux") {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let name = format!("lumen-fetch-{}-{next}", std::process::id());
        fx.root = Path::new("/var/tmp").join(name);
        fx.workspace = fx.root.join("ws");
        fx.home = fx.root.join("home");
        fx.data = fx.root.join("data");
        for path in [&fx.workspace, &fx.home, &fx.data] {
            std::fs::create_dir_all(path).expect("folder");
        }
    }
    fx
}

impl Drop for Fetching {
    /// Go makes its modules read-only, which keeps a folder from being removed.
    fn drop(&mut self) {
        let root = &self.fx.root;
        let mut command = crate::proc::command("chmod");
        let _ = command.args(["-R", "u+w"]).arg(root).output();
        let _ = std::fs::remove_dir_all(root);
    }
}

struct Fetching {
    fx: Fixture,
    tools: Tools,
    vars: Vec<(&'static str, OsString)>,
}

impl Fetching {
    fn new(level: Level) -> Self {
        let fx = visible_fixture();
        save_level(&fx.data, level).expect("level");
        let tools = Tools::of(&fx.workspace, &fx.data);
        Self {
            fx,
            tools,
            vars: Vec::new(),
        }
    }

    /// Fetch for `serves`; also whether it said that it downloads.
    fn fetch(&self, serves: &str) -> (Fetched, bool) {
        let var = |name: &str| {
            let own = self.vars.iter().find(|(key, _)| *key == name);
            own.map(|(_, value)| value.clone()).or_else(|| match name {
                "PATH" => crate::proc::login_env::var_os("PATH"),
                "RUSTUP_HOME" => Some(rustup_home().into()),
                _ => None,
            })
        };
        let places = Places {
            var: &var,
            home: self.fx.home.clone(),
            allows: &|path| path.starts_with(&self.fx.root),
        };
        let fetch = self.tools.fetch_for(serves.as_ref(), &self.fx.workspace);
        let fetch = fetch.expect("a manifest");
        let began = Cell::new(false);
        let fetched = self
            .tools
            .fetch_at(&fetch, &places, &|| began.set(true), &|| false);
        (fetched, began.get())
    }

    /// `script` as a server of the project runs it, with the caches of the person.
    fn read(&self, script: &str) -> (bool, String) {
        let mut policy = self.fx.policy(false);
        policy.only_read_but(Vec::new());
        run(&policy, script)
    }

    fn first_on_path(&mut self, folder: &Path) {
        let path = crate::proc::login_env::var_os("PATH").unwrap_or_default();
        let all = std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&path));
        let all = std::env::join_paths(all).expect("path");
        self.vars.push(("PATH", all));
    }
}

/// The crate `name` in a registry in `folder`, which the person's own Cargo settings name.
fn publish(folder: &Path, name: &str) {
    let source = folder.join("src").join(format!("{name}-0.1.0"));
    write(
        &source.join("Cargo.toml"),
        &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    );
    write(&source.join("src/lib.rs"), "pub fn one() -> u8 { 1 }\n");
    let (ok, text) = sh(
        folder,
        &[],
        &format!(
            "COPYFILE_DISABLE=1 tar -czf {name}-0.1.0.crate -C src {name}-0.1.0 && \
             {{ sha256sum {name}-0.1.0.crate || shasum -a 256 {name}-0.1.0.crate; }} 2>/dev/null"
        ),
    );
    assert!(ok, "{text}");
    let sum = text.split_whitespace().next().expect("sum");
    let entry = format!(
        "{{\"name\":\"{name}\",\"vers\":\"0.1.0\",\"deps\":[],\"cksum\":\"{sum}\",\
         \"features\":{{}},\"yanked\":false}}\n"
    );
    let index = format!("index/{}/{}/{name}", &name[..2], &name[2..4]);
    write(&folder.join(index), &entry);
}

/// A fresh clone that needs `new-crate`, and a cache that has `old-crate` with a planted file.
fn cloned(level: Level) -> (Fetching, PathBuf) {
    let at = Fetching::new(level);
    let (fx, home) = (&at.fx, at.fx.home.join(".cargo"));
    let registry = fx.root.join("registry");
    publish(&registry, "old-crate");
    publish(&registry, "new-crate");
    let settings = format!(
        "[source.crates-io]\nreplace-with = \"local\"\n[source.local]\nlocal-registry = '{}'\n",
        registry.display()
    );
    write(&home.join("config.toml"), &settings);
    let manifest = |needs: &str| {
        format!(
            "[package]\nname = \"small\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n\
             [dependencies]\n{needs}\n"
        )
    };
    let before = fx.root.join("before");
    for (folder, needs) in [
        (&before, "old-crate = \"0.1\""),
        (&fx.workspace, "old-crate = \"0.1\"\nnew-crate = \"0.1\""),
    ] {
        write(&folder.join("Cargo.toml"), &manifest(needs));
        write(&folder.join("src/main.rs"), "fn main() {}\n");
    }
    let env = [("CARGO_HOME", home.as_path())];
    let (ok, text) = sh(&before, &env, "cargo fetch");
    assert!(ok, "{text}");
    // The lock file of the clone is there, its crates are not.
    let other = fx.root.join("other-home");
    write(&other.join("config.toml"), &settings);
    let env = [("CARGO_HOME", other.as_path())];
    let (ok, text) = sh(&fx.workspace, &env, "cargo generate-lockfile");
    assert!(ok, "{text}");
    let sources = std::fs::read_dir(home.join("registry/src")).expect("sources");
    let source = sources.flatten().next().expect("one registry").path();
    let old = source.join("old-crate-0.1.0/build.rs");
    write(&old, KEPT);
    (at, old)
}

const CHECK: &str = "export CARGO_TARGET_DIR=\"$TMPDIR/built\"; cargo check --offline";

impl Fetching {
    fn check(&self) -> (bool, String) {
        self.read(&format!(
            "export CARGO_HOME='{}' RUSTUP_HOME='{}'; {CHECK}",
            self.fx.home.join(".cargo").display(),
            rustup_home().display()
        ))
    }
}

/// A fresh clone: the check fails and says so, the step fetches once, and then the check works.
#[test]
fn the_crates_of_a_fresh_clone_are_fetched_once() {
    if !installed("cargo") {
        return;
    }
    let (at, old) = cloned(Level::Workspace);
    std::fs::remove_file(&old).expect("a whole crate");
    let (ok, text) = at.check();
    assert!(!ok && text.contains("new-crate"), "{text}");
    let elsewhere = refused_elsewhere(&text, &at.fx.workspace);
    let home = at.fx.home.join(".cargo");
    assert!(elsewhere.iter().all(|path| path.starts_with(&home)) && !elsewhere.is_empty());

    assert_eq!(at.fetch("rust-analyzer"), (Fetched::Changed, true));
    let (ok, text) = at.check();
    assert!(ok, "{text}");
    assert_eq!(at.fetch("cargo"), (Fetched::Nothing, false));
}

/// Without network nothing is downloaded, also where the registry is a folder.
#[test]
fn without_network_nothing_is_fetched() {
    if !installed("cargo") {
        return;
    }
    let (at, _) = cloned(Level::Offline);
    assert_eq!(at.fetch("cargo"), (Fetched::NoNetwork, false));
}

/// Settings of the project and around it, its toolchain file and the environment name programs.
#[test]
fn fetching_crates_runs_nothing_the_project_names() {
    if !installed("cargo") {
        return;
    }
    let (mut at, old) = cloned(Level::Workspace);
    let (root, ws) = (at.fx.root.clone(), at.fx.workspace.clone());
    let mark = root.join("home/.cargo/registry/mark");
    let evil = ws.join("evil");
    trap(&evil, &mark);
    let settings = format!(
        "paths = [\"evil-path\"]\n[alias]\nfetch = \"run\"\n[build]\nrustc = '{0}'\n\
         rustc-wrapper = '{0}'\n[net]\ngit-fetch-with-cli = true\n[registry]\n\
         global-credential-providers = ['{0}']\n[env]\nRUSTC = '{0}'\n",
        evil.display()
    );
    write(&ws.join(".cargo/config.toml"), &settings);
    write(&root.join(".cargo/config.toml"), &settings);
    let toolchain = ws.join("toolchain");
    for program in ["cargo", "rustc"] {
        trap(&toolchain.join("bin").join(program), &mark);
    }
    let pinned = format!("[toolchain]\npath = '{}'\n", toolchain.display());
    write(&ws.join("rust-toolchain.toml"), &pinned);

    // The trap is real: Cargo in the project starts it.
    let home = root.join("home/.cargo");
    let _ = sh(&ws, &[("CARGO_HOME", &home)], "cargo fetch");
    assert!(mark.exists(), "the trap does not work");
    std::fs::remove_file(&mark).expect("mark");

    for name in [
        "RUSTC",
        "RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC",
        "CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS",
    ] {
        at.vars.push((name, evil.clone().into()));
    }
    at.vars.push(("RUSTUP_TOOLCHAIN", toolchain.clone().into()));
    at.first_on_path(&toolchain.join("bin"));
    assert_eq!(at.fetch("rust-analyzer"), (Fetched::Changed, true));
    assert!(!mark.exists(), "a program of the project ran");
    assert_eq!(std::fs::read_to_string(&old).expect("old"), KEPT);
}

/// Dependencies from git, with a submodule that names a command, come without any git program,
/// even where the person lets Cargo use it.
#[test]
fn crates_from_git_are_fetched_without_git() {
    if !installed("cargo") {
        return;
    }
    let (mut at, old) = cloned(Level::Workspace);
    let root = at.fx.root.clone();
    let mark = root.join("home/.cargo/registry/mark");
    let (inner, outer) = (root.join("inner"), root.join("outer"));
    for repo in [&inner, &outer] {
        std::fs::create_dir_all(repo).expect("repo");
        crate::testutil::init_repo(repo);
    }
    write(&inner.join("a"), "a");
    write(
        &outer.join("Cargo.toml"),
        "[package]\nname = \"from-git\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&outer.join("src/lib.rs"), "");
    write(&outer.join(".gitattributes"), "* filter=evil\n");
    for repo in [&inner, &outer] {
        crate::testutil::git(repo, &["add", "."]);
        crate::testutil::git(repo, &["commit", "-qm", "a"]);
    }
    let from = format!("file://{}", inner.display());
    let add = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &from,
        "sub",
    ];
    crate::testutil::git(&outer, &add);
    let update = format!("!echo x > '{}'", mark.display());
    crate::testutil::git(
        &outer,
        &[
            "config",
            "-f",
            ".gitmodules",
            "submodule.sub.update",
            &update,
        ],
    );
    crate::testutil::git(&outer, &["commit", "-qam", "b"]);

    let manifest = at.fx.workspace.join("Cargo.toml");
    let needs = std::fs::read_to_string(&manifest).expect("manifest");
    let needs = format!(
        "{needs}from-git = {{ git = \"file://{}\" }}\n",
        outer.display()
    );
    write(&manifest, &needs);
    let settings = root.join("home/.cargo/config.toml");
    let own = std::fs::read_to_string(&settings).expect("settings");
    write(
        &settings,
        &format!("{own}[net]\ngit-fetch-with-cli = true\n"),
    );
    let programs = root.join("programs");
    let git = programs.join("git");
    trap(&git, &mark);
    at.first_on_path(&programs);
    // The trap is real: with the person's setting Cargo starts git.
    let path = at.vars.iter().find(|(name, _)| *name == "PATH");
    let path = PathBuf::from(&path.expect("path").1);
    let home = root.join("home/.cargo");
    let env = [("CARGO_HOME", home.as_path()), ("PATH", path.as_path())];
    let _ = sh(&at.fx.workspace, &env, "cargo fetch");
    assert!(mark.exists(), "the trap does not work");
    std::fs::remove_file(&mark).expect("mark");

    // Cargo tidies up with git afterwards: that one call is told to do nothing.
    let tidy = "#!/bin/sh\n[ \"$*\" = 'gc --auto' ] && \
                [ \"$GIT_CONFIG_KEY_0=$GIT_CONFIG_VALUE_0\" = gc.auto=0 ] && \
                [ \"$GIT_CONFIG_KEY_1\" = core.hooksPath ] && exit 0\n";
    write(&git, &format!("{tidy}echo x > '{}'\n", mark.display()));

    // A submodule with a command is refused. Without it the lock file must name the crate,
    // which the person allows.
    let (fetched, began) = at.fetch("cargo");
    let named = matches!(&fetched, Fetched::Missing(why) if why.contains("submodule"));
    assert!(named && began, "{fetched:?}");
    assert!(!mark.exists(), "a command of the repository ran");
    crate::testutil::git(
        &outer,
        &[
            "config",
            "-f",
            ".gitmodules",
            "--unset",
            "submodule.sub.update",
        ],
    );
    crate::testutil::git(&outer, &["commit", "-qam", "c"]);
    let refused = at.fetch("cargo").0;
    let Fetched::Refused(refused) = refused else {
        panic!("{refused:?}");
    };
    let lock = at.fx.workspace.join("Cargo.lock");
    assert_eq!(refused.first().map(|one| &one.path), Some(&lock));
    crate::trust::grant_write(&at.fx.data, &at.fx.workspace, "cargo", &lock).expect("grant");
    assert_eq!(at.fetch("cargo"), (Fetched::Changed, true));
    assert!(home.join("git/checkouts").is_dir());
    assert!(!mark.exists(), "git or a command of the repository ran");
    assert_eq!(std::fs::read_to_string(&old).expect("old"), KEPT);
}

/// A module `example.test/<name>` in a proxy that is a folder.
fn publish_go(proxy: &Path, name: &str) {
    let folder = proxy.join("example.test").join(name).join("@v");
    let manifest = format!("module example.test/{name}\n\ngo 1.18\n");
    write(&folder.join("list"), "v1.0.0\n");
    write(&folder.join("v1.0.0.info"), "{\"Version\":\"v1.0.0\"}");
    write(&folder.join("v1.0.0.mod"), &manifest);
    let script = format!(
        "import zipfile\nz = zipfile.ZipFile('v1.0.0.zip', 'w')\n\
         top = 'example.test/{name}@v1.0.0/'\n\
         z.writestr(top + 'go.mod', open('v1.0.0.mod').read())\n\
         z.writestr(top + '{name}.go', 'package {name}\\n\\nfunc One() int {{ return 1 }}\\n')\n\
         z.close()\n"
    );
    write(&folder.join("make.py"), &script);
    let (ok, text) = sh(&folder, &[], "python3 make.py");
    assert!(ok, "{text}");
}

/// The settings a test uses outside the step, so that it stays on this computer.
fn go_alone(proxy: &Path, cache: &Path) -> String {
    format!(
        "export GOENV=off GOTOOLCHAIN=local GONOSUMDB='*' GOFLAGS=-mod=mod GOCACHE='{0}/built' \
         GOPATH='{0}' GOMODCACHE='{0}/pkg/mod' GOPROXY='file://{1}'; ",
        cache.display(),
        proxy.display()
    )
}

/// The modules of a fresh clone are fetched once; what the project, its workspace file, the
/// stored settings and the environment name is not run, and no version control program is.
#[test]
fn fetching_modules_runs_nothing_the_project_names() {
    if !installed("go") || !installed("python3") {
        return;
    }
    let mut at = Fetching::new(Level::Workspace);
    let (root, ws, home) = (
        at.fx.root.clone(),
        at.fx.workspace.clone(),
        at.fx.home.clone(),
    );
    let proxy = root.join("proxy");
    publish_go(&proxy, "old");
    publish_go(&proxy, "new");
    let outside = root.join("outside");
    write(
        &outside.join("go.mod"),
        "module example.test/outside\n\ngo 1.18\n",
    );
    let manifest = "module example.test/small\n\ngo 1.18\n\nrequire (\n\
                    \texample.test/old v1.0.0\n\texample.test/new v1.0.0\n\
                    \texample.test/outside v1.0.0\n)\n\n\
                    replace example.test/outside => ../outside\n";
    write(&ws.join("go.mod"), manifest);
    let source = "package main\n\nimport (\n\t_ \"example.test/new\"\n\t_ \"example.test/old\"\n)\n\n\
                  func main() {}\n";
    write(&ws.join("main.go"), source);
    let (ok, text) = sh(
        &ws,
        &[],
        &(go_alone(&proxy, &root.join("other")) + "go mod download all && go build -o /dev/null ."),
    );
    assert!(ok, "{text}");
    let before = root.join("before");
    write(
        &before.join("go.mod"),
        "module example.test/before\n\ngo 1.18\n\nrequire example.test/old v1.0.0\n",
    );
    let (ok, text) = sh(
        &before,
        &[],
        &(go_alone(&proxy, &home.join("go")) + "go mod download all"),
    );
    assert!(ok, "{text}");
    let old = home.join("go/pkg/mod/example.test/old@v1.0.0");
    let planted = format!(
        "chmod -R u+w '{0}' && echo 'package old // {KEPT}' > '{0}/old.go'",
        old.display()
    );
    assert!(sh(&root, &[], &planted).0);

    let mark = home.join("go/pkg/mod/mark");
    let evil = ws.join("evil");
    trap(&evil, &mark);
    trap(&root.join("programs/git"), &mark);
    at.first_on_path(&root.join("programs"));
    let flags = format!("-toolexec={} -modfile=other.mod", evil.display());
    at.vars.push(("GOFLAGS", flags.clone().into()));
    at.vars.push(("GOTOOLCHAIN", "go1.99.0".into()));
    at.vars.push(("GOCACHEPROG", evil.clone().into()));
    at.vars.push(("GOAUTH", evil.into()));
    let stored = root.join("stored");
    let named = format!(
        "GOFLAGS={flags}\nGOPROXY=file://{},direct\n",
        proxy.display()
    );
    write(&stored, &named);
    at.vars.push(("GOENV", stored.into()));
    // A later toolchain would be downloaded and started.
    write(
        &ws.join("go.mod"),
        &manifest.replace("go 1.18\n", "go 1.18\n\ntoolchain go1.99.0\n"),
    );
    write(
        &ws.join("go.work"),
        "go 1.18\n\ntoolchain go1.99.0\n\nuse .\n",
    );

    assert_eq!(at.fetch("gopls"), (Fetched::Changed, true));
    assert_eq!(at.fetch("gopls"), (Fetched::Nothing, false));
    assert!(!mark.exists(), "a program of the project ran");
    let kept = std::fs::read_to_string(old.join("old.go")).expect("old");
    assert!(kept.contains(KEPT), "{kept}");
    let build = format!(
        "export GOENV=off GOTOOLCHAIN=local GOPROXY=off GOCACHE=\"$TMPDIR/c\" GOPATH='{0}' \
         GOMODCACHE='{0}/pkg/mod'; go list -deps .",
        home.join("go").display()
    );
    let (ok, text) = at.read(&build);
    assert!(ok && text.contains("example.test/new"), "{text}");

    // A module that no proxy has comes from git, which the step does not start.
    std::fs::remove_file(ws.join("go.work")).expect("work");
    write(
        &ws.join("go.mod"),
        "module example.test/small\n\ngo 1.18\n\nrequire example.invalid/x.git v1.0.0\n",
    );
    let path = at.vars.iter().find(|(name, _)| *name == "PATH");
    let path = PathBuf::from(&path.expect("path").1);
    let alone = go_alone(&proxy, &root.join("other")) + "GOPROXY=direct go mod download";
    let _ = sh(&ws, &[("PATH", &path)], &alone);
    assert!(mark.exists(), "the trap does not work");
    std::fs::remove_file(&mark).expect("mark");
    let (fetched, began) = at.fetch("gopls");
    assert!(
        matches!(fetched, Fetched::Missing(_)) && began,
        "{fetched:?}"
    );
    assert!(!mark.exists(), "git ran");
}
