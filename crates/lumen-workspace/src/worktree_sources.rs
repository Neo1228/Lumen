//! Worktrees other tools created: which tool a worktree belongs to, and which of those tools'
//! worktrees the workspace list shows. Built-in sources are Claude Code (`.claude/worktrees`) and
//! GSD (`.gsd-workspaces`) inside a repository; up to 32 custom roots can be added.

use std::path::{Component, Path, PathBuf};

/// Most custom roots.
pub const MAX_CUSTOM_SOURCES: usize = 32;
/// Longest custom root, in bytes.
const MAX_ROOT_BYTES: usize = 4096;

/// A built-in source: id, label and the folder (relative to the repository) it lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltInSource {
    pub id: &'static str,
    pub label: &'static str,
    pub folder: &'static str,
}

/// The built-in sources, in display order.
pub const BUILT_IN: [BuiltInSource; 2] = [
    BuiltInSource {
        id: "claude",
        label: "Claude Code",
        folder: ".claude/worktrees",
    },
    BuiltInSource {
        id: "gsd",
        label: "GSD",
        folder: ".gsd-workspaces",
    },
];

/// A user-added root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomSource {
    pub id: String,
    pub root: String,
    pub shown: bool,
}

/// Which worktrees show: per built-in source, per custom root and for everything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visibility {
    /// Built-in source ids that are shown.
    pub shown_built_in: Vec<String>,
    pub custom: Vec<CustomSource>,
    /// Worktrees outside every listed source and outside Lumen's own worktree folder.
    pub other_shown: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            shown_built_in: Vec::new(),
            custom: Vec::new(),
            other_shown: true,
        }
    }
}

/// Where a worktree came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The main checkout or a worktree Lumen manages (beside the repository or in its folder).
    Managed,
    BuiltIn(&'static str),
    Custom(String),
    Other,
}

/// Result of adding a custom root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    Added(String),
    Duplicate,
    Invalid,
    Limit,
}

fn normalized(path: &str) -> String {
    let mut text = path.trim().replace('\\', "/");
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    if cfg!(windows) || cfg!(target_os = "macos") {
        text = text.to_lowercase();
    }
    text
}

/// Whether `text` is an acceptable custom root: absolute, no NUL or control characters, no `..`,
/// at most 4096 bytes.
#[must_use]
pub fn valid_root(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ROOT_BYTES || trimmed.chars().any(char::is_control)
    {
        return false;
    }
    let path = Path::new(trimmed);
    path.is_absolute()
        && path.parent().is_some()
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

impl Visibility {
    /// Drop custom roots with a bad id or path, repeated roots and anything past the limit.
    pub fn sanitize(&mut self) {
        let mut seen: Vec<String> = Vec::new();
        self.custom.retain(|source| {
            if !valid_id(&source.id) || !valid_root(&source.root) {
                return false;
            }
            let key = normalized(&source.root);
            if seen.contains(&key) {
                return false;
            }
            seen.push(key);
            true
        });
        self.custom.truncate(MAX_CUSTOM_SOURCES);
        self.shown_built_in
            .retain(|id| BUILT_IN.iter().any(|source| source.id == id));
        self.shown_built_in.sort();
        self.shown_built_in.dedup();
    }

    #[must_use]
    pub fn built_in_shown(&self, id: &str) -> bool {
        self.shown_built_in.iter().any(|shown| shown == id)
    }

    /// Show or hide a built-in source.
    pub fn set_built_in(&mut self, id: &str, shown: bool) {
        self.shown_built_in.retain(|existing| existing != id);
        if shown && BUILT_IN.iter().any(|source| source.id == id) {
            self.shown_built_in.push(id.to_owned());
        }
    }

    /// Add a custom root (hidden until the user shows it). `id_seed` makes the id unique.
    pub fn add_custom(&mut self, root: &str, id_seed: u64) -> AddOutcome {
        if !valid_root(root) {
            return AddOutcome::Invalid;
        }
        if self.custom.len() >= MAX_CUSTOM_SOURCES {
            return AddOutcome::Limit;
        }
        let key = normalized(root);
        if self
            .custom
            .iter()
            .any(|source| normalized(&source.root) == key)
        {
            return AddOutcome::Duplicate;
        }
        let mut id = format!("src{id_seed:x}");
        while self.custom.iter().any(|source| source.id == id) {
            id.push('x');
        }
        self.custom.push(CustomSource {
            id: id.clone(),
            root: root.trim().to_owned(),
            shown: false,
        });
        AddOutcome::Added(id)
    }

    pub fn remove_custom(&mut self, id: &str) {
        self.custom.retain(|source| source.id != id);
    }

    pub fn set_custom(&mut self, id: &str, shown: bool) {
        if let Some(source) = self.custom.iter_mut().find(|source| source.id == id) {
            source.shown = shown;
        }
    }

    /// Where the worktree at `path` of the repository at `root` comes from. `managed_base` is
    /// Lumen's own worktree folder (when one is set); worktrees beside the repository
    /// (`<root>-<name>`) are managed too.
    #[must_use]
    pub fn origin(&self, root: &Path, path: &Path, managed_base: Option<&Path>) -> Origin {
        if path == root {
            return Origin::Managed;
        }
        for source in BUILT_IN {
            if path.starts_with(root.join(source.folder)) {
                return Origin::BuiltIn(source.id);
            }
        }
        for source in &self.custom {
            if starts_with_loose(path, Path::new(&source.root)) {
                return Origin::Custom(source.id.clone());
            }
        }
        if let Some(base) = managed_base
            && path.starts_with(base)
        {
            return Origin::Managed;
        }
        if let (Some(parent), Some(repo)) =
            (root.parent(), root.file_name().and_then(|n| n.to_str()))
            && path.parent() == Some(parent)
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&format!("{repo}-")))
        {
            return Origin::Managed;
        }
        Origin::Other
    }

    /// Whether a worktree of `origin` shows in the list.
    #[must_use]
    pub fn shows(&self, origin: &Origin) -> bool {
        match origin {
            Origin::Managed => true,
            Origin::BuiltIn(id) => self.built_in_shown(id),
            Origin::Custom(id) => self
                .custom
                .iter()
                .find(|source| source.id == *id)
                .is_some_and(|source| source.shown),
            Origin::Other => self.other_shown,
        }
    }
}

