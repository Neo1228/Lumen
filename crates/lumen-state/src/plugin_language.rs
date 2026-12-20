//! Language packs contributed by plugins: JSON files mapping catalog message ids to translated
//! templates. Packs overlay the built-in catalog for the language they name (`ko`, `ko-KR` and
//! `ko-Kore` all overlay Korean); a message the pack does not translate keeps the built-in text, and
//! an id that is not in the catalog is dropped. A pack for a language Lumen cannot select yet is
//! stored but never used.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::RwLock;

use lumen_workspace::plugins::Plugin;
use lumen_workspace::plugins::v2::registry::entries;

const MAX_PACK_BYTES: u64 = 256 * 1024;
const MAX_MESSAGES: usize = 4096;
const MAX_TEMPLATE_CHARS: usize = 2048;

type Overlay = BTreeMap<String, BTreeMap<String, String>>;

static OVERLAY: RwLock<Overlay> = RwLock::new(BTreeMap::new());

/// The plugin's translation of `id` in language `code` (`ko`), if an active pack has one.
pub(crate) fn lookup(code: &str, id: &str) -> Option<String> {
    OVERLAY.read().ok()?.get(code)?.get(id).cloned()
}

/// Replace the overlay with the packs of the active plugins in `plugins`.
pub(crate) fn reload(plugins: &[Plugin]) {
    let mut overlay: Overlay = BTreeMap::new();
    for entry in entries(plugins, |c| c.language_packs.as_slice()) {
        let path = entry.plugin.path(&entry.item.path);
        let Some(messages) = read_pack(&path) else {
            continue;
        };
        let code = entry
            .item
            .locale
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let language = overlay.entry(code).or_default();
        for (id, template) in messages {
            // Earlier plugins win a clash, so the order of the plugin list decides, not luck.
            language.entry(id).or_insert(template);
        }
    }
    if let Ok(mut slot) = OVERLAY.write() {
        *slot = overlay;
    }
}

fn read_pack(path: &Path) -> Option<BTreeMap<String, String>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PACK_BYTES {
        return None;
    }
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let object = value.as_object()?;
    Some(
        object
            .iter()
            .filter(|(id, _)| crate::i18n::has_message(id))
            .filter_map(|(id, text)| Some((id.clone(), text.as_str()?.to_owned())))
            .filter(|(_, text)| !text.is_empty() && text.chars().count() <= MAX_TEMPLATE_CHARS)
            .take(MAX_MESSAGES)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_is_empty_until_a_pack_is_loaded() {
        assert_eq!(lookup("zz", "settings.add_plugin"), None);
    }
}
