//! Gates a task has to pass, and how acceptance criteria are judged.

use serde::{Deserialize, Serialize};

/// A precondition that must pass after the worker reports success.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GateSpec {
    /// A command run in the task's worktree; exit code 0 passes. No shell is involved.
    Tests {
        #[serde(default)]
        command: Vec<String>,
    },
    /// A reviewer agent inspects the worktree and answers with an approval JSON object.
    Review {
        #[serde(default)]
        prompt: String,
    },
    /// Numbered acceptance criteria. It passes when every bound check passes and every other
    /// criterion is approved.
    Spec(AcceptanceSpec),
}

/// What a task has to achieve, and how that is judged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptanceSpec {
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub non_goals: Vec<String>,
    /// A criterion's number is its position, starting at 1.
    pub criteria: Vec<Criterion>,
    /// Who approves the criteria no command checks.
    #[serde(default)]
    pub verify: SpecVerifier,
}

impl AcceptanceSpec {
    /// The numbered criteria.
    pub fn numbered(&self) -> impl Iterator<Item = (u32, &Criterion)> {
        (1..).zip(&self.criteria)
    }

    /// Numbers of the criteria no command checks.
    pub fn unbound(&self) -> Vec<u32> {
        self.numbered()
            .filter(|(_, criterion)| criterion.check.is_empty())
            .map(|(number, _)| number)
            .collect()
    }
}

/// One acceptance criterion.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Criterion {
    pub text: String,
    /// The command that proves it, as an argument vector (no shell); empty needs an approval.
    #[serde(default, deserialize_with = "command_words")]
    pub check: Vec<String>,
}

/// A command given as one line split at spaces, or as its argument vector.
fn command_words<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Command {
        Line(String),
        Words(Vec<String>),
    }
    Ok(match Option::<Command>::deserialize(input)? {
        Some(Command::Line(line)) => line.split_whitespace().map(str::to_owned).collect(),
        Some(Command::Words(words)) => words,
        None => Vec::new(),
    })
}

/// Who approves the criteria of a spec gate that no command checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecVerifier {
    /// A person answers (`lumen orchestrate gate`, or Approve and Reject in the app).
    #[default]
    Person,
    /// The reviewer agent, started afresh; a person may still answer first.
    Session,
}

/// What judged one criterion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionJudge {
    Check,
    Person,
    Session,
}

impl CriterionJudge {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Person => "person",
            Self::Session => "session",
        }
    }
}

/// The recorded judgement of one criterion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriterionResult {
    pub number: u32,
    pub passed: bool,
    pub by: CriterionJudge,
    /// What the check printed, or the note of whoever judged.
    #[serde(default)]
    pub detail: String,
    pub at: u64,
}

impl GateSpec {
    /// `tests` with the default `cargo test` command.
    pub fn default_tests() -> Self {
        Self::Tests {
            command: vec!["cargo".into(), "test".into()],
        }
    }

    /// `review` with an empty extra prompt.
    pub fn default_review() -> Self {
        Self::Review {
            prompt: String::new(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Tests { .. } => "tests",
            Self::Review { .. } => "review",
            Self::Spec(_) => "spec",
        }
    }
}
