//! Values a paired phone types into a secret card. They travel from the server to the desktop
//! inside one process and never touch a file: the approvals queue other processes share is only
//! for yes and no.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use lumen_common::secrets::Secret;

struct Card {
    data_dir: PathBuf,
    id: u64,
    value: Option<Secret>,
}

static CARDS: Mutex<Vec<Card>> = Mutex::new(Vec::new());

fn cards() -> MutexGuard<'static, Vec<Card>> {
    CARDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The secret cards this process waits on for `data_dir`, replacing what it offered before.
/// A value sent for a card that is gone is dropped here.
pub fn offer_secrets(data_dir: &Path, ids: &[u64]) {
    let mut cards = cards();
    cards.retain(|card| card.data_dir != data_dir || ids.contains(&card.id));
    for id in ids {
        if !cards
            .iter()
            .any(|card| card.data_dir == data_dir && card.id == *id)
        {
            cards.push(Card {
                data_dir: data_dir.to_path_buf(),
                id: *id,
                value: None,
            });
        }
    }
}

/// The values phones sent since the last call, each once.
pub fn take_secrets(data_dir: &Path) -> Vec<(u64, Secret)> {
    cards()
        .iter_mut()
        .filter(|card| card.data_dir == data_dir)
        .filter_map(|card| card.value.take().map(|value| (card.id, value)))
        .collect()
}

/// Hand a phone's value to card `id`; false when this process does not wait for it.
pub(crate) fn submit_secret(data_dir: &Path, id: u64, value: Secret) -> bool {
    cards()
        .iter_mut()
        .find(|card| card.data_dir == data_dir && card.id == id)
        .map(|card| card.value = Some(value))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reaches_only_the_card_that_is_waiting_and_only_once() {
        let dir = Path::new("/inbox-test/a");
        assert!(!submit_secret(dir, 1, Secret::new("early")));
        offer_secrets(dir, &[1, 2]);
        assert!(!submit_secret(
            Path::new("/inbox-test/b"),
            1,
            Secret::new("x")
        ));
        assert!(submit_secret(dir, 1, Secret::new("value")));
        let taken = take_secrets(dir);
        assert_eq!(taken.len(), 1);
        assert!(taken[0].0 == 1 && taken[0].1 == "value");
        assert!(take_secrets(dir).is_empty());
        assert!(submit_secret(dir, 2, Secret::new("late")));
        offer_secrets(dir, &[]);
        assert!(!submit_secret(dir, 2, Secret::new("gone")));
        assert!(take_secrets(dir).is_empty());
    }
}