fn starts_with_loose(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
        || normalized(&path.to_string_lossy())
            .starts_with(&format!("{}/", normalized(&root.to_string_lossy())))
}

/// Label of the source `origin` names, for the hidden-worktrees list.
#[must_use]
pub fn origin_label(visibility: &Visibility, origin: &Origin) -> String {
    match origin {
        Origin::Managed => "Lumen".to_owned(),
        Origin::BuiltIn(id) => BUILT_IN
            .iter()
            .find(|source| source.id == *id)
            .map_or_else(|| (*id).to_owned(), |source| source.label.to_owned()),
        Origin::Custom(id) => visibility
            .custom
            .iter()
            .find(|source| source.id == *id)
            .map_or_else(String::new, |source| source.root.clone()),
        Origin::Other => "Other locations".to_owned(),
    }
}

/// The folder a built-in source lives in for the repository at `root`.
#[must_use]
pub fn built_in_folder(root: &Path, id: &str) -> Option<PathBuf> {
    BUILT_IN
        .iter()
        .find(|source| source.id == id)
        .map(|source| root.join(source.folder))
}

#[cfg(test)]
mod tests {
    use super::{AddOutcome, MAX_CUSTOM_SOURCES, Origin, Visibility, valid_root};
    use std::path::Path;

    #[test]
    fn built_in_folders_classify_their_worktrees() {
        let vis = Visibility::default();
        let root = Path::new("/work/app");
        assert_eq!(
            vis.origin(root, Path::new("/work/app/.claude/worktrees/a"), None),
            Origin::BuiltIn("claude")
        );
        assert_eq!(
            vis.origin(root, Path::new("/work/app/.gsd-workspaces/m1"), None),
            Origin::BuiltIn("gsd")
        );
        assert_eq!(vis.origin(root, root, None), Origin::Managed);
        assert_eq!(
            vis.origin(root, Path::new("/work/app-fix"), None),
            Origin::Managed
        );
        assert_eq!(
            vis.origin(root, Path::new("/elsewhere/app"), None),
            Origin::Other
        );
    }

    #[test]
    fn hidden_built_ins_are_filtered_until_shown() {
        let mut vis = Visibility::default();
        assert!(!vis.shows(&Origin::BuiltIn("claude")));
        vis.set_built_in("claude", true);
        assert!(vis.shows(&Origin::BuiltIn("claude")));
        vis.set_built_in("claude", false);
        assert!(!vis.shows(&Origin::BuiltIn("claude")));
        assert!(vis.shows(&Origin::Managed));
        assert!(vis.shows(&Origin::Other));
    }

    #[test]
    fn custom_roots_are_validated_and_deduplicated() {
        let mut vis = Visibility::default();
        assert_eq!(vis.add_custom("relative/path", 1), AddOutcome::Invalid);
        assert_eq!(vis.add_custom("/tmp/../etc", 1), AddOutcome::Invalid);
        assert_eq!(vis.add_custom("/", 1), AddOutcome::Invalid);
        let AddOutcome::Added(id) = vis.add_custom("/tmp/trees", 1) else {
            panic!("expected the root to be added");
        };
        assert_eq!(vis.add_custom("/tmp/trees/", 2), AddOutcome::Duplicate);
        let origin = vis.origin(Path::new("/w/app"), Path::new("/tmp/trees/a"), None);
        assert_eq!(origin, Origin::Custom(id.clone()));
        assert!(!vis.shows(&origin));
        vis.set_custom(&id, true);
        assert!(vis.shows(&origin));
        vis.remove_custom(&id);
        assert!(vis.custom.is_empty());
    }

    #[test]
    fn custom_roots_are_capped() {
        let mut vis = Visibility::default();
        for index in 0..MAX_CUSTOM_SOURCES {
            assert!(matches!(
                vis.add_custom(&format!("/tmp/r{index}"), index as u64),
                AddOutcome::Added(_)
            ));
        }
        assert_eq!(vis.add_custom("/tmp/extra", 99), AddOutcome::Limit);
        assert!(valid_root("/tmp/ok"));
    }

    #[test]
    fn sanitize_drops_bad_entries() {
        let mut vis = Visibility::default();
        vis.custom.push(super::CustomSource {
            id: "bad id".into(),
            root: "/tmp/a".into(),
            shown: true,
        });
        vis.shown_built_in = vec!["nope".into(), "gsd".into(), "gsd".into()];
        vis.sanitize();
        assert!(vis.custom.is_empty());
        assert_eq!(vis.shown_built_in, vec!["gsd".to_owned()]);
    }
}
