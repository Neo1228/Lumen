//! The built-in MCP server catalog and adding from it.

use super::*;

/// One entry of the bundled "Add an MCP server" catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McpCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub url: &'static str,
    /// `coding`, `chat`, `monitoring`, `docs` or `more`.
    pub category: &'static str,
    /// Entries that need a token or site choice open the custom form prefilled.
    pub needs_custom: bool,
}

/// Built-in MCP server catalog.
pub const MCP_CATALOG: &[McpCatalogEntry] = &[
    McpCatalogEntry {
        id: "github",
        name: "GitHub",
        line: "Work with repositories: issues, code and pull requests",
        url: "https://api.githubcopilot.com/mcp/",
        category: "coding",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "linear",
        name: "Linear",
        line: "Your Linear issues and projects, to read or change",
        url: "https://mcp.linear.app/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "vercel",
        name: "Vercel",
        line: "What was deployed, and what its logs say",
        url: "https://mcp.vercel.com",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "sentry",
        name: "Sentry",
        line: "Open errors, with the events that led to them",
        url: "https://mcp.sentry.dev/mcp",
        category: "monitoring",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "datadog",
        name: "Datadog",
        line: "Find a log line, a metric or a monitor",
        url: "https://mcp.datadoghq.com/v1/mcp",
        category: "monitoring",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "posthog",
        name: "PostHog",
        line: "How people use your product, and its feature flags",
        url: "https://mcp.posthog.com/mcp",
        category: "monitoring",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "cloudflare",
        name: "Cloudflare",
        line: "Workers, DNS and other account settings",
        url: "https://mcp.cloudflare.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "supabase",
        name: "Supabase",
        line: "Supabase projects and the data in them",
        url: "https://mcp.supabase.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "neon",
        name: "Neon",
        line: "Postgres with branches: create one, query it",
        url: "https://mcp.neon.tech/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "netlify",
        name: "Netlify",
        line: "Put a site online and see how its build went",
        url: "https://mcp.netlify.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "gitlab",
        name: "GitLab",
        line: "Your GitLab issues and merge requests, to read or change",
        url: "https://gitlab.com/api/v4/mcp",
        category: "coding",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "context7",
        name: "Context7",
        line: "How to use a library, from its latest docs",
        url: "https://mcp.context7.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "atlassian",
        name: "Atlassian",
        line: "Jira and Confluence of your Atlassian site",
        url: "https://mcp.atlassian.com/v2/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "notion",
        name: "Notion",
        line: "Your Notion pages, to look through or change",
        url: "https://mcp.notion.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "stripe",
        name: "Stripe",
        line: "Who paid, who subscribed and what is due",
        url: "https://mcp.stripe.com",
        category: "more",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "clickup",
        name: "ClickUp",
        line: "Your ClickUp tasks with their lists and docs",
        url: "https://mcp.clickup.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "airtable",
        name: "Airtable",
        line: "Look up and change records in your Airtable bases",
        url: "https://mcp.airtable.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "todoist",
        name: "Todoist",
        line: "Your Todoist list: add to it, tick things off",
        url: "https://ai.todoist.net/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "zapier",
        name: "Zapier",
        line: "Use every app you connected to Zapier",
        url: "https://mcp.zapier.com/api/v1/connect",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "granola",
        name: "Granola",
        line: "What was said in your meetings, from Granola notes",
        url: "https://mcp.granola.ai/mcp",
        category: "more",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "intercom",
        name: "Intercom",
        line: "Customer talks and help articles from Intercom",
        url: "https://mcp.intercom.com/mcp",
        category: "more",
        needs_custom: true,
    },
];

pub(super) fn mcp_catalog_entry(id: &str) -> Option<&'static McpCatalogEntry> {
    MCP_CATALOG.iter().find(|entry| entry.id == id)
}

impl State {
    /// Open the bundled catalog dialog that adds a server in one step.
    pub fn mcp_catalog_open(&mut self) {
        self.app.settings_ui.mcp.catalog_open = true;
        self.app.settings_ui.mcp.catalog_view = "all".to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
        self.settings_focus_field(SettingsField::McpCatalogSearch);
    }

    pub fn mcp_catalog_close(&mut self) {
        self.app.settings_ui.mcp.catalog_open = false;
        self.app.settings_ui.mcp.catalog_view = "all".to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
        self.settings_blur();
    }

    pub fn mcp_catalog_select_view(&mut self, view: &str) {
        self.app.settings_ui.mcp.catalog_view = view.to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
    }

    /// Add the catalog entry `id`. Token/site entries open the custom form prefilled instead.
    pub fn mcp_catalog_add(&mut self, id: &str) {
        let Some(entry) = mcp_catalog_entry(id) else {
            return;
        };
        self.mcp_catalog_close();
        self.mcp_form_open(None);
        self.settings_set_text(SettingsField::McpName, entry.id);
        self.settings_set_text(SettingsField::McpTarget, entry.url);
        self.settings_set_text(SettingsField::McpArgs, "");
        let extra = if entry.needs_custom && entry.id == "github" {
            "Authorization=Bearer"
        } else {
            ""
        };
        self.settings_set_text(SettingsField::McpExtra, extra);
        if entry.needs_custom {
            self.settings_focus_field(SettingsField::McpTarget);
            return;
        }
        self.mcp_form_submit();
    }
}
