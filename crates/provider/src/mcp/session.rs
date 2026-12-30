//! One live connection to an MCP server, whatever the transport.
//!
//! A new transport is a type with the methods of [`McpSession`], one name in the `sessions!` list
//! and one branch in [`connect`]; the manager only sees `Box<dyn McpSession>`. The trait is private
//! to the MCP module, so nothing outside implements it.

use super::catalog::Catalog;
use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use super::client::McpClient;
use super::config::McpServerConfig;
use super::content::{McpPrompt, McpResource};
use super::error::McpError;
use super::http_transport::McpHttpClient;
use super::manager::McpTool;
use super::modern::Interaction;

/// What a server advertised at initialize.
#[derive(Clone, Copy)]
pub(super) struct Offers {
    pub(super) tools: bool,
    pub(super) resources: bool,
    pub(super) prompts: bool,
}

pub(super) trait McpSession: Send {
    fn negotiate(&mut self) -> Result<(), McpError>;
    /// Known once [`Self::negotiate`] succeeded.
    fn offers(&self) -> Offers;
    #[cfg(test)]
    fn protocol_version(&self) -> &str;
    fn is_alive(&mut self) -> bool;
    fn take_tools_dirty(&mut self) -> bool;
    fn take_resources_dirty(&mut self) -> bool;
    fn take_prompts_dirty(&mut self) -> bool;
    fn list_tools(&mut self) -> Result<Vec<McpTool>, McpError>;
    fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: &Value,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError>;
    fn redacted(&self, text: &str) -> String;
    fn list_resources(&mut self) -> Result<Vec<McpResource>, McpError>;
    fn read_resource(
        &mut self,
        uri: &str,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError>;
    fn list_prompts(&mut self) -> Result<Vec<McpPrompt>, McpError>;
    fn get_prompt(
        &mut self,
        name: &str,
        arguments: &BTreeMap<String, String>,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError>;
}

/// Each transport keeps these as inherent methods; this forwards the trait to them.
macro_rules! sessions {
    ($($client:ty),+) => {$(
        impl McpSession for $client {
            fn negotiate(&mut self) -> Result<(), McpError> {
                <$client>::negotiate(self)
            }
            fn offers(&self) -> Offers {
                Offers {
                    tools: self.offers_tools,
                    resources: self.offers_resources,
                    prompts: self.offers_prompts,
                }
            }
            #[cfg(test)]
            fn protocol_version(&self) -> &str {
                &self.protocol_version
            }
            fn is_alive(&mut self) -> bool {
                <$client>::is_alive(self)
            }
            fn take_tools_dirty(&mut self) -> bool {
                <$client>::take_tools_dirty(self)
            }
            fn take_resources_dirty(&mut self) -> bool {
                <$client>::take_resources_dirty(self)
            }
            fn take_prompts_dirty(&mut self) -> bool {
                <$client>::take_prompts_dirty(self)
            }
            fn list_tools(&mut self) -> Result<Vec<McpTool>, McpError> {
                <$client>::list_tools(self)
            }
            fn call_tool(
                &mut self,
                tool_name: &str,
                arguments: &Value,
                interaction: &mut Interaction<'_>,
            ) -> Result<String, McpError> {
                <$client>::call_tool(self, tool_name, arguments, interaction)
            }
            fn redacted(&self, text: &str) -> String {
                Catalog::redacted(self, text)
            }
            fn list_resources(&mut self) -> Result<Vec<McpResource>, McpError> {
                Catalog::list_resources(self)
            }
            fn read_resource(
                &mut self,
                uri: &str,
                interaction: &mut Interaction<'_>,
            ) -> Result<String, McpError> {
                Catalog::read_resource(self, uri, interaction)
            }
            fn list_prompts(&mut self) -> Result<Vec<McpPrompt>, McpError> {
                Catalog::list_prompts(self)
            }
            fn get_prompt(
                &mut self,
                name: &str,
                arguments: &BTreeMap<String, String>,
                interaction: &mut Interaction<'_>,
            ) -> Result<String, McpError> {
                Catalog::get_prompt(self, name, arguments, interaction)
            }
        }
    )+};
}

sessions!(McpClient, McpHttpClient);

/// Start the program or open the endpoint of `config`; not yet negotiated.
pub(super) fn connect(
    cwd: &Path,
    config: &McpServerConfig,
) -> Result<Box<dyn McpSession>, McpError> {
    Ok(if config.is_http() {
        Box::new(McpHttpClient::connect(config)?)
    } else {
        Box::new(McpClient::spawn(cwd, config)?)
    })
}
