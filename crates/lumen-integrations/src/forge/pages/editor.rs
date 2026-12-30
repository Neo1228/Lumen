//! The open editor of a pull/merge request or issue page, and what else the page has pending.

use lumen_core::textfield::{Lines, TextField};

use crate::forge::{PrDetail, PrEdit, diff_names, parse_names, parse_people};

/// Longest title, in graphemes.
const TITLE_LIMIT: usize = 256;
/// Longest description, in graphemes.
const BODY_LIMIT: usize = 20_000;
/// Longest label/assignee/reviewer list, in graphemes.
const LIST_LIMIT: usize = 600;
/// Which part of the page the editor changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrEditScope {
    /// Title and description.
    Description,
    Labels,
    Assignees,
    Reviewers,
}

/// The field of the editor that takes typed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrEditField {
    Title,
    Body,
    /// The one comma-separated list of a Labels, Assignees or Reviewers editor.
    List,
}

/// An open editor on the page.
#[derive(Clone, Debug)]
pub struct PrEditor {
    pub scope: PrEditScope,
    pub focus: PrEditField,
    pub title: TextField,
    pub body: TextField,
    pub list: TextField,
}

/// Requested reviewers of `detail` (those who already reviewed cannot be un-requested).
fn requested_reviewers(detail: &PrDetail) -> Vec<String> {
    detail
        .reviewers
        .iter()
        .filter(|reviewer| reviewer.state == "REQUESTED")
        .map(|reviewer| reviewer.name.clone())
        .collect()
}

fn single(text: &str, limit: usize) -> TextField {
    let mut field = TextField::with_text(Lines::Single, text).with_limit(limit);
    field.move_doc_end(false);
    field
}

impl PrEditor {
    /// An editor of `scope` filled from what the page shows now.
    pub fn new(scope: PrEditScope, detail: &PrDetail) -> Self {
        let list = match scope {
            PrEditScope::Description => String::new(),
            PrEditScope::Labels => detail.labels.join(", "),
            PrEditScope::Assignees => detail.assignees.join(", "),
            PrEditScope::Reviewers => requested_reviewers(detail).join(", "),
        };
        let mut body = TextField::with_text(Lines::Multi, &detail.body.replace("\r\n", "\n"))
            .with_limit(BODY_LIMIT);
        body.move_doc_end(false);
        Self {
            scope,
            focus: if scope == PrEditScope::Description {
                PrEditField::Title
            } else {
                PrEditField::List
            },
            title: single(&detail.pr.title, TITLE_LIMIT),
            body,
            list: single(&list, LIST_LIMIT),
        }
    }

    pub fn focused_mut(&mut self) -> &mut TextField {
        match self.focus {
            PrEditField::Title => &mut self.title,
            PrEditField::Body => &mut self.body,
            PrEditField::List => &mut self.list,
        }
    }

    /// The field that takes typed text.
    pub fn focused(&self) -> &TextField {
        match self.focus {
            PrEditField::Title => &self.title,
            PrEditField::Body => &self.body,
            PrEditField::List => &self.list,
        }
    }

    /// The next field to type in (`back` goes the other way).
    pub fn cycle(&mut self, back: bool) {
        if self.scope == PrEditScope::Description {
            self.focus = match (self.focus, back) {
                (PrEditField::Title, _) => PrEditField::Body,
                _ => PrEditField::Title,
            };
        }
    }

    /// What saving changes on `detail`, or the message id that says why nothing can be saved.
    pub fn changes(&self, detail: &PrDetail) -> Result<PrEdit, &'static str> {
        let mut edit = PrEdit::default();
        match self.scope {
            PrEditScope::Description => {
                let title = self.title.text().trim();
                if title.is_empty() {
                    return Err("git.forge.pr.edit.title_required");
                }
                if title != detail.pr.title.trim() {
                    edit.title = Some(title.to_owned());
                }
                let body = self.body.text().replace("\r\n", "\n");
                let old = detail.body.replace("\r\n", "\n");
                if body.trim_end() != old.trim_end() {
                    edit.body = Some(body.trim_end().to_owned());
                }
            }
            PrEditScope::Labels => {
                let wanted = parse_names(self.list.text());
                (edit.add_labels, edit.remove_labels) = diff_names(&detail.labels, &wanted);
            }
            PrEditScope::Assignees => {
                let wanted = parse_people(self.list.text());
                (edit.add_assignees, edit.remove_assignees) =
                    diff_names(&detail.assignees, &wanted);
            }
            PrEditScope::Reviewers => {
                let wanted = parse_people(self.list.text());
                (edit.add_reviewers, edit.remove_reviewers) =
                    diff_names(&requested_reviewers(detail), &wanted);
            }
        }
        if edit.is_empty() {
            Err("git.forge.pr.edit.nothing")
        } else {
            Ok(edit)
        }
    }
}

