//! MCP resources and prompts as slash commands: `/mcp-prompts`, `/mcp-resources`,
//! `/mcp-read [server] <uri>`, and `/mcp:<server>:<prompt> [arguments]`.

use lumen_provider::{
    get_mcp_prompt, list_mcp_prompts, list_mcp_resources, map_prompt_arguments, read_mcp_resource,
};

use crate::State;
use crate::plugins::plugin_mcp_servers;

impl State {
    /// Route an unknown slash command that belongs to the MCP prompt/resource surface.
    /// Returns false when the text is not an MCP command (the caller reports "Unknown command").
    pub(super) fn try_mcp_slash(&mut self, command: &str, rest: &str) -> bool {
        let lower = command.to_ascii_lowercase();
        if lower == "/mcp-prompts" {
            self.handle_mcp_prompts();
            return true;
        }
        if lower == "/mcp-resources" {
            self.handle_mcp_resources();
            return true;
        }
        if lower == "/mcp-read" {
            self.handle_mcp_read(rest);
            return true;
        }
        if let Some(target) = lower.strip_prefix("/mcp:")
            && let Some((server, name)) = target.split_once(':')
        {
            self.handle_mcp_prompt(server, name, rest);
            return true;
        }
        false
    }

    fn mcp_extra_servers(&self) -> Vec<lumen_provider::McpServerConfig> {
        plugin_mcp_servers(&self.ext.plugins)
    }

    fn handle_mcp_prompts(&mut self) {
        let cwd = self.ws.cwd.clone();
        let extra = self.mcp_extra_servers();
        let prompts = list_mcp_prompts(&cwd, &extra);
        if prompts.is_empty() {
            self.push_system(
                crate::i18n::tr("korean.msg.no_mcp_prompts_available_configure_an_mc").to_string(),
            );
            return;
        }
        let mut lines = vec![crate::i18n::tr_with(
            "korean.msg.mcp_prompts",
            &[("count", &prompts.len())],
        )];
        for prompt in prompts {
            let args: Vec<String> = prompt
                .arguments
                .iter()
                .map(|argument| {
                    if argument.required {
                        format!("<{}>", argument.name)
                    } else {
                        format!("[{}]", argument.name)
                    }
                })
                .collect();
            let usage = if args.is_empty() {
                String::new()
            } else {
                format!(" {}", args.join(" "))
            };
            let description = if prompt.description.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", prompt.description.trim())
            };
            lines.push(format!(
                "/mcp:{}:{}{usage}{description}",
                prompt.server, prompt.name
            ));
        }
        self.push_system(lines.join("\n"));
    }

    fn handle_mcp_resources(&mut self) {
        let cwd = self.ws.cwd.clone();
        let extra = self.mcp_extra_servers();
        let resources = list_mcp_resources(&cwd, &extra);
        if resources.is_empty() {
            self.push_system(
                crate::i18n::tr("korean.msg.no_mcp_resources_available_configure_an").to_string(),
            );
            return;
        }
        let mut lines = vec![crate::i18n::tr_with(
            "korean.msg.mcp_resources",
            &[("count", &resources.len())],
        )];
        for resource in resources {
            let mime = if resource.mime_type.is_empty() {
                String::new()
            } else {
                format!(" ({})", resource.mime_type)
            };
            let description = if resource.description.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", resource.description.trim())
            };
            lines.push(format!(
                "{} :: {}{mime}{description}",
                resource.uri, resource.server
            ));
        }
        lines.push(crate::i18n::tr(
            "korean.msg.use_mcp_read_uri_to_read_a_resource",
        ));
        self.push_system(lines.join("\n"));
    }

    fn handle_mcp_read(&mut self, rest: &str) {
        let rest = rest.trim();
        if rest.is_empty() {
            self.push_system("Usage: /mcp-read [server] <uri>".to_string());
            return;
        }
        let (server, uri) = match rest.split_once(char::is_whitespace) {
            Some((first, second)) if !second.trim().is_empty() => {
                (Some(first.trim().to_string()), second.trim().to_string())
            }
            _ => (None, rest.to_string()),
        };
        let cwd = self.ws.cwd.clone();
        let extra = self.mcp_extra_servers();
        match read_mcp_resource(&cwd, &extra, server.as_deref(), &uri) {
            Ok(text) => {
                let header = match &server {
                    Some(server) => crate::i18n::tr_with(
                        "korean.msg.mcp_resource_from",
                        &[("uri", &uri), ("server", &server)],
                    ),
                    None => crate::i18n::tr_with("korean.msg.mcp_resource", &[("uri", &uri)]),
                };
                self.push_system(format!("{header}{text}"));
            }
            Err(error) => self.push_system(crate::i18n::tr_with(
                "korean.msg.mcp_resource_read_failed",
                &[("error", &error)],
            )),
        }
    }

    fn handle_mcp_prompt(&mut self, server: &str, name: &str, rest: &str) {
        let cwd = self.ws.cwd.clone();
        let extra = self.mcp_extra_servers();
        let prompts = list_mcp_prompts(&cwd, &extra);
        let Some(prompt) = prompts.iter().find(|prompt| {
            prompt.server.eq_ignore_ascii_case(server) && prompt.name.eq_ignore_ascii_case(name)
        }) else {
            self.push_system(crate::i18n::tr_with(
                "korean.msg.unknown_mcp_prompt_mcp_run_mcp_prompts_t",
                &[("server", &server), ("name", &name)],
            ));
            return;
        };
        let arguments = map_prompt_arguments(prompt, rest);
        match get_mcp_prompt(&cwd, &extra, &prompt.server, &prompt.name, &arguments) {
            Ok(text) if text.trim().is_empty() => {
                self.push_system(crate::i18n::tr_with(
                    "korean.msg.mcp_prompt_returned_no_text",
                    &[("server", &server), ("name", &name)],
                ));
            }
            Ok(text) => {
                self.send_prompt_text(&text);
            }
            Err(error) => self.push_system(crate::i18n::tr_with(
                "korean.msg.mcp_prompt_failed",
                &[("error", &error)],
            )),
        }
    }
}
