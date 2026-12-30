//! What a connection offers and how it is read, the same for every transport.

use std::collections::BTreeMap;

use serde_json::Value;

use super::error::McpError;
use crate::mcp::content::{
    McpPrompt, McpResource, extract_prompt_messages, extract_resource_contents, parse_prompt,
    parse_resource,
};
use crate::mcp::modern::{self, Freshness, Interaction, Session};
use crate::mcp::pages::{self, Listing};
use crate::mcp::skills;

/// The fields of a client that [`Catalog`] reads and writes.
pub(super) struct Offered<'a> {
    pub(super) offers_tools: &'a mut bool,
    pub(super) offers_resources: &'a mut bool,
    pub(super) offers_prompts: &'a mut bool,
    pub(super) has_prompts: &'a mut bool,
    pub(super) has_skills: &'a mut bool,
    pub(super) skills: &'a mut Vec<skills::Skill>,
    pub(super) resources_fresh: &'a mut Freshness,
    pub(super) prompts_fresh: &'a mut Freshness,
}

/// Capabilities, resources, prompts and skills over a transport's requests.
pub(super) trait Catalog: Session + Sized {
    fn catalog(&mut self) -> Offered<'_>;

    /// A list request: the answer is final.
    fn list(&mut self, method: &str, params: Value) -> Result<Value, McpError>;

    /// `text` without this server's secrets.
    fn redacted(&self, text: &str) -> String;

    fn adopt_capabilities(&mut self, result: &Value) {
        let declares = |pointer| result.pointer(pointer).is_some_and(Value::is_object);
        let offered = self.catalog();
        *offered.offers_tools = declares("/capabilities/tools");
        *offered.offers_resources = declares("/capabilities/resources");
        *offered.has_prompts = declares("/capabilities/prompts");
        // Skill files are read as resources, so a server without them cannot serve skills.
        *offered.has_skills = *offered.offers_resources && skills::declared(result);
        *offered.offers_prompts = *offered.has_prompts || *offered.has_skills;
    }

    fn list_resources(&mut self) -> Result<Vec<McpResource>, McpError> {
        let listed = pages::collect(
            self,
            Listing::RESOURCES,
            Self::list,
            |_, item| parse_resource(item),
            |resource| &resource.uri,
        )?;
        if self.is_modern() {
            self.catalog().resources_fresh.record(listed.ttl_ms);
        }
        Ok(listed.items)
    }

    fn read_resource(
        &mut self,
        uri: &str,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = crate::mcp::content::resources_read_params(uri);
        let result = modern::drive(self, "resources/read", params, interaction)?;
        extract_resource_contents(&result)
            .map_err(|err| McpError::Message(self.redacted(&err.to_string())))
    }

    /// The server's prompts, then its skills.
    fn list_prompts(&mut self) -> Result<Vec<McpPrompt>, McpError> {
        let mut prompts = Vec::new();
        if *self.catalog().has_prompts {
            let listed = pages::collect(
                self,
                Listing::PROMPTS,
                Self::list,
                |_, item| parse_prompt(item),
                |prompt| &prompt.name,
            )?;
            if self.is_modern() {
                self.catalog().prompts_fresh.record(listed.ttl_ms);
            }
            prompts = listed.items;
        }
        if *self.catalog().has_skills {
            let skills = pages::collect(
                self,
                Listing::SKILLS,
                Self::list,
                |_, item| skills::parse(item),
                |skill| &skill.uri,
            )?
            .items;
            prompts.extend(skills.iter().map(skills::Skill::prompt));
            *self.catalog().skills = skills;
        }
        Ok(prompts)
    }

    fn get_prompt(
        &mut self,
        name: &str,
        arguments: &BTreeMap<String, String>,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        if let Some(skill) = self
            .catalog()
            .skills
            .iter()
            .find(|skill| skill.name == name)
            .cloned()
        {
            let params = skills::read_params(&skill);
            let result = modern::drive(self, "resources/read", params, interaction)?;
            return skills::verified(&skill, &result);
        }
        let params = crate::mcp::content::prompts_get_params(name, arguments);
        let result = modern::drive(self, "prompts/get", params, interaction)?;
        extract_prompt_messages(&result)
            .map_err(|err| McpError::Message(self.redacted(&err.to_string())))
    }
}
