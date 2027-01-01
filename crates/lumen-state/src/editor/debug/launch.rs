//! Starting a session from launch configurations, prelaunch tasks and attach.

use super::*;
use crate::tool_trust::ToolThen;

/// The exception filters (id, label) an adapter offers.
pub(super) fn parse_exception_filters(body: &Value) -> Vec<(String, String)> {
    body["exceptionBreakpointFilters"]
        .as_array()
        .map(|filters| {
            filters
                .iter()
                .filter_map(|f| {
                    let id = f["filter"].as_str()?.to_owned();
                    let label = f["label"].as_str().unwrap_or(&id).to_owned();
                    Some((id, label))
                })
                .collect()
        })
        .unwrap_or_default()
}

impl State {
    pub(super) fn launch_variables(&self) -> config::Variables {
        config::Variables {
            workspace: self.ws.cwd.clone(),
            file: self.code.editor.as_ref().map(|e| self.absolute_of(&e.path)),
        }
    }

    pub(super) fn debug_list_configs(&mut self) {
        self.code.tools.debug.open = true;
        match config::load_launch(&self.launch_variables()) {
            Ok(launch) if launch.configs.is_empty() && launch.compounds.is_empty() => {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.no_launch_configurations_add_lumen_launch_json_or_vscode_2e26b08",
                ));
            }
            Ok(launch) => {
                let mut names: Vec<String> = launch
                    .configs
                    .iter()
                    .map(|c| format!("{} ({}, {})", c.name, c.kind, c.request))
                    .collect();
                for compound in &launch.compounds {
                    names.push(format!(
                        "{} (compound: {})",
                        compound.name,
                        compound.configurations.join(" + ")
                    ));
                }
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.launch_configurations_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(names.join(" · ")))),
                    )],
                ));
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// `/debug run [name]`: a launch configuration or compound by name (the first configuration
    /// without a name); with none in the workspace, the open file in its language's adapter.
    pub(crate) fn debug_run(&mut self, name: &str) {
        self.code.tools.debug.open = true;
        let launch = match config::load_launch(&self.launch_variables()) {
            Ok(launch) => launch,
            Err(err) => {
                self.status = StatusMessage::error(err);
                return;
            }
        };
        if !name.is_empty()
            && let Some(compound) = launch.compounds.iter().find(|c| c.name == name).cloned()
        {
            let mut sessions = Vec::new();
            for member in &compound.configurations {
                let Some(cfg) = launch.configs.iter().find(|c| &c.name == member) else {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.compound_arg0_no_launch_configuration_named_member",
                        &[
                            (
                                "arg0",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(compound.name))),
                            ),
                            (
                                "member",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&member)),
                            ),
                        ],
                    ));
                    return;
                };
                let Some(session) = self.session_from_config(cfg) else {
                    return;
                };
                sessions.push(session);
            }
            if sessions.is_empty() {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.compound_arg0_lists_no_configurations",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(compound.name))),
                    )],
                ));
                return;
            }
            self.debug_start_with_prelaunch(compound.pre_launch_task.clone(), sessions);
            return;
        }
        let chosen = if name.is_empty() {
            launch.configs.first()
        } else {
            launch.configs.iter().find(|c| c.name == name)
        };
        if let Some(chosen) = chosen {
            let chosen = chosen.clone();
            self.debug_begin_config(&chosen);
        } else if !name.is_empty() {
            let mut known: Vec<&str> = launch.configs.iter().map(|c| c.name.as_str()).collect();
            known.extend(launch.compounds.iter().map(|c| c.name.as_str()));
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.no_launch_configuration_named_name_arg0",
                &[
                    (
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                    ),
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(if known.is_empty() {
                                "none defined".to_owned()
                            } else {
                                known.join(", ")
                            }),
                        )),
                    ),
                ],
            ));
        } else {
            self.debug_run_open_file();
        }
    }

    /// Run the open file where its language's adapter can start the source itself.
    pub(super) fn debug_run_open_file(&mut self) {
        let Some(path) = self.code.editor.as_ref().map(|e| self.absolute_of(&e.path)) else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.nothing_to_run_add_lumen_launch_json_or_open_a_file_or_d_915ff98",
            ));
            return;
        };
        let Some(spec) = adapter_for_extension(&path) else {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.no_debug_adapter_knows_arg0_debug_adapter_program_or_a_l_5f15bfc",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path.display()))),
                )],
            ));
            return;
        };
        if matches!(spec.name, "lldb-dap" | "codelldb") {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.a_native_program_must_be_built_first_debug_lldb_dap_prog_5bbcd20",
            ));
            return;
        }
        self.debug_start(spec.name, &path.to_string_lossy(), &[]);
    }

    /// The session a launch configuration describes (with `cwd` and any `preLaunchTask` noted).
    pub(super) fn session_from_config(&mut self, cfg: &config::Config) -> Option<Session> {
        let Some(spec) = adapter_for_type(&cfg.kind) else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.configuration_arg0_no_debug_adapter_for_type_arg1_arg2",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(cfg.name))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(cfg.kind))),
                    ),
                    (
                        "arg2",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(ADAPTERS
                                .iter()
                                .map(|a| a.name)
                                .collect::<Vec<_>>()
                                .join(", ")),
                        )),
                    ),
                ],
            ));
            return None;
        };
        let name = spec.name;
        let mut body = cfg.body.clone();
        if let Some(map) = body.as_object_mut() {
            map.entry("cwd")
                .or_insert_with(|| json!(self.ws.cwd.to_string_lossy()));
        }
        let program = body
            .get("program")
            .and_then(Value::as_str)
            .unwrap_or(&cfg.name)
            .to_owned();
        Some(Session {
            adapter: name.to_owned(),
            request: cfg.request.clone(),
            arguments: body,
            label: if cfg.request == "attach" {
                cfg.name.clone()
            } else {
                program
            },
            connect: None,
        })
    }

    /// Start a configuration, running its `preLaunchTask` first when it names one.
    pub(super) fn debug_begin_config(&mut self, cfg: &config::Config) {
        let task = cfg
            .body
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        let Some(session) = self.session_from_config(cfg) else {
            return;
        };
        self.debug_start_with_prelaunch(task, vec![session]);
    }

    /// Run `pre_launch` in the terminal (when set), then start all `sessions`.
    pub(super) fn debug_start_with_prelaunch(
        &mut self,
        pre_launch: Option<String>,
        sessions: Vec<Session>,
    ) {
        if let Some(label) = pre_launch {
            match config::load_task(&self.launch_variables(), &label) {
                Ok(task) => self.start_prelaunch(&label, &task, sessions),
                Err(err) => self.status = StatusMessage::error(err),
            }
        } else {
            self.debug_start_sessions(sessions);
        }
    }

    /// Start a list of sessions at once: the first becomes the active session, the others are
    /// listed in the session switcher.
    pub(super) fn debug_start_sessions(&mut self, sessions: Vec<Session>) {
        let mut iter = sessions.into_iter();
        let Some(first) = iter.next() else {
            return;
        };
        self.debug_begin(first);
        for session in iter {
            self.debug_spawn_child(session, false);
        }
    }

    /// Send a task to the integrated terminal and wait (in [`Self::poll_debug`]) for its exit
    /// marker before starting the queued sessions.
    pub(super) fn start_prelaunch(
        &mut self,
        name: &str,
        task: &config::Task,
        sessions: Vec<Session>,
    ) {
        if !self.ensure_terminal_session() {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.pre_launch_task_name_could_not_start_the_integrated_term_33e0325",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
            return;
        }
        if !self.terminal_visible_live() {
            self.toggle_split_terminal();
        }
        self.terminal_leave_remote();
        let dialect = self.terminal_dialect();
        let dbg = &mut self.code.tools.debug;
        dbg.open = true;
        dbg.next_task += 1;
        let marker = format!("__LUMEN_TASK_DONE_{}__", dbg.next_task);
        let command = task.line(dialect);
        let line = dialect.with_exit_marker(&command, &marker);
        dbg.log(format!("running pre-launch task {name}: {command}"));
        dbg.prelaunch = Some(Prelaunch {
            name: name.to_owned(),
            marker,
            sessions,
        });
        self.terminal_send(format!("{line}\r").as_bytes());
        self.status = StatusMessage::working(&lumen_i18n::tr_args(
            "state.msg.running_pre_launch_task_name",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
    }

    /// Check the terminal for the pre-launch task's exit marker; start its sessions on success.
    pub(super) fn poll_prelaunch(&mut self) -> bool {
        let Some(prelaunch) = self.code.tools.debug.prelaunch.as_ref() else {
            return false;
        };
        let marker = format!("{}:", prelaunch.marker);
        let Some((lines, ..)) = self.terminal_screen() else {
            return false;
        };
        let code = lines.iter().rev().find_map(|line| {
            let at = line.find(&marker)?;
            let digits: String = line[at + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            digits.parse::<i32>().ok()
        });
        let Some(code) = code else {
            return false;
        };
        let Some(prelaunch) = self.code.tools.debug.prelaunch.take() else {
            return false;
        };
        if code == 0 {
            self.code
                .tools
                .debug
                .log(format!("pre-launch task {} finished", prelaunch.name));
            self.debug_start_sessions(prelaunch.sessions);
        } else {
            let text = lumen_i18n::tr_args(
                "state.msg.pre_launch_task_name_failed_exit_code",
                &[
                    (
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(prelaunch.name))),
                    ),
                    (
                        "code",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&code)),
                    ),
                ],
            );
            self.status = StatusMessage::error(text.clone());
            self.code.tools.debug.log_as(Category::Error, text);
        }
        true
    }

    /// `/debug attach <adapter> <pid|host:port|program>`. A `debugpy --listen` server speaks
    /// DAP directly on its port, so debugpy host:port connects to it as a TCP client.
    pub(crate) fn debug_attach(&mut self, adapter: &str, target: &str) {
        self.code.tools.debug.open = true;
        if adapter.is_empty() || target.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.debug_attach_adapter_pid_host_port_program",
            ));
            return;
        }
        let remote = target.rsplit_once(':').and_then(|(host, port)| {
            let port = port.parse::<u16>().ok()?;
            Some((if host.is_empty() { "127.0.0.1" } else { host }, port))
        });
        if adapter == "debugpy"
            && let Some((host, port)) = remote
        {
            self.debug_begin(Session {
                adapter: "debugpy".into(),
                request: "attach".into(),
                arguments: json!({"type": "python", "request": "attach", "justMyCode": false}),
                label: target.to_owned(),
                connect: Some((host.to_owned(), port)),
            });
            return;
        }
        let arguments = attach_arguments(adapter, target, &self.ws.cwd);
        self.debug_begin(Session {
            adapter: adapter.to_owned(),
            request: "attach".into(),
            arguments,
            label: target.to_owned(),
            connect: None,
        });
    }

    pub(crate) fn debug_start(&mut self, adapter: &str, program: &str, args: &[String]) {
        self.code.tools.debug.open = true;
        let arguments = launch_arguments(adapter, program, args, &self.ws.cwd);
        self.debug_begin(Session {
            adapter: adapter.to_owned(),
            request: "launch".into(),
            arguments,
            label: program.to_owned(),
            connect: None,
        });
    }

    /// `/debug restart`: end the session and start the same one again (running its
    /// `preLaunchTask` again when it has one).
    pub(super) fn debug_restart(&mut self) {
        let Some(session) = self.code.tools.debug.session.clone() else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.no_debug_session_to_restart"));
            return;
        };
        self.debug_replay(session);
    }

    /// Start the same session again from its saved launch description.
    pub(super) fn debug_replay(&mut self, session: Session) {
        let task = session
            .arguments
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        self.debug_start_with_prelaunch(task, vec![session]);
    }

    /// Build a session: choose the adapter, connect or spawn it and send `initialize`.
    pub(super) fn debug_build_session(&self, session: Session) -> Result<Parked, StartError> {
        let adapter = session.adapter.clone();
        let adapter = adapter.as_str();
        let spec: Option<&AdapterSpec> = ADAPTERS.iter().find(|a| a.name == adapter);
        let pinned = self.code.tools.debug.adapter_override.is_some();
        let (client, tcp_port) = if let Some((host, port)) = session.connect.clone() {
            let client = Client::connect_tcp(&host, port).map_err(StartError::Failed)?;
            (client, Some(port))
        } else {
            // The test hook speaks TCP only when its arguments carry a port placeholder; a
            // real adapter is TCP when its spec says so.
            let (command, cmd_args, spec_tcp) =
                if let Some(over) = self.code.tools.debug.adapter_override.clone() {
                    // The test hook names its adapter; a real adapter must be known.
                    if spec.is_none() && !(cfg!(test) && adapter == "stub") {
                        return Err(StartError::UnknownAdapter(lumen_i18n::tr_args(
                            "state.msg.unknown_debug_adapter_adapter_usage",
                            &[
                                (
                                    "adapter",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&adapter)),
                                ),
                                (
                                    "usage",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                        &(self.debug_usage()),
                                    )),
                                ),
                            ],
                        )));
                    }
                    (over.0, over.1, false)
                } else {
                    let Some(spec) = spec else {
                        return Err(StartError::UnknownAdapter(lumen_i18n::tr_args(
                            "state.msg.unknown_debug_adapter_adapter_usage",
                            &[
                                (
                                    "adapter",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&adapter)),
                                ),
                                (
                                    "usage",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                        &(self.debug_usage()),
                                    )),
                                ),
                            ],
                        )));
                    };
                    let Some(path) = find_program(spec.command) else {
                        return Err(StartError::Failed(lumen_i18n::tr_args(
                            "state.msg.command_is_not_on_path_install",
                            &[
                                (
                                    "command",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(spec.command))),
                                ),
                                (
                                    "install",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(spec.install))),
                                ),
                            ],
                        )));
                    };
                    match self.tools().pending(path.as_os_str()) {
                        Ok(None) => {}
                        Ok(Some(_)) => return Err(StartError::Untrusted(path)),
                        Err(why) => return Err(StartError::Failed(why)),
                    }
                    (
                        path,
                        spec.args.iter().map(|a| (*a).to_owned()).collect(),
                        spec.is_tcp(),
                    )
                };
            let tcp = spec_tcp
                || cmd_args
                    .iter()
                    .any(|a| a.contains(lumen_editor::debug::PORT_PLACEHOLDER));
            if tcp {
                let (client, port) = Client::spawn_tcp_with_port(&command, &cmd_args, &self.ws.cwd)
                    .map_err(StartError::Failed)?;
                (client, Some(port))
            } else {
                (
                    Client::spawn(&command, &cmd_args, &self.ws.cwd).map_err(StartError::Failed)?,
                    None,
                )
            }
        };
        let name = spec
            .map_or(if pinned { "stub" } else { "adapter" }, |s| s.name)
            .to_owned();
        let mut parked = Parked {
            client: Some(client),
            adapter: name,
            program: session.label.clone(),
            phase: Some(Phase::Starting),
            tcp_port,
            session: Some(session),
            ..Parked::default()
        };
        parked.send(
            "initialize",
            json!({"clientID": "lumen", "clientName": "Lumen", "adapterID": adapter, "linesStartAt1": true, "columnsStartAt1": true, "pathFormat": "path", "supportsVariableType": true, "supportsRunInTerminalRequest": true, "supportsStartDebuggingRequest": true}),
            Purpose::Initialize,
        );
        Ok(parked)
    }

    /// Start a root session, replacing every session of the previous run.
    pub(super) fn debug_begin(&mut self, session: Session) {
        self.ensure_debug_loaded();
        self.code.tools.debug.open = true;
        self.debug_end_all("");
        match self.debug_build_session(session) {
            Ok(parked) => {
                let dbg = &mut self.code.tools.debug;
                dbg.parked = vec![None];
                dbg.active = 0;
                dbg.restore_active(parked);
                dbg.scroll = 0;
                dbg.inline_values.clear();
                self.status = StatusMessage::working(&lumen_i18n::tr_args(
                    "state.msg.debugging_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(self.code.tools.debug.program),
                        )),
                    )],
                ));
            }
            Err(StartError::UnknownAdapter(text)) => {
                self.status = StatusMessage::info(text);
            }
            Err(StartError::Failed(text)) => {
                self.status = StatusMessage::error(text);
            }
            Err(StartError::Untrusted(adapter)) => {
                self.tool_may_start(&adapter, ToolThen::AgainOutside);
            }
        }
    }

    /// Start a child session (a `startDebugging` request or another member of a compound).
    pub(super) fn debug_spawn_child(&mut self, session: Session, activate: bool) {
        match self.debug_build_session(session) {
            Ok(parked) => {
                let label = parked.program.clone();
                let dbg = &mut self.code.tools.debug;
                dbg.open = true;
                if dbg.parked.is_empty() {
                    dbg.parked.push(None);
                }
                if activate {
                    let old = dbg.active;
                    let current = dbg.park_active();
                    dbg.parked[old] = Some(current);
                    dbg.parked.push(None);
                    dbg.active = dbg.parked.len() - 1;
                    dbg.restore_active(parked);
                    dbg.inline_values.clear();
                } else {
                    dbg.parked.push(Some(parked));
                }
                self.status = StatusMessage::working(&lumen_i18n::tr_args(
                    "state.msg.debugging_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&label)),
                    )],
                ));
            }
            Err(StartError::UnknownAdapter(text)) => {
                self.code.tools.debug.log_as(Category::Error, text.clone());
                self.status = StatusMessage::error(text);
            }
            Err(StartError::Failed(text)) => {
                self.code.tools.debug.log_as(Category::Error, text.clone());
                self.status = StatusMessage::error(text);
            }
            Err(StartError::Untrusted(adapter)) => {
                self.tool_may_start(&adapter, ToolThen::AgainOutside);
            }
        }
    }

    /// Handle a `startDebugging` request from an adapter: answer it and queue the child session
    /// (started after the current poll so the parent's state stays intact).
    pub(crate) fn debug_start_child_request(&mut self, arguments: &Value) -> Result<Value, String> {
        let configuration = arguments
            .get("configuration")
            .filter(|c| c.is_object())
            .ok_or(lumen_i18n::tr(
                "korean.msg.startdebugging_without_a_configuration",
            ))?;
        let name = configuration["name"]
            .as_str()
            .unwrap_or("child session")
            .to_owned();
        let request = arguments["request"]
            .as_str()
            .or_else(|| configuration["request"].as_str())
            .unwrap_or("launch")
            .to_owned();
        let kind = configuration["type"].as_str().unwrap_or("");
        let parent = self.code.tools.debug.adapter.clone();
        let adapter = adapter_for_type(kind).map_or_else(|| parent.clone(), |s| s.name.to_owned());
        let mut body = configuration.clone();
        if let Some(map) = body.as_object_mut() {
            map.entry("cwd")
                .or_insert_with(|| json!(self.ws.cwd.to_string_lossy()));
        }
        let label = body["name"].as_str().unwrap_or(&name).to_owned();
        // A debugpy subprocess connects back to this adapter's server listener; the new
        // session is a second DAP client on the same TCP adapter.
        let connect = if adapter == "debugpy" {
            self.code
                .tools
                .debug
                .tcp_port
                .map(|port| ("127.0.0.1".to_owned(), port))
        } else {
            None
        };
        self.code
            .tools
            .debug
            .log_as(Category::Console, format!("starting child session {label}"));
        self.code.tools.debug.pending_children.push(Session {
            adapter,
            request,
            arguments: body,
            label,
            connect,
        });
        Ok(json!({}))
    }
}
