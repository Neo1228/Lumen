//! Mermaid fences of the Markdown preview rendered through `mmdc`, with the code block kept as
//! the fallback when the tool is missing or fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_editor::mermaid::{Network, loads_remote, render_png, source_hash};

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
    /// Diagrams the user asked to draw with their remote content.
    remote: HashSet<u64>,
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

    /// What the renderer may reach for `source`.
    pub(crate) fn network(&self, source: &str) -> Network {
        if self.remote.contains(&source_hash(source)) {
            Network::Allowed
        } else {
            Network::Offline
        }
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
            Err(err) => Entry::Failed(lumen_i18n::error_text::localize(&err)),
        };
        self.insert(source_hash(source), entry);
    }
}

pub(crate) fn render(
    source: &str,
    dirs: &[PathBuf],
    work_dir: &Path,
    sequence: u64,
    network: Network,
) -> Result<Option<Vec<u8>>, String> {
    std::fs::create_dir_all(work_dir).map_err(|err| format!("mermaid work dir: {err}"))?;
    render_png(source, dirs, work_dir, sequence, network)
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
        let ui = &self.code.tools.ext.mermaid;
        match ui.entries.get(&source_hash(source)) {
            Some(Entry::Ready(png)) => MermaidBlockView::Ready(Arc::clone(png)),
            Some(Entry::Missing) => MermaidBlockView::Unavailable,
            Some(Entry::Failed(err)) => MermaidBlockView::Failed(err.clone()),
            Some(Entry::Pending) => MermaidBlockView::Pending,
            None => {
                self.code.tools.ext.want(Request::Mermaid {
                    source: source.to_owned(),
                });
                MermaidBlockView::Pending
            }
        }
    }

    /// Whether the diagram names remote content that was left out of the drawing.
    pub fn mermaid_remote_blocked(&self, source: &str) -> bool {
        self.code.tools.ext.mermaid.network(source) == Network::Offline && loads_remote(source)
    }

    /// Draw this diagram again with its remote content, because the user asked for it.
    pub fn load_mermaid_remote(&mut self, source: &str) {
        let ui = &mut self.code.tools.ext.mermaid;
        let key = source_hash(source);
        ui.remote.insert(key);
        ui.entries.remove(&key);
        ui.order.retain(|known| *known != key);
        ui.revision += 1;
    }

    /// Changes whenever a diagram finished, for cache keys of laid-out Markdown.
    pub fn mermaid_revision(&self) -> u64 {
        self.code.tools.ext.mermaid.revision
    }
}
