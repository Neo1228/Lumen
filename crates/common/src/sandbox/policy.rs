//! What one confined command may reach.

use std::path::{Path, PathBuf};

use super::resolved;

/// Credential folders and files below the home folder.
const HOME_SECRETS: &[&str] = &[
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".okta",
    ".config/gcloud",
    ".config/gh",
    ".config/git/credentials",
    ".docker/config.json",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".vault-token",
    ".terraformrc",
    ".terraform.d/credentials.tfrc.json",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".claude/.credentials.json",
    ".codex/auth.json",
    ".local/share/keyrings",
    "Library/Keychains",
];

/// Where browsers keep their cookies and passwords: Firefox, LibreWolf and Zen; Chrome, Chromium,
/// Brave, Edge, Vivaldi, Opera and Arc; Safari. On Linux also as packages of Snap and Flatpak.
const BROWSERS: &[&str] = &[
    ".mozilla",
    ".config/mozilla",
    ".librewolf",
    ".zen",
    ".config/google-chrome",
    ".config/google-chrome-beta",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    "snap/firefox",
    "snap/chromium",
    "snap/brave",
    "snap/opera",
    "snap/vivaldi",
    ".var/app/org.mozilla.firefox",
    ".var/app/io.gitlab.librewolf-community",
    ".var/app/app.zen_browser.zen",
    ".var/app/com.google.Chrome",
    ".var/app/org.chromium.Chromium",
    ".var/app/com.brave.Browser",
    ".var/app/com.microsoft.Edge",
    ".var/app/com.vivaldi.Vivaldi",
    ".var/app/com.opera.Opera",
    "Library/Cookies",
    "Library/Safari",
    "Library/Containers/com.apple.Safari",
    "Library/Application Support/Firefox",
    "Library/Application Support/LibreWolf",
    "Library/Application Support/zen",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Google/Chrome Beta",
    "Library/Application Support/Chromium",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Vivaldi",
    "Library/Application Support/com.operasoftware.Opera",
    "Library/Application Support/Arc",
];

/// Credential folders and files of Windows programs below the home folder.
#[cfg(windows)]
const WINDOWS_SECRETS: &[&str] = &[
    "AppData/Local/BraveSoftware/Brave-Browser/User Data",
    "AppData/Local/Chromium/User Data",
    "AppData/Local/Google/Chrome/User Data",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Local/Microsoft/Edge/User Data",
    "AppData/Local/Vivaldi/User Data",
    "AppData/Roaming/GitHub CLI",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Crypto",
    "AppData/Roaming/Microsoft/Protect",
    "AppData/Roaming/Mozilla/Firefox",
    "AppData/Roaming/Opera Software",
    "AppData/Roaming/gcloud",
    "AppData/Roaming/librewolf",
];

/// What git reads configuration or starts programs from, in a git directory. `commondir` names
/// another folder that git then takes `config` and `hooks` from; `modules` and `worktrees` hold
/// the same files for submodules and linked worktrees.
pub(super) const GIT_TRUSTED: [&str; 6] = [
    "commondir",
    "config",
    "config.worktree",
    "hooks",
    "modules",
    "worktrees",
];

/// What git keeps of a rebase, a patch series or a pick that stopped. An `exec` line in there
/// runs when somebody continues. Git takes the mere presence of one for an unfinished operation,
/// so nothing can stand in for one that is missing.
pub(super) const GIT_UNFINISHED: [&str; 3] = ["rebase-apply", "rebase-merge", "sequencer"];

/// Entries of a project folder whose content an editor, agent, shell, package manager or
/// toolchain runs by itself.
pub(super) const RUN_LATER: [&str; 28] = [
    ".agents",
    ".bazelrc",
    ".cargo",
    ".claude",
    ".codex",
    ".cursor",
    ".devcontainer",
    ".devcontainer.json",
    ".dir-locals.el",
    ".envrc",
    ".exrc",
    ".gemini",
    ".githooks",
    ".husky",
    ".idea",
    ".lumen",
    ".mcp.json",
    ".mise.toml",
    ".npmrc",
    ".nvim.lua",
    ".pnpmfile.cjs",
    ".tool-versions",
    ".vscode",
    ".yarnrc.yml",
    ".zed",
    "mise.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
];

