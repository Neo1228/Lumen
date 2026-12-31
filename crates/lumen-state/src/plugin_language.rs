//! Language packs contributed by plugins: JSON files mapping catalog message ids to translated
//! templates. Packs overlay the built-in catalog for the language they name (`ko`, `ko-KR` and
//! `ko-Kore` all overlay Korean); a message the pack does not translate keeps the built-in text, and
//! an id that is not in the catalog is dropped, and so is a pack for a language Lumen cannot
//! select. Chinese packs follow their script or region (`zh-Hant`, `zh-TW`: Traditional).

use std::collections::BTreeMap;
use std::path::Path;

use lumen_i18n::PackOverlay;
use lumen_workspace::plugins::Plugin;
use lumen_workspace::plugins::v2::registry::entries;

const MAX_PACK_BYTES: u64 = 256 * 1024;
const MAX_MESSAGES: usize = 4096;
const MAX_TEMPLATE_CHARS: usize = 2048;

/// Replace the overlay with the packs of the active plugins in `plugins`.
pub(crate) fn reload(plugins: &[Plugin]) {
    let mut overlay = PackOverlay::new();
    for entry in entries(plugins, |c| c.language_packs.as_slice()) {
        let path = entry.plugin.path(&entry.item.path);
        let Some(messages) = read_pack(&path) else {
            continue;
        };
        let Some(code) = overlay_code(&entry.item.locale) else {
            continue;
        };
        let language = overlay.entry(code.to_owned()).or_default();
        for (id, template) in messages {
            // Earlier plugins win a clash, so the order of the plugin list decides, not luck.
            language.entry(id).or_insert(template);
        }
    }
    lumen_i18n::set_packs(overlay);
}

/// The language a pack of `locale` overlays: the script and region decide between the Chinese
/// ones. `None` for a language Lumen cannot select.
fn overlay_code(locale: &str) -> Option<&'static str> {
    lumen_i18n::Language::from_tag(locale).map(lumen_i18n::Language::code)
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
            .filter(|(id, _)| lumen_i18n::has_message(id))
            .filter_map(|(id, text)| Some((id.clone(), text.as_str()?.to_owned())))
            .filter(|(_, text)| !text.is_empty() && text.chars().count() <= MAX_TEMPLATE_CHARS)
            .take(MAX_MESSAGES)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_traditional_chinese_pack_overlays_traditional_chinese_only() {
        for (locale, code) in [
            ("zh-Hant", Some("zh-Hant")),
            ("zh_TW", Some("zh-Hant")),
            ("zh-CN", Some("zh")),
            ("ko-Kore", Some("ko")),
            ("xx", None),
        ] {
            assert_eq!(super::overlay_code(locale), code, "{locale}");
        }
    }
}
