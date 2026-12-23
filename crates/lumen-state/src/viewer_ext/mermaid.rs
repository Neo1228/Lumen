//! Mermaid fences of the Markdown preview rendered through `mmdc`, with the code block kept as
//! the fallback when the tool is missing or fails.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_editor::mermaid::{render_png, source_hash};

use super::Request;
use crate::State;

/// Diagrams kept (oldest forgotten first).
const MAX_DIAGRAMS: usize = 24;

enum Entry {
    Pending,
    Ready(Arc<Vec<u8>>),
    /// `mmdc` is not installed.
    Missing,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct MermaidUi {
    entries: HashMap<u64, Entry>,
    order: Vec<u64>,
    sequence: u64,
    /// Bumped whenever an entry changes, so cached Markdown layouts rebuild.
    revision: u64,
}

impl MermaidUi {
    pub(crate) fn known(&self, source: &str) -> bool {
        matches!(
            self.entries.get(&source_hash(source)),
            Some(Entry::Ready(_) | Entry::Missing | Entry::Failed(_))
        )
    }

    pub(crate) fn mark_pending(&mut self, source: &str) {
        self.insert(source_hash(source), Entry::Pending);
    }

    pub(crate) fn next_sequence(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn insert(&mut self, key: u64, entry: Entry) {
        if !self.entries.contains_key(&key) {
            self.order.push(key);
            while self.order.len() > MAX_DIAGRAMS {
                let old = self.order.remove(0);
                self.entries.remove(&old);
            }
        }
        self.entries.insert(key, entry);
        self.revision += 1;
    }

    pub(crate) fn set(&mut self, source: &str, result: Result<Option<Vec<u8>>, String>) {
        let entry = match result {
            Ok(Some(png)) => Entry::Ready(Arc::new(png)),
            Ok(None) => Entry::Missing,
            Err(err) => Entry::Failed(crate::error_text::localize(&err)),
        };
        self.insert(source_hash(source), entry);
    }
}

pub(crate) fn render(
    source: &str,
    dirs: &[PathBuf],
    work_dir: &Path,
    sequence: u64,
) -> Result<Option<Vec<u8>>, String> {
    std::fs::create_dir_all(work_dir).map_err(|err| format!("mermaid work dir: {err}"))?;
    render_png(source, dirs, work_dir, sequence)
}

/// How one Mermaid fence should be drawn.
#[derive(Clone, Debug)]
pub enum MermaidBlockView {
    /// Rendered PNG.
    Ready(Arc<Vec<u8>>),
    /// Rendering is queued or running; the code block shows meanwhile.
    Pending,
    /// `mmdc` is not installed: the code block stays.
    Unavailable,
    /// `mmdc` failed with this message: the code block stays.
    Failed(String),
}

impl State {
    /// How the Mermaid fence with `source` is drawn; asks for a render when it is new.
    pub fn mermaid_block(&self, source: &str) -> MermaidBlockView {
        let ui = &self.tools.ext.mermaid;
        match ui.entries.get(&source_hash(source)) {
            Some(Entry::Ready(png)) => MermaidBlockView::Ready(Arc::clone(png)),
            Some(Entry::Missing) => MermaidBlockView::Unavailable,
            Some(Entry::Failed(err)) => MermaidBlockView::Failed(err.clone()),
            Some(Entry::Pending) => MermaidBlockView::Pending,
            None => {
                self.tools.ext.want(Request::Mermaid {
                    source: source.to_owned(),
                });
                MermaidBlockView::Pending
            }
        }
    }

    /// Changes whenever a diagram finished, for cache keys of laid-out Markdown.
    pub fn mermaid_revision(&self) -> u64 {
        self.tools.ext.mermaid.revision
    }
}
