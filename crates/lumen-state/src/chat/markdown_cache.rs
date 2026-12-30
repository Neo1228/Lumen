use super::*;

pub(crate) type MarkdownCache = RefCell<MarkdownEntries>;

/// Entries the markdown cache keeps; past this it is emptied.
pub(super) const MARKDOWN_CACHE_ENTRIES: usize = 512;

/// Source text the markdown cache keeps (a streaming reply caches one longer text per frame, so a
/// count alone would let a long reply pin hundreds of near-identical copies).
pub(crate) const MARKDOWN_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The source text and its parsed blocks.
pub(super) type CachedMarkdown = (String, Arc<[Block]>);

/// A text at least this long is parsed from its first open block on when it grows.
pub(super) const MARKDOWN_STREAM_BYTES: usize = 4 * 1024;

/// Growing texts followed at once.
pub(super) const MARKDOWN_STREAMS: usize = 4;

/// A long text seen so far and the blocks of its closed head: appending cannot change them.
#[derive(Default)]
pub(super) struct MarkdownStream {
    /// The complete lines of the text when it was last read.
    pub(super) seen: String,
    /// Bytes of `seen` that `blocks` holds.
    pub(super) closed: usize,
    pub(super) blocks: Vec<Block>,
}

/// Parsed markdown by content hash, with the bytes of source text it holds.
#[derive(Default)]
pub(crate) struct MarkdownEntries {
    pub(super) map: HashMap<(u64, usize), CachedMarkdown>,
    pub(super) bytes: usize,
    pub(super) streams: Vec<MarkdownStream>,
}

impl MarkdownEntries {
    pub(super) fn get(&self, key: &(u64, usize), text: &str) -> Option<Arc<[Block]>> {
        self.map
            .get(key)
            .filter(|(cached, _)| cached == text)
            .map(|(_, blocks)| Arc::clone(blocks))
    }

    pub(super) fn insert(&mut self, key: (u64, usize), text: &str, blocks: Arc<[Block]>) {
        if self.map.len() >= MARKDOWN_CACHE_ENTRIES
            || self.bytes.saturating_add(text.len()) > MARKDOWN_CACHE_BYTES
        {
            self.map.clear();
            self.bytes = 0;
        }
        if let Some((old, _)) = self.map.insert(key, (text.to_owned(), blocks)) {
            self.bytes = self.bytes.saturating_sub(old.len());
        }
        self.bytes = self.bytes.saturating_add(text.len());
    }

    /// [`parse_blocks`] that reads a grown text only from the first block the parser may still
    /// change ([`closed_bytes`]). A delta costs three reads at most of that open block and what it
    /// gained, however long the reply is; a single unclosed fence or list is the open block.
    pub(super) fn parse(&mut self, text: &str) -> Vec<Block> {
        if text.len() < MARKDOWN_STREAM_BYTES {
            return parse_blocks(text);
        }
        let known = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, stream)| text.starts_with(&stream.seen))
            .max_by_key(|(_, stream)| stream.seen.len())
            .map(|(at, _)| at);
        let mut stream = known.map_or_else(MarkdownStream::default, |at| self.streams.remove(at));
        let more = closed_bytes(&text[stream.closed..]);
        if more > 0 {
            let piece = &text[stream.closed..stream.closed + more];
            stream.blocks.extend(parse_blocks(piece));
            stream.closed += more;
        }
        let mut blocks = stream.blocks.clone();
        blocks.extend(parse_blocks(&text[stream.closed..]));
        if stream.closed > 0 {
            // What closed the blocks: only a text that begins the same way shares them.
            let complete = text.rfind('\n').map_or(0, |at| at + 1);
            let kept = stream.seen.len();
            stream.seen.push_str(&text[kept..complete]);
            if self.streams.len() >= MARKDOWN_STREAMS {
                self.streams.remove(0);
            }
            self.streams.push(stream);
        }
        blocks
    }

    /// Bytes of source text currently cached.
    #[cfg(test)]
    pub(crate) fn cached_bytes(&self) -> usize {
        self.bytes
    }
}

/// The cache's hash of a text, a word at a time (entries compare the text itself).
pub(super) fn text_key(text: &str) -> (u64, usize) {
    let (words, rest) = text.as_bytes().as_chunks::<8>();
    let step =
        |hash: u64, word: u64| (hash.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    let hash = words.iter().fold(1469598103934665603, |hash, word| {
        step(hash, u64::from_le_bytes(*word))
    });
    let mut tail = [0u8; 8];
    for (to, from) in tail.iter_mut().zip(rest) {
        *to = *from;
    }
    (step(hash, u64::from_le_bytes(tail)), text.len())
}