/// Variables that move a credential file or folder away from its usual place.
const SECRET_VARS: [&str; 5] = [
    "AWS_SHARED_CREDENTIALS_FILE",
    "CLOUDSDK_CONFIG",
    "DOCKER_CONFIG",
    "GNUPGHOME",
    "KUBECONFIG",
];

/// What one confined command may reach. Every path is absolute with links resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The folder the command works in.
    pub workspace: PathBuf,
    /// Folders it may write besides the workspace.
    pub writable: Vec<PathBuf>,
    /// Folders and files it may neither read nor write.
    pub hidden: Vec<PathBuf>,
    /// Folders inside a hidden one that it may read.
    pub revealed: Vec<PathBuf>,
    /// Git directories of which everything that git takes configuration or programs from stays
    /// read-only (`GIT_TRUSTED`).
    pub git_dirs: Vec<PathBuf>,
    /// In a linked worktree: its own folder in the repository, which commits write to.
    pub git_worktree: Option<PathBuf>,
    /// Lumen's data folder, where the records of what is kept closed lie.
    pub(super) data_dir: PathBuf,
    /// Folders it may read and run but never write, whatever else is writable.
    pub locked: Vec<PathBuf>,
    /// Whether it may use the network.
    pub network: bool,
    /// Without network: the loopback port of the [`Proxy`](super::Proxy) it may still reach.
    /// For Seatbelt; bubblewrap gives the command a network of its own with the proxy in it.
    pub proxy: Option<u16>,
    /// Files and folders in the writable ones that the git configuration names: hooks, further
    /// configuration, programs. They stay read-only.
    pub(super) git_named: Vec<GitNamed>,
    /// The workspace and its git directories can only be read: what may be written in them is
    /// listed in `writable`. For programs that run for hours ([`Self::only_read_but`]).
    pub(super) read_only: bool,
    /// The folder the command starts in, inside the workspace.
    pub cwd: PathBuf,
    /// A writable folder kept for temporary files and local sockets (`TMPDIR`).
    pub tmpdir: PathBuf,
}

impl Policy {
    /// The policy for a command in `workspace` of a user whose home folder is `home`.
    /// `data_dir` holds Lumen's own keys and tokens and is hidden. `shared` are folders the
    /// caller hands the command (its scratch home, for one) and are writable.
    ///
    /// # Errors
    ///
    /// The workspace cannot be confined: it is missing, holds the home folder, or lies inside a
    /// credential folder.
    pub fn new(
        workspace: &Path,
        home: &Path,
        data_dir: &Path,
        shared: &[PathBuf],
        network: bool,
    ) -> Result<Self, String> {
        let workspace = crate::paths::canonicalize(workspace)
            .map_err(|err| super::refusal(&format!("cannot resolve the workspace: {err}")))?;
        let home = resolved(home);
        if home.starts_with(&workspace) {
            return Err(super::refusal(
                "the workspace holds your home folder, so limiting writes to it would limit \
                 nothing; open a project folder",
            ));
        }
        let hidden = hidden(&home, data_dir);
        if hidden.iter().any(|secret| workspace.starts_with(secret)) {
            return Err(super::refusal("the workspace is a credential folder"));
        }
        // Lumen starts what is in there outside any sandbox: a folder that holds it, or lies
        // in it, is not writable.
        let launcher = resolved(&crate::scratch::launcher_root(&home));
        let holds_launcher =
            |root: &Path| launcher.starts_with(root) || root.starts_with(&launcher);
        if holds_launcher(&workspace) || shared.iter().any(|dir| holds_launcher(&resolved(dir))) {
            return Err(super::refusal(
                "a writable folder holds the copy Lumen starts agents through",
            ));
        }
        let tmpdir = resolved(&super::private_folder(crate::scratch::Folder::Sandbox)?);
        let mut writable = Vec::new();
        let temp_roots = [std::env::temp_dir(), PathBuf::from("/tmp")];
        for root in temp_roots.iter().chain(shared) {
            let root = resolved(root);
            // A temporary folder set to the home folder or above must not open it.
            if root.is_dir()
                && !home.starts_with(&root)
                && !holds_launcher(&root)
                && !writable.contains(&root)
            {
                writable.push(root);
            }
        }
        writable.push(tmpdir.clone());
        let mut git_dirs = vec![workspace.join(".git")];
        let mut git_worktree = None;
        if let Some((common, own)) = linked_git_dir(&workspace, &home)
            && !holds_launcher(&common)
        {
            writable.push(common.clone());
            git_dirs.push(common);
            git_worktree = Some(own);
        }
        refuse_links(&git_dirs)?;
        // Bubblewrap gives the command another `/tmp`.
        let real_tmp =
            |root: &&PathBuf| cfg!(target_os = "macos") || root.as_path() != Path::new("/tmp");
        let roots: Vec<&Path> = std::iter::once(&workspace)
            .chain(writable.iter().filter(real_tmp))
            .map(PathBuf::as_path)
            .collect();
        let git_named = git_named(&workspace, &home, &roots, &git_dirs)?;
        Ok(Self {
            cwd: workspace.clone(),
            workspace,
            writable,
            hidden,
            revealed: Vec::new(),
            git_dirs,
            git_worktree,
            data_dir: data_dir.to_path_buf(),
            locked: vec![launcher],
            network,
            proxy: None,
            git_named,
            read_only: false,
            tmpdir,
        })
    }

