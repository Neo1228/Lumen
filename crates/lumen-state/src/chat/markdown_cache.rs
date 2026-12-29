use super::*;

pub(crate) type MarkdownCache = RefCell<MarkdownEntries>;

/// Entries the markdown cache keeps; past this it is emptied.
pub(super) const MARKDOWN_CACHE_ENTRIES: usize = 512;

/// Source text the markdown cache keeps (a streaming reply caches one longer text per frame, so a
/// count alone would let a long reply pin hundreds of near-identical copies).
pub(crate) const MARKDOWN_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The source text and its parsed blocks.
pub(super) type CachedMarkdown = (String, Arc<Vec<Block>>);

/// A text at least this long is parsed from its last settled block on when it grows.
pub(super) const MARKDOWN_STREAM_BYTES: usize = 4 * 1024;

/// Growing texts followed at once.
pub(super) const MARKDOWN_STREAMS: usize = 4;

/// The settled head of a long text and its blocks: whatever is appended cannot change them.
#[derive(Default)]
pub(super) struct MarkdownStream {
    pub(super) head: String,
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
    pub(super) fn get(&self, key: &(u64, usize), text: &str) -> Option<Arc<Vec<Block>>> {
        self.map
            .get(key)
            .filter(|(cached, _)| cached == text)
            .map(|(_, blocks)| Arc::clone(blocks))
    }

    pub(super) fn insert(&mut self, key: (u64, usize), text: &str, blocks: Arc<Vec<Block>>) {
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

    /// [`parse_blocks`] that reads a grown text only from the last settled block of the one it
    /// grew from, so a streamed reply costs what it gained.
    pub(super) fn parse(&mut self, text: &str) -> Vec<Block> {
        if text.len() < MARKDOWN_STREAM_BYTES {
            return parse_blocks(text);
        }
        let known = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, stream)| text.starts_with(&stream.head))
            .max_by_key(|(_, stream)| stream.head.len())
            .map(|(at, _)| at);
        let mut stream = known.map_or_else(MarkdownStream::default, |at| self.streams.remove(at));
        let settled = stream.head.len();
        let more = settled_bytes(&text[settled..]);
        if more > 0 {
            let piece = &text[settled..settled + more];
            stream.blocks.extend(parse_blocks(piece));
            stream.head.push_str(piece);
        }
        let mut blocks = stream.blocks.clone();
        blocks.extend(parse_blocks(&text[stream.head.len()..]));
        if !stream.head.is_empty() {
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

/// How much of `text` (which starts outside any fence) holds only finished blocks: up to the
/// last complete blank line outside a fence. Every construct of [`parse_blocks`] ends there.
pub(super) fn settled_bytes(text: &str) -> usize {
    let (mut fenced, mut at, mut settled) = (false, 0, 0);
    for line in text.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        at += line.len();
        if fenced {
            fenced = !line.trim_start().starts_with("```");
        } else if line.starts_with("```") {
            // A table would take such a line as a row instead: stop before guessing.
            if line.contains('|') {
                break;
            }
            fenced = true;
        } else if line.trim().is_empty() {
            settled = at;
        }
    }
    settled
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
