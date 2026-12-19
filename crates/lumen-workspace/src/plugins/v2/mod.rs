//! Plugin format 2: native, WebView-free plugins.
//!
//! A plugin is a directory with `lumen-plugin.json` (or `.toml`) declaring an execution profile
//! (`data`, `declarative`, `mcp`, `command`), the capabilities it asks the user to grant, and what
//! it contributes at 17 contribution points. UI is a declarative tree Lumen draws natively. A
//! `command` plugin runs as a child process speaking newline-delimited JSON-RPC over stdio; every
//! host API call is checked against the capabilities the user granted and written to an audit log.
//!
//! Layout: `semver`, `fields`, `toml_json` (parsing helpers), `caps` (capabilities and consent
//! fingerprints), `profile`, `contrib` (the 17 points), `ui_tree`, `manifest`.

pub mod caps;
pub mod contrib;
mod fields;
pub mod manifest;
pub mod profile;
pub mod semver;
mod toml_json;
pub mod ui_tree;