    /// Start the command in `folder`, which lies in the workspace.
    ///
    /// # Errors
    ///
    /// The folder is missing or lies elsewhere.
    pub fn start_in(&mut self, folder: &Path) -> Result<(), String> {
        let folder = crate::paths::canonicalize(folder).map_err(|err| {
            super::refusal(&format!("cannot resolve the folder to start in: {err}"))
        })?;
        if !folder.starts_with(&self.workspace) {
            return Err(super::refusal(
                "the folder to start in is not in the workspace",
            ));
        }
        self.cwd = folder;
        Ok(())
    }

    /// Let the program only read the workspace and everything of git, and write `outputs`, which are
    /// there, and its temporary folder.
    ///
    /// A command of an agent ends after minutes. A language server and what it starts run as long
    /// as a file is open, and then neither way to keep a name closed lasts: a mount over
    /// `.git/config` goes when somebody replaces that file, and a stand-in for a missing one is in
    /// the person's way. With nothing to write there, nothing has to be kept closed.
    pub(super) fn only_read_but(&mut self, outputs: Vec<PathBuf>) {
        self.writable = outputs;
        self.writable.push(self.tmpdir.clone());
        self.git_named.clear();
        self.read_only = true;
    }

    /// The folders, and a few files, it may write.
    pub(super) fn open(&self) -> impl Iterator<Item = &PathBuf> {
        let workspace = (!self.read_only).then_some(&self.workspace);
        workspace.into_iter().chain(&self.writable)
    }

    /// Hide the folder `root` from the command, all but `own` inside it, which it may read.
    pub fn seal(&mut self, root: &Path, own: Option<&Path>) {
        self.hidden.push(resolved(root));
        self.revealed.extend(own.map(resolved));
    }
}

/// The credential paths to hide: the usual places, the ones environment variables name and
/// Lumen's data folder. A link is hidden together with its target.
fn hidden(home: &Path, data_dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = HOME_SECRETS
        .iter()
        .chain(BROWSERS)
        .map(|rel| home.join(rel))
        .collect();
    #[cfg(windows)]
    found.extend(WINDOWS_SECRETS.iter().map(|rel| home.join(rel)));
    for name in SECRET_VARS {
        if let Some(value) = crate::proc::login_env::var_os(name) {
            found.extend(
                std::env::split_paths(&value)
                    .filter(|path| path.is_absolute() && crate::host::allows(path)),
            );
        }
    }
    if let Some(cargo) = crate::proc::login_env::var_os("CARGO_HOME") {
        let cargo = PathBuf::from(cargo);
        if cargo.is_absolute() && crate::host::allows(&cargo) {
            found.extend(["credentials", "credentials.toml"].map(|name| cargo.join(name)));
        }
    }
    found.push(data_dir.to_path_buf());
    // The copies that judging plugins run from, those of other Lumen processes too: closed by
    // name, so that they stay closed where the data folder itself cannot be.
    found.push(data_dir.join(crate::scratch::PLUGIN_COPIES));
    found.push(data_dir.join(super::holds::RECORDS));
    found.push(crate::scratch::launcher_locks(home));
    let targets: Vec<PathBuf> = found.iter().map(|path| resolved(path)).collect();
    found.extend(targets);
    found.sort();
    found.dedup();
    // A variable may name the home folder itself, which would hide everything.
    found.retain(|path| !home.starts_with(path));
    found
}

