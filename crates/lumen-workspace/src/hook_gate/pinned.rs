//! The scripts a gate command ran, so a rewritten script is not believed.

use std::path::{Path, PathBuf};

use crate::command_binding::{Binding, bind_with};
use lumen_common::guarded;

/// The content of the scripts of one command, so a rewritten script is not believed.
#[derive(Clone, Debug)]
pub(super) struct Pinned {
    binding: Binding,
    /// Per script, how often Lumen or the user's approval had written it.
    generations: Vec<(PathBuf, u64)>,
}

impl Pinned {
    pub(super) fn of(workspace: &Path, command: &str) -> Option<Self> {
        let binding = bind_with(workspace, command, &[])?;
        let generations = binding
            .files
            .iter()
            .map(|file| {
                let path = workspace.join(&file.path);
                let generation = guarded::generation(&path);
                (path, generation)
            })
            .collect();
        Some(Self {
            binding,
            generations,
        })
    }

    /// The script that changed behind Lumen's back since the gates were read.
    pub(super) fn changed(&self, workspace: &Path, command: &str) -> Option<String> {
        let now = bind_with(workspace, command, &[]).unwrap_or_default();
        self.binding
            .files
            .iter()
            .find(|file| {
                let path = workspace.join(&file.path);
                !now.files.contains(file)
                    && self.generations.iter().any(|(known, generation)| {
                        *known == path
                            && (guarded::generation(known) == *generation
                                || !guarded::is_own(known))
                    })
            })
            .map(|file| file.path.clone())
    }
}