/// What a reaction goes to on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReactSpot {
    /// The description of the request or issue.
    Body,
    /// Conversation comment `n` (its index in the detail).
    Comment(usize),
    /// A comment inside a review thread, by the comment's own id.
    Thread(String),
}

/// An agent turn that drafts the title and description.
#[derive(Clone, Debug)]
pub struct AiPrPending {
    pub session: String,
    pub message: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{PrStatus, Reviewer};

    fn detail() -> PrDetail {
        PrDetail {
            pr: PrStatus {
                number: 4,
                title: "Old title".to_owned(),
                url: "https://github.com/o/r/pull/4".to_owned(),
                ..PrStatus::default()
            },
            body: "old body\r\nline".to_owned(),
            labels: vec!["bug".to_owned()],
            assignees: vec!["ana".to_owned()],
            reviewers: vec![
                Reviewer {
                    name: "bo".to_owned(),
                    state: "REQUESTED".to_owned(),
                },
                Reviewer {
                    name: "cy".to_owned(),
                    state: "APPROVED".to_owned(),
                },
            ],
            ..PrDetail::default()
        }
    }

    #[test]
    fn untouched_editor_has_nothing_to_save() {
        let detail = detail();
        for scope in [
            PrEditScope::Description,
            PrEditScope::Labels,
            PrEditScope::Assignees,
            PrEditScope::Reviewers,
        ] {
            let editor = PrEditor::new(scope, &detail);
            assert_eq!(
                editor.changes(&detail),
                Err("git.forge.pr.edit.nothing"),
                "{scope:?}"
            );
        }
    }

    #[test]
    fn description_editor_sends_only_what_changed() {
        let detail = detail();
        let mut editor = PrEditor::new(PrEditScope::Description, &detail);
        editor.title.set_text("New title");
        let edit = editor.changes(&detail).unwrap_or_default();
        assert_eq!(edit.title.as_deref(), Some("New title"));
        assert_eq!(edit.body, None);
        editor.body.set_text("fresh\nbody  \n");
        let edit = editor.changes(&detail).unwrap_or_default();
        assert_eq!(edit.body.as_deref(), Some("fresh\nbody"));
        editor.title.set_text("   ");
        assert_eq!(
            editor.changes(&detail),
            Err("git.forge.pr.edit.title_required")
        );
    }

    #[test]
    fn list_editors_diff_against_the_page() {
        let detail = detail();
        let mut labels = PrEditor::new(PrEditScope::Labels, &detail);
        labels.list.set_text("bug, docs, good first issue");
        let edit = labels.changes(&detail).unwrap_or_default();
        assert_eq!(edit.add_labels, vec!["docs", "good first issue"]);
        assert!(edit.remove_labels.is_empty());
        let mut people = PrEditor::new(PrEditScope::Assignees, &detail);
        people.list.set_text("@bo");
        let edit = people.changes(&detail).unwrap_or_default();
        assert_eq!(edit.add_assignees, vec!["bo"]);
        assert_eq!(edit.remove_assignees, vec!["ana"]);
        let reviewers = PrEditor::new(PrEditScope::Reviewers, &detail);
        assert_eq!(reviewers.list.text(), "bo");
        let mut reviewers = reviewers;
        reviewers.list.set_text("cy, dee");
        let edit = reviewers.changes(&detail).unwrap_or_default();
        // The approver `cy` is not a requested reviewer, so asking for them is an addition.
        assert_eq!(edit.add_reviewers, vec!["cy", "dee"]);
        assert_eq!(edit.remove_reviewers, vec!["bo"]);
    }
}