/// A command writes in the workspace, so it can make `.git`, or what git reads or runs from a
/// git directory, a link to anywhere. Nothing is bound, made or protected through one.
fn refuse_links(git_dirs: &[PathBuf]) -> Result<(), String> {
    let entries = git_dirs.iter().flat_map(|dir| {
        GIT_TRUSTED
            .map(|name| dir.join(name))
            .into_iter()
            .chain([dir.clone()])
    });
    let links: Vec<PathBuf> = entries.filter(|path| path.is_symlink()).collect();
    // The git directory itself comes first in what is said: its entries are behind it.
    match links.iter().min_by_key(|path| path.as_os_str().len()) {
        None => Ok(()),
        Some(link) => Err(super::refusal(&format!(
            "`{}` is a symbolic link, which a command could point anywhere; put what it points \
             to in its place, or remove it",
            link.display()
        ))),
    }
}

/// Something the git configuration names, in a folder a command may write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GitNamed {
    pub(super) path: PathBuf,
    pub(super) folder: bool,
    /// The writable folder it lies in.
    pub(super) root: PathBuf,
}

/// What the git configuration in force in `workspace` names below `roots`.
fn git_named(
    workspace: &Path,
    home: &Path,
    roots: &[&Path],
    git_dirs: &[PathBuf],
) -> Result<Vec<GitNamed>, String> {
    let named = crate::proc::named_files(workspace, home).map_err(|at| {
        super::refusal(&format!(
            "git cannot read `{}`, so the hooks and files its configuration names cannot be kept \
             closed; repair or remove it",
            at.display()
        ))
    })?;
    let all = named
        .hooks
        .into_iter()
        .map(|path| (path, true))
        .chain(named.files.into_iter().map(|path| (path, false)))
        .chain(named.programs.into_iter().map(|path| (path, false)));
    let mut found: Vec<GitNamed> = Vec::new();
    for (path, folder) in all {
        let path = plain(&path);
        // The entries of the git directories have rules of their own.
        let own = |dir: &PathBuf| {
            GIT_TRUSTED
                .iter()
                .any(|name| path.starts_with(dir.join(name)))
        };
        if git_dirs.iter().any(own) {
            continue;
        }
        // As written and where it leads: a folder can have two names (`/tmp` on macOS).
        let real = resolved(&path);
        let Some(root) = roots
            .iter()
            .filter(|root| path.starts_with(root) || real.starts_with(root))
            .max_by_key(|root| root.as_os_str().len())
        else {
            continue;
        };
        if path.starts_with(root) && real != path {
            return Err(super::refusal(&format!(
                "git is set to use `{}`, which lies behind a symbolic link in a folder the \
                 command may write; name the place itself in the git configuration",
                path.display()
            )));
        }
        if real == **root || git_dirs.contains(&real) {
            return Err(super::refusal(&format!(
                "git is set to take its hooks from `{}`, the folder the command works in; set \
                 core.hooksPath to a folder of its own",
                real.display()
            )));
        }
        if !found.iter().any(|known| known.path == real) {
            found.push(GitNamed {
                path: real,
                folder,
                root: root.to_path_buf(),
            });
        }
    }
    Ok(found)
}

/// `path` without `.` and with `..` taken by name, as far as it can be.
fn plain(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The shared git directory of a linked worktree and the worktree's own folder in it, so that
/// commits work there. The `.git` file is in the workspace and a command could rewrite it, so it
/// is believed only when the named directory links back and sits in that repository's own
/// `worktrees` folder.
fn linked_git_dir(workspace: &Path, home: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot_git = workspace.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let named = text.strip_prefix("gitdir:")?.trim();
    let git_dir = crate::paths::canonicalize(workspace.join(named)).ok()?;
    // A worktree's git directory lies in its repository, never in the worktree: one in there
    // was written by whoever can write the workspace.
    if git_dir.starts_with(workspace) {
        return None;
    }
    let back = std::fs::read_to_string(git_dir.join("gitdir")).ok()?;
    if crate::paths::canonicalize(back.trim()).ok()? != dot_git {
        return None;
    }
    let common = std::fs::read_to_string(git_dir.join("commondir")).ok()?;
    let common = crate::paths::canonicalize(git_dir.join(common.trim())).ok()?;
    let owns =
        git_dir.parent()?.file_name()? == "worktrees" && git_dir.parent()?.parent()? == common;
    (owns && common.join("HEAD").is_file() && !home.starts_with(&common))
        .then_some((common, git_dir))
}
