//! Full text behind chat controls whose drawn label may be shortened with an ellipsis: the model
//! name, staged image names, the queued prompt and the workspace footer.

use crate::view::prelude::*;

/// The complete label behind a hovered chat control key, or `None` when the key is not ours.
pub(in crate::view) fn label(state: &State, key: &str) -> Option<String> {
    match key {
        "ctrl.model" => state.has_connection().then(|| state.model_label()),
        "composer.queued" => state.chat_queued_preview(),
        "composer.footer.folder" => Some(state.cwd_display()),
        "composer.footer.branch" => state.workspace_branch(),
        _ => {
            if let Some(index) = key.strip_prefix("queue.row.") {
                let index = index.parse::<usize>().ok()?;
                return state
                    .chat_queue_cards()
                    .get(index)
                    .map(|card| card.full.clone());
            }
            if let Some(rest) = key.strip_prefix("approval.path.") {
                let (id, index) = rest.split_once('.')?;
                let id = id.parse::<u64>().ok()?;
                let index = index.parse::<usize>().ok()?;
                let item = state.pending_approvals().into_iter().find(|a| a.id == id)?;
                return item
                    .preview
                    .as_ref()?
                    .files
                    .get(index)
                    .map(|file| file.path.clone());
            }
            let index = key.strip_prefix("composer.image.")?.parse::<usize>().ok()?;
            state
                .pending_images()
                .get(index)
                .map(|image| image.name.clone())
        }
    }
}
