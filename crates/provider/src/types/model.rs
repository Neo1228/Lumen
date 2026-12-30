use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Effort {
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Ultra,
    Persistent,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 8] = [
        Effort::Minimal,
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Ultra,
        Effort::Persistent,
        Effort::Max,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Minimal => "minimal",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::XHigh => "xhigh",
            Effort::Ultra => "ultra",
            Effort::Persistent => "persistent",
            Effort::Max => "max",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Effort::Minimal => "Minimal",
            Effort::Low => "Low",
            Effort::Medium => "Medium",
            Effort::High => "High",
            Effort::XHigh => "XHigh",
            Effort::Ultra => "Ultra",
            Effort::Persistent => "Persistent",
            Effort::Max => "Max",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let normalized = s.trim().to_ascii_lowercase();
        let compact: String = normalized
            .chars()
            .filter(|c| *c != '-' && *c != '_' && *c != ' ')
            .collect();
        match compact.as_str() {
            "minimal" | "min" => Some(Effort::Minimal),
            "low" => Some(Effort::Low),
            "medium" | "med" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            "xhigh" | "extrahigh" => Some(Effort::XHigh),
            "ultra" => Some(Effort::Ultra),
            "persistent" => Some(Effort::Persistent),
            "max" => Some(Effort::Max),
            _ => None,
        }
    }

    /// The levels `provider` accepts, from its row of the provider table.
    pub fn for_provider(provider: &str) -> Vec<Effort> {
        crate::registry::table::lookup(provider)
            .map_or(&Self::ALL[..], |row| row.efforts)
            .to_vec()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HarnessMode {
    Plan,
    Build,
    /// Build, with file edits allowed without asking; commands still ask.
    AcceptEdits,
    Full,
}

impl HarnessMode {
    pub const ALL: [HarnessMode; 4] = [
        HarnessMode::Plan,
        HarnessMode::Build,
        HarnessMode::AcceptEdits,
        HarnessMode::Full,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HarnessMode::Plan => "plan",
            HarnessMode::Build => "build",
            HarnessMode::AcceptEdits => "accept-edits",
            HarnessMode::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HarnessMode::Plan => "Plan",
            HarnessMode::Build => "Build",
            HarnessMode::AcceptEdits => "Accept edits",
            HarnessMode::Full => "Full",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "plan" | "read-only" | "readonly" => Some(HarnessMode::Plan),
            "build" | "workspace-write" => Some(HarnessMode::Build),
            "accept-edits" | "acceptedits" => Some(HarnessMode::AcceptEdits),
            "full" | "danger-full-access" => Some(HarnessMode::Full),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    System,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => "system",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub provider: String,
    pub provider_label: String,
    pub id: String,
    pub label: String,
    pub efforts: Vec<Effort>,
    pub available: bool,
    pub note: String,
    pub agentic: bool,
}

impl ModelSpec {
    /// In-tree context window for this model (tokens).
    pub fn context_window(&self) -> usize {
        crate::model_table::context_window(&self.provider, &self.id)
    }

    /// In-tree tokenizer family and prices for this model.
    pub fn model_info(&self) -> crate::model_table::ModelInfo {
        crate::model_table::model_info(&self.provider, &self.id)
    }
}
