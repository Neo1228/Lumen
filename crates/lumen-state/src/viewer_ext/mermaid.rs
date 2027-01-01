//! Mermaid fences of chat answers and Markdown, drawn by `lumen_documents` on the viewer worker.
//! A fence shows its code block until the drawing arrives, and keeps it when there is none.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use lumen_documents::{Diagram, Error, Palette};

use super::Request;
use crate::State;

/// Diagrams kept (oldest forgotten first).
const MAX_DIAGRAMS: usize = 48;

enum Entry {
    Pending,
    Drawn(Result<Arc<Diagram>, Error>),
}

#[derive(Default)]
pub(crate) struct MermaidUi {
    entries: HashMap<u64, Entry>,
    order: Vec<u64>,
    /// Bumped whenever a drawing arrives, so cached Markdown layouts rebuild.
    revision: u64,
}

fn key(source: &str, palette: Palette) -> u64 {
    let mut hasher = DefaultHasher::new();
    (source, palette).hash(&mut hasher);
    hasher.finish()
}

impl MermaidUi {
    pub(crate) fn known(&self, source: &str, palette: Palette) -> bool {
        matches!(
            self.entries.get(&key(source, palette)),
            Some(Entry::Drawn(_))
        )
    }

    pub(crate) fn mark_pending(&mut self, source: &str, palette: Palette) {
        self.insert(key(source, palette), Entry::Pending);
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
    }

    pub(crate) fn set(&mut self, source: &str, palette: Palette, drawn: Result<Diagram, Error>) {
        self.insert(key(source, palette), Entry::Drawn(drawn.map(Arc::new)));
        self.revision += 1;
    }
}

/// How one Mermaid fence should be drawn.
#[derive(Clone, Debug)]
pub enum MermaidBlockView {
    Ready(Arc<Diagram>),
    /// Drawing is queued or running; the code block shows meanwhile.
    Pending,
    /// The source cannot be drawn or is over a limit: the code block stays.
    Failed(Error),
}

impl State {
    /// How the Mermaid fence with `source` is drawn in `palette`; asks for the drawing when new.
    pub fn mermaid_block(&self, source: &str, palette: Palette) -> MermaidBlockView {
        match self
            .code
            .tools
            .ext
            .mermaid
            .entries
            .get(&key(source, palette))
        {
            Some(Entry::Drawn(Ok(diagram))) => MermaidBlockView::Ready(Arc::clone(diagram)),
            Some(Entry::Drawn(Err(error))) => MermaidBlockView::Failed(*error),
            Some(Entry::Pending) => MermaidBlockView::Pending,
            None => {
                self.code.tools.ext.want(Request::Mermaid {
                    source: source.to_owned(),
                    palette,
                });
                MermaidBlockView::Pending
            }
        }
    }

    /// Changes whenever a diagram finished, for cache keys of laid-out Markdown.
    pub fn mermaid_revision(&self) -> u64 {
        self.code.tools.ext.mermaid.revision
    }
}
