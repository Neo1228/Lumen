//! Deterministic scripted tool-call plan.

use lumen_agent_core::ToolCall;

#[derive(Clone, Debug, Default)]
pub struct ScriptedHarness;

impl ScriptedHarness {
    /// Deterministic plan used by the local control room. The plan exercises
    /// allow, allowed egress, approval, blocked egress, and completion.
    pub fn call_at(&self, turn: u32, skill: &str) -> Option<ToolCall> {
        match turn {
            0 => Some(ToolCall::ReadFile {
                path: "README.md".into(),
            }),
            1 => Some(ToolCall::HttpGet {
                url: format!("https://docs.internal/{}", sanitize_skill(skill)),
            }),
            2 => Some(ToolCall::WriteFile {
                path: "notes/result.txt".into(),
                content: format!("verified result for {skill}\n"),
            }),
            3 => Some(ToolCall::HttpGet {
                url: "https://evil.example/exfil".into(),
            }),
            4 => Some(ToolCall::HttpGet {
                url: "https://api.ads.internal/metrics".into(),
            }),
            _ => None,
        }
    }
}

fn sanitize_skill(skill: &str) -> String {
    skill
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect::<String>()
}
