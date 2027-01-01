use super::*;

/// Whether `command args` is a shell that runs exactly `script` (`sh -c <script>`).
fn runs_script(command: &str, args: &[&str], script: &str) -> bool {
    let shell = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let shell = shell.strip_suffix(".exe").unwrap_or(shell);
    let [options @ .., last] = args else {
        return false;
    };
    let runs_text = |option: &str| match shell {
        "cmd" => matches!(option.to_ascii_lowercase().as_str(), "/c" | "/d" | "/s"),
        "powershell" | "pwsh" => matches!(
            option.to_ascii_lowercase().as_str(),
            "-command" | "-c" | "-noprofile" | "-noninteractive"
        ),
        "sh" | "bash" | "zsh" | "dash" | "fish" => {
            matches!(
                option,
                "-c" | "-lc" | "-l" | "-i" | "-ic" | "-lic" | "--login"
            )
        }
        _ => false,
    };
    *last == script && !options.is_empty() && options.iter().copied().all(runs_text)
}

impl Turn<'_> {
    pub(super) fn terminal_create(
        &mut self,
        id: &Value,
        params: &Value,
    ) -> Result<(), ProviderError> {
        if self.request.mode == HarnessMode::Plan {
            return self.host_error(id, "commands are disabled in Plan mode");
        }
        let command = params
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let args: Vec<&str> = params
            .get("args")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let line = format!("{command} {}", args.join(" "));
        let line = line.trim();
        let policy = lumen_common::admin_policy::current();
        if let Err(reason) = policy.check_tool("run_command", Some(line)) {
            return self.host_error(id, reason);
        }
        let root = self.gate_root(
            params
                .get("cwd")
                .and_then(Value::as_str)
                .map(str::to_string)
                .as_ref(),
        );
        let external =
            ExternalCall::new(&root, "run_command", &[], Some(line), line, params.clone());
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => return self.host_error(id, reason),
        };
        let unattended = self.screens && self.request.mode == HarnessMode::Full;
        let covers = |approved: &str| approved == line || runs_script(command, &args, approved);
        let settled = unattended || self.always_allows("execute", covers);
        let needs_prompt = (required.is_some() || !settled) && !self.take_grant("execute", covers);
        if !needs_prompt {
            return self.do_terminal(id, params);
        }
        let hook = self.request.approval.clone();
        let hook = match decide(self.request.mode, required.is_some(), false, hook.is_some()) {
            Decision::Ask => hook,
            Decision::Run => return self.do_terminal(id, params),
            Decision::Refuse => None,
        };
        let Some(hook) = hook else {
            return self.host_error(id, required.unwrap_or_else(|| NO_APPROVER.to_owned()));
        };
        let detail = line.to_string();
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::HostTerminal {
                rpc_id: id.clone(),
                params: params.clone(),
            },
        );
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        self.wire.ask(
            token,
            &gate::already_screened(&hook),
            ApprovalRequest {
                tool: "run_command".to_string(),
                detail,
                preview: None,
                kind: ApprovalKind::Tool,
                always_label: None,
                context,
            },
        );
        Ok(())
    }

    pub(super) fn do_terminal(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let root = params
            .get("cwd")
            .and_then(Value::as_str)
            .map_or_else(|| self.request.cwd.clone(), |cwd| self.root_for(cwd));
        match self.terminals.create(&root, params) {
            Ok(terminal) => {
                let words = params["args"].as_array().into_iter().flatten();
                let line = std::iter::once(&params["command"])
                    .chain(words)
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                self.commands.insert(terminal.clone(), line);
                self.reply(id, Ok(json!({"terminalId": terminal})))
            }
            Err(reason) => self.host_error(id, reason),
        }
    }

    pub(super) fn terminal_op(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        let Some(terminal) = params.get("terminalId").and_then(Value::as_str) else {
            return self.host_error(id, "missing terminalId");
        };
        let result = match method {
            "terminal/output" => self.terminals.output(terminal),
            "terminal/kill" => self.terminals.kill(terminal).map(|()| json!({})),
            "terminal/release" => self.terminals.release(terminal).map(|()| json!({})),
            _ => {
                // wait_for_exit answers later, from `poll_waiters`.
                match self.terminals.exit_of(terminal) {
                    Ok(Some(exit)) => {
                        self.settle_terminal(terminal, exit.code);
                        Ok(json!({"exitCode": exit.code, "signal": exit.signal}))
                    }
                    Ok(None) => {
                        self.waiters.push((id.clone(), terminal.to_string()));
                        return Ok(());
                    }
                    Err(reason) => Err(reason),
                }
            }
        };
        match result {
            Ok(value) => self.reply(id, Ok(value)),
            Err(reason) => self.host_error(id, reason),
        }
    }
}
