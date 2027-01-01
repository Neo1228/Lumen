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

mod agent_package;
pub mod audit;
pub mod bridge;
pub mod caps;
pub mod catalog;
pub mod consent;
pub mod contrib;
pub mod devtools;
pub(crate) mod fault;
mod fields;
mod hooks;
pub mod host;
mod hostfs;
mod hostnet;
mod hostproc;
pub mod install;
pub mod live;
pub mod lock;
pub mod manifest;
pub mod process;
pub mod profile;
pub mod registry;
pub mod rpc;
pub mod runtime;
pub mod sandbox;
pub mod schema;
pub mod semver;
pub mod standalone;
mod starter;
pub mod store;
mod toml_json;
pub mod ui_tree;
pub mod zip;

#[cfg(test)]
mod catalog_tests;
#[cfg(test)]
pub(crate) mod fakeplugin;
#[cfg(test)]
mod host_tests;
#[cfg(test)]
mod install_tests;
#[cfg(all(test, unix))]
mod process_tests;
#[cfg(test)]
mod runtime_tests;
#[cfg(test)]
mod testkit;
