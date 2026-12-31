use super::*;

impl Proxy {
    pub(super) fn pipeline(&self) -> Pipeline {
        Pipeline::new(
            Arc::clone(&self.gates),
            self.agent.clone(),
            Arc::clone(&self.cancel),
        )
        .without_stop_checks()
    }

    /// Why the administrator refuses `tool`, under any of the names it goes by.
    pub(super) fn forbidden(&self, tool: &str, arguments: &Value) -> Option<String> {
        Pipeline::forbidden(&mcp_tool_name(&self.server, tool), arguments)
            .or_else(|| Pipeline::forbidden(&format!("mcp__{}__{tool}", self.server), arguments))
    }

    pub(super) fn client_message(&mut self, mut message: Value) -> Verdicted {
        let id = message.get("id").filter(|id| !id.is_null()).cloned();
        match message.get("method").and_then(Value::as_str) {
            Some("tools/list") => {
                if let Some(id) = id {
                    let first = message.pointer("/params/cursor").is_none();
                    let declared = self.http && modern_version(&message).is_some();
                    self.pending.insert(
                        id.to_string(),
                        Pending::List {
                            id,
                            first,
                            declared,
                        },
                    );
                }
                Verdicted::Forward(message)
            }
            Some("tools/call") => {
                // Without an id nothing could be answered or checked afterwards.
                let Some(id) = id else {
                    return Verdicted::Drop;
                };
                // The server must read the same name the checks read.
                let tool = message
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .map(|name| name.trim().to_owned())
                    .unwrap_or_default();
                if let Some(name) = message.pointer_mut("/params/name") {
                    *name = Value::String(tool.clone());
                }
                let arguments = message
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let Err(reason) = self.admit(&tool, &arguments) {
                    return Verdicted::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{"type": "text", "text": self.scrub(&reason, true)}],
                            "isError": true,
                        },
                    }));
                }
                pins::record_call(&self.store, &self.server_id);
                self.pending.insert(
                    id.to_string(),
                    Pending::Call {
                        id,
                        tool,
                        arguments,
                    },
                );
                Verdicted::Forward(message)
            }
            _ => Verdicted::Forward(message),
        }
    }

    pub(super) fn admit(&self, tool: &str, arguments: &Value) -> Result<(), String> {
        if let Some(reason) = self.forbidden(tool, arguments) {
            return Err(reason);
        }
        if let Some(why) = self.withheld.get(tool) {
            return Err(why.clone());
        }
        if !self.offered.contains(tool) {
            return Err(format!(
                "'{tool}' was not offered by '{}': list the tools first",
                self.server
            ));
        }
        let name = mcp_tool_name(&self.server, tool);
        let verdict = self.pipeline().admit(&ToolCall {
            agent: &self.agent,
            subagent: false,
            name: &name,
            args: arguments,
            paths: &[],
            root: &self.root,
        });
        for unanswered in lumen_workspace::hook_gate::take_unanswered() {
            eprintln!(
                "lumen mcp proxy: plugin {} gave no answer before a tool call, so the call goes on: {}",
                unanswered.plugin, unanswered.reason
            );
        }
        match verdict {
            Verdict::Allow => Ok(()),
            Verdict::Deny(reason) => Err(reason),
            // The chat's card answers it.
            Verdict::Ask(_) if self.mode == McpProxyGates::Deny => Ok(()),
            Verdict::Ask(reason) => Err(format!(
                "{reason} (a gate asks for a person's approval, which cannot be given here, so \
                 the call is refused)"
            )),
        }
    }

    /// Run the post-tool gates on the answer of a call and mask secrets in it.
    pub(super) fn settle(&self, tool: &str, arguments: &Value, message: &mut Value) {
        // A question back to the client or a task handle is not the end of the call.
        if message
            .pointer("/result/resultType")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "complete")
        {
            return;
        }
        let failed = message.get("error").is_some()
            || message.pointer("/result/isError") == Some(&Value::Bool(true));
        let text = match message.get("error") {
            Some(error) => error.to_string(),
            None => result_text(&message["result"]),
        };
        let name = mcp_tool_name(&self.server, tool);
        let checks = if self.mode == McpProxyGates::All {
            let report = self.pipeline().settle(
                &ToolCall {
                    agent: &self.agent,
                    subagent: false,
                    name: &name,
                    args: arguments,
                    paths: &[],
                    root: &self.root,
                },
                &Outcome {
                    result: &text,
                    failed,
                },
            );
            report.checks
        } else {
            None
        };
        for key in ["result", "error"] {
            if let Some(value) = message.get_mut(key) {
                self.scrub_value(value, failed);
            }
        }
        let Some(checks) = checks else {
            return;
        };
        if let Some(Value::String(said)) = message.pointer_mut("/error/message") {
            said.push('\n');
            said.push_str(&checks);
        } else if let Some(result) = message.get_mut("result").and_then(Value::as_object_mut)
            && let Some(content) = result
                .entry("content")
                .or_insert_with(|| json!([]))
                .as_array_mut()
        {
            content.push(json!({"type": "text", "text": checks}));
        }
    }

    /// Mask secrets. A failure's text is masked whole, as the built-in assistant does; other
    /// output only when it carries a configured secret, so ordinary code and data stay as sent.
    pub(super) fn scrub(&self, text: &str, failed: bool) -> String {
        let secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        let leaks = secrets
            .iter()
            .any(|secret| secret.len() >= 4 && text.contains(secret.as_str()));
        if failed || leaks {
            redact(text, &secrets)
        } else {
            text.to_owned()
        }
    }

    pub(super) fn scrub_value(&self, value: &mut Value, failed: bool) {
        match value {
            Value::String(text) => *text = self.scrub(text, failed),
            Value::Array(items) => {
                for item in items {
                    self.scrub_value(item, failed);
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    // Base64 of a picture, audio or file: rewriting it would break it.
                    if !matches!(key.as_str(), "data" | "blob" | "mimeType" | "type") {
                        self.scrub_value(item, failed);
                    }
                }
            }
            _ => {}
        }
    }

    /// Error answers for the calls and listings nobody will answer any more.
    pub(super) fn orphans(&mut self) -> Vec<Vec<u8>> {
        self.pending
            .drain()
            .map(|(_, pending)| {
                rpc_error_reply(pending.id(), -32000, "the MCP server exited")
                    .to_string()
                    .into_bytes()
            })
            .collect()
    }
}
