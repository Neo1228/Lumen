//! The templates active plugin language packs contribute; the host loads the files.

use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

/// Language code (`ko`) to message id to template.
pub type PackOverlay = BTreeMap<String, BTreeMap<String, String>>;

static OVERLAY: RwLock<PackOverlay> = RwLock::new(BTreeMap::new());

/// The plugin's translation of `id` in language `code` (`ko`), if an active pack has one.
pub(crate) fn lookup(code: &str, id: &str) -> Option<String> {
    let overlay = OVERLAY.read().unwrap_or_else(PoisonError::into_inner);
    overlay.get(code)?.get(id).cloned()
}

/// Replace the overlay with `packs`.
pub fn set_packs(packs: PackOverlay) {
    *OVERLAY.write().unwrap_or_else(PoisonError::into_inner) = packs;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_is_empty_until_a_pack_is_loaded() {
        assert_eq!(lookup("zz", "settings.add_plugin"), None);
    }
}
