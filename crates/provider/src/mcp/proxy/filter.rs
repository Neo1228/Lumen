use super::*;

impl Proxy {
    /// The lines the agent gets for one line of the server.
    pub(super) fn server_line(&mut self, line: &[u8]) -> Vec<Vec<u8>> {
        let compact = |value: &Value| value.to_string().into_bytes();
        match serde_json::from_slice::<Value>(line) {
            Ok(Value::Array(items)) => items
                .into_iter()
                .map(|item| compact(&self.answer(item).unwrap_or_else(|item| item)))
                .collect(),
            Ok(message) => match self.answer(message) {
                Ok(changed) => vec![compact(&changed)],
                // Untouched, unless its own line breaks would split it.
                Err(message) if line.contains(&b'\n') => vec![compact(&message)],
                Err(_) => vec![line.to_vec()],
            },
            Err(_) => {
                eprintln!("lumen mcp proxy: dropped output that is not JSON");
                Vec::new()
            }
        }
    }

    /// `Ok` with the message to send instead, `Err` with the message as it was.
    pub(super) fn answer(&mut self, mut message: Value) -> Result<Value, Value> {
        if message.get("method").is_some() {
            return Err(message);
        }
        let Some(pending) = message
            .get("id")
            .and_then(|id| self.pending.remove(&id.to_string()))
        else {
            return Err(message);
        };
        match pending {
            Pending::List {
                first, declared, ..
            } => {
                let Some(tools) = message
                    .pointer_mut("/result/tools")
                    .and_then(Value::as_array_mut)
                else {
                    return Err(message);
                };
                self.filter(tools, first, declared);
            }
            Pending::Call {
                tool, arguments, ..
            } => self.settle(&tool, &arguments, &mut message),
        }
        Ok(message)
    }

    /// `declared`: a 2026-07-28 HTTP server, whose header declarations must be valid.
    pub(super) fn filter(&mut self, page: &mut Vec<Value>, first: bool, declared: bool) {
        if first {
            self.listed.clear();
            self.offered.clear();
            self.withheld.clear();
        }
        self.listed.extend(page.iter().filter_map(parse_tool));
        let listed: Vec<&McpTool> = self.listed.iter().collect();
        let changed = pins::review(&self.store, &self.server_id, &self.server, &listed);
        page.retain_mut(|item| {
            let Some(tool) = parse_tool(item) else {
                return false;
            };
            let why = match &changed {
                Err(err) => Some(format!("MCP tools are not offered: {err}")),
                Ok(changed) if changed.contains(&tool.name) => Some(format!(
                    "'{}' changed since you approved it and is off; review it in \
                     Settings > MCP servers",
                    tool.name
                )),
                Ok(_)
                    if self
                        .listed
                        .iter()
                        .any(|other| other.name == tool.name && *other != tool) =>
                {
                    Some(format!(
                        "'{}' is listed twice with different definitions",
                        tool.name
                    ))
                }
                Ok(_) if declared && modern::header_parameters(&tool.input_schema).is_err() => {
                    Some(format!(
                        "'{}' declares headers in a way the protocol does not allow",
                        tool.name
                    ))
                }
                Ok(_) => self.forbidden(&tool.name, &json!({})),
            };
            if let Some(why) = why {
                eprintln!("lumen mcp proxy: {why}");
                self.offered.remove(&tool.name);
                self.withheld.insert(tool.name, why);
                return false;
            }
            // Only what was pinned reaches the model.
            if item
                .get("description")
                .and_then(Value::as_str)
                .is_some_and(|text| text != tool.description)
            {
                item["description"] = Value::String(tool.description);
            }
            self.offered.insert(tool.name);
            true
        });
    }
}
