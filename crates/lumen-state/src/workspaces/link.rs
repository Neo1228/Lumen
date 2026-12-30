//! The new-workspace dialog's issue or pull request link: look it up on a worker and fill the
//! dialog from it. Parsing and the forge CLI calls live in `lumen_integrations::links`.

use lumen_core::jobs::Job;
use lumen_integrations::links::{LinkKind, LinkedItem, fetch_link, parse_selector};

use crate::State;

impl State {
    /// Start looking up the typed issue or pull request on a worker.
    pub fn new_workspace_lookup_link(&mut self) {
        let Some(root) = self.ws.nav.create.root().cloned() else {
            return;
        };
        if self.ws.nav.create.link_job.is_some() {
            return;
        }
        let raw = self.ws.nav.create.link.text().trim().to_owned();
        if raw.is_empty() {
            self.ws.nav.create.link_error = Some(lumen_i18n::tr(
                "korean.msg.enter_an_issue_or_pull_request_number_or",
            ));
            return;
        }
        // Reject a malformed selector before spawning a worker.
        if let Err(err) = parse_selector(&raw) {
            self.ws.nav.create.link_error = Some(lumen_i18n::error_text::localize(&err));
            return;
        }
        self.ws.nav.create.link_error = None;
        self.ws.nav.create.linked = None;
        self.ws.nav.create.branch = None;
        self.ws.nav.create.link_job = Some(Job::spawn(lumen_i18n::inherit(move || {
            fetch_link(&root, &raw)
        })));
    }

    /// Apply a linked forge item to the open dialog: name, branch, base and prompt.
    pub(crate) fn apply_linked_item(&mut self, item: LinkedItem) {
        let create = &mut self.ws.nav.create;
        let name_empty = create.name.text().trim().is_empty();
        if name_empty {
            create.name.set_text(&item.worktree_name());
            create.name.move_doc_end(false);
            create.branch = head_branch(&item);
        }
        if !item.base_ref.is_empty() {
            create.base.set_text(&item.base_ref);
            create.base.move_doc_end(false);
            create.base_touched = true;
        }
        if create.prompt.text().trim().is_empty() {
            create.prompt.set_text(&item.prompt_text());
            create.prompt.move_doc_end(false);
        }
        create.link_error = None;
        create.linked = Some(item);
        self.create_revalidate();
    }
}

/// The branch the CLI gives the new worktree without `--branch`.
#[must_use]
pub fn linked_branch_name(item: &LinkedItem) -> String {
    head_branch(item).unwrap_or_else(|| format!("wt/{}", item.worktree_name()))
}

/// The branch the item already has: a pull request's head when it is a valid ref. Anything else
/// is named by the Git settings.
fn head_branch(item: &LinkedItem) -> Option<String> {
    (item.kind == LinkKind::PullRequest
        && !item.head_ref.is_empty()
        && lumen_workspace::worktree::validate_branch_name(&item.head_ref).is_ok())
    .then(|| item.head_ref.clone())
}
