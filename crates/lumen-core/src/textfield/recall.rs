//! Shell-style recall of sent prompts (`native-chat-sent-prompt-history.ts`): Up from an empty
//! draft walks back, Down walks forward and clears past the newest; editing the recalled text
//! ends recall.

/// Which prompt, if any, the draft currently shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recall {
    position: Option<(usize, String)>,
}

/// Direction of one recall step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecallDir {
    Back,
    Forward,
}

impl Recall {
    /// True while `draft` is exactly the text recalled last.
    pub fn is_active(&self, draft: &str) -> bool {
        self.position
            .as_ref()
            .is_some_and(|(_, recalled)| recalled == draft)
    }

    /// Forget the position (a send, an edit of the draft, a session switch).
    pub fn reset(&mut self) {
        self.position = None;
    }

    /// The draft to show after one step, or `None` when the key belongs to the caret.
    /// `prompts` is oldest first and holds only non-empty prompts.
    pub fn step(&mut self, dir: RecallDir, prompts: &[String], draft: &str) -> Option<String> {
        let mut active: Option<usize> = None;
        if self.is_active(draft)
            && let Some((index, recalled)) = &self.position
        {
            active = if prompts.get(*index) == Some(recalled) {
                Some(*index)
            } else {
                prompts.iter().rposition(|prompt| prompt == recalled)
            };
        }
        if active.is_none() && (dir == RecallDir::Forward || !draft.is_empty()) {
            return None;
        }
        let next = match dir {
            RecallDir::Forward => active.map(|index| index + 1),
            RecallDir::Back => match active {
                None => prompts.len().checked_sub(1),
                Some(index) => index.checked_sub(1),
            },
        };
        if let Some(index) = next
            && let Some(prompt) = prompts.get(index)
        {
            self.position = Some((index, prompt.clone()));
            return Some(prompt.clone());
        }
        if dir == RecallDir::Forward {
            self.position = None;
            return Some(String::new());
        }
        None
    }
}
