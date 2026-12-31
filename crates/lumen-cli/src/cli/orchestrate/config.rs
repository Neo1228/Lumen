//! Configuration and the serving subcommands.

use super::*;

/// The settings `config` can change.
const OPTIONS: [&str; 24] = [
    "--concurrency",
    "--retries",
    "--timeout",
    "--coordinator-agent",
    "--coordinator-args",
    "--worker-agent",
    "--worker-args",
    "--reviewer-agent",
    "--reviewer-args",
    "--worker-kind",
    "--reviewer-kind",
    "--coordinator-prompt",
    "--worker-prompt",
    "--reviewer-prompt",
    "--prompt-file",
    "--tests-gate",
    "--review-gate",
    "--test-command",
    "--max-depth",
    "--max-agents",
    "--budget",
    "--auto-release",
    "--coordinator-approvals",
    "--terminal-approvals",
];

pub(crate) fn cmd_config(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &OPTIONS, &["--json", "--reset", "--confirm"])?;
    let store = Store::new(dir);
    let live_config = live(dir, "orchestration.config", json!({}))?;
    let app_live = live_config.is_some();
    let mut config = match live_config {
        Some(value) => serde_json::from_value::<OrchestrationConfig>(value)
            .map_err(|err| runtime(err.to_string()))?,
        None => store.load_config(),
    };
    let current = config.clone();
    if args.switch("--reset") {
        config = OrchestrationConfig::default();
    }
    set_limits(&mut config, &args)?;
    set_gates(&mut config, &args)?;
    set_agents(&mut config, &args)?;
    let changed = !args.values.is_empty() || args.switch("--reset");
    if changed {
        let changes = current.changes_for_a_person(&config);
        // A running app asks in its window; without one the person answers here.
        if changes.is_empty() || app_live {
            permit(dir, None, Action::Configure { grants: false })?;
        } else {
            permit_settings(dir, args.switch("--confirm"), &changes)?;
        }
        if app_live {
            if let Some(value) = live(dir, "orchestration.configure", json!({ "config": config }))?
            {
                config = serde_json::from_value::<OrchestrationConfig>(value)
                    .map_err(|err| runtime(err.to_string()))?;
            } else if current.changes_for_a_person(&config).is_empty() {
                store.save_config(&config).map_err(runtime)?;
            } else {
                return Err(runtime("the Lumen app went away; run this again"));
            }
        } else {
            store.save_config(&config).map_err(runtime)?;
        }
    }
    if args.json() {
        print_json(&json!(config))?;
    } else {
        print_config(&config);
    }
    Ok(0)
}

/// How much may run, how long and at what cost.
fn set_limits(config: &mut OrchestrationConfig, args: &Args) -> Result<(), CliError> {
    if let Some(raw) = args.value("--concurrency") {
        config.max_concurrent = raw
            .parse::<u32>()
            .map_err(|_| invalid("--concurrency needs a number"))?;
    }
    if let Some(raw) = args.value("--retries") {
        config.max_retries = raw
            .parse::<u32>()
            .map_err(|_| invalid("--retries needs a number"))?;
    }
    if let Some(raw) = args.value("--timeout") {
        config.timeout_secs = raw
            .parse::<u64>()
            .map_err(|_| invalid("--timeout needs seconds"))?;
    }
    if let Some(raw) = args.value("--max-depth") {
        config.max_worker_depth = raw
            .parse::<u32>()
            .map_err(|_| invalid("--max-depth needs a number"))?;
    }
    if let Some(raw) = args.value("--max-agents") {
        config.max_agents = raw
            .parse::<u32>()
            .map_err(|_| invalid("--max-agents needs a number"))?;
    }
    if let Some(raw) = args.value("--budget") {
        config.budget_microusd = dollars(raw)?;
    }
    Ok(())
}

/// Which checks apply and who may approve.
fn set_gates(config: &mut OrchestrationConfig, args: &Args) -> Result<(), CliError> {
    if let Some(raw) = args.value("--tests-gate") {
        config.default_tests_gate = parse_on_off(raw, "--tests-gate")?;
    }
    if let Some(raw) = args.value("--review-gate") {
        config.default_review_gate = parse_on_off(raw, "--review-gate")?;
    }
    if let Some(raw) = args.value("--auto-release") {
        config.worker_auto_release = parse_on_off(raw, "--auto-release")?;
    }
    if let Some(raw) = args.value("--coordinator-approvals") {
        config.coordinator_approvals = parse_on_off(raw, "--coordinator-approvals")?;
    }
    if let Some(raw) = args.value("--terminal-approvals") {
        config.terminal_approvals = parse_on_off(raw, "--terminal-approvals")?;
    }
    if let Some(raw) = args.value("--test-command") {
        let command: Vec<String> = raw.split_whitespace().map(str::to_owned).collect();
        if command.is_empty() {
            return Err(invalid("--test-command needs a command"));
        }
        config.test_command = command;
    }
    Ok(())
}

/// Which agents do the work, and what they are told.
fn set_agents(config: &mut OrchestrationConfig, args: &Args) -> Result<(), CliError> {
    if let Some(program) = args.value("--coordinator-agent") {
        config.coordinator_agent = agent_config(program, args.value("--coordinator-args"));
    }
    if let Some(program) = args.value("--worker-agent") {
        config.worker_agent = agent_config(program, args.value("--worker-args"));
    }
    if let Some(program) = args.value("--reviewer-agent") {
        config.reviewer_agent = agent_config(program, args.value("--reviewer-args"));
    }
    if let Some(raw) = args.value("--worker-kind") {
        config.worker_kind = parse_kind(raw, "--worker-kind")?;
    }
    if let Some(raw) = args.value("--reviewer-kind") {
        config.reviewer_kind = parse_kind(raw, "--reviewer-kind")?;
    }
    if let Some(file) = args.value("--prompt-file") {
        config.coordinator_prompt = std::fs::read_to_string(file)
            .map_err(|err| runtime(format!("cannot read {file}: {err}")))?
            .trim()
            .to_owned();
    }
    if let Some(prompt) = args.value("--coordinator-prompt") {
        config.coordinator_prompt = prompt.to_owned();
    }
    if let Some(prompt) = args.value("--worker-prompt") {
        config.worker_prompt = prompt.to_owned();
    }
    if let Some(prompt) = args.value("--reviewer-prompt") {
        config.reviewer_prompt = prompt.to_owned();
    }
    Ok(())
}

fn print_config(config: &OrchestrationConfig) {
    println!("concurrency: {}", config.max_concurrent);
    println!("retries: {}", config.max_retries);
    println!("timeout: {}s", config.timeout_secs);
    println!("worker depth: {}", config.max_worker_depth);
    println!("agents at once on this computer: {}", config.max_agents);
    println!(
        "budget per run: {}",
        match config.budget_microusd {
            0 => "off".to_owned(),
            amount => format!(
                "{} (running agents can pass it)",
                lumen_orchestration::model::usd(amount)
            ),
        }
    );
    println!(
        "tests gate: {} ({})",
        if config.default_tests_gate {
            "on"
        } else {
            "off"
        },
        config.test_command.join(" ")
    );
    println!(
        "review gate: {}",
        if config.default_review_gate {
            "on"
        } else {
            "off"
        }
    );
    println!(
        "auto release: {}",
        if config.worker_auto_release {
            "on"
        } else {
            "off"
        }
    );
    println!(
        "coordinator approvals: {}",
        if config.coordinator_approvals {
            "on"
        } else {
            "off"
        }
    );
    println!(
        "coordinator agent: {}",
        agent_line(&config.coordinator_agent)
    );
    println!(
        "worker agent: {} ({})",
        agent_line(&config.worker_agent),
        config.worker_kind.label()
    );
    println!(
        "reviewer agent: {} ({})",
        agent_line(&config.reviewer_agent),
        config.reviewer_kind.label()
    );
    println!("coordinator prompt: {}", config.coordinator_prompt);
}

pub(crate) fn parse_on_off(raw: &str, flag: &str) -> Result<bool, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(invalid(format!("{flag} needs on or off"))),
    }
}

pub(crate) fn parse_kind(raw: &str, flag: &str) -> Result<AgentKind, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "command" => Ok(AgentKind::Command),
        "provider" => Ok(AgentKind::Provider),
        _ => Err(invalid(format!("{flag} needs command or provider"))),
    }
}

pub(crate) fn agent_config(program: &str, args: Option<&str>) -> AgentConfig {
    let args = args
        .map(|raw| raw.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    AgentConfig {
        program: program.to_owned(),
        args,
    }
}

pub(crate) fn agent_line(agent: &AgentConfig) -> String {
    if agent.args.is_empty() {
        agent.program.clone()
    } else {
        format!("{} {}", agent.program, agent.args.join(" "))
    }
}

pub(crate) fn cmd_serve(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    permit(dir, None, Action::Drive)?;
    let args = Args::parse(rest, &["--bind", "--port"], &["--json"])?;
    let bind = args.value("--bind").unwrap_or("127.0.0.1");
    let port = match args.value("--port") {
        Some(raw) => raw
            .parse::<u16>()
            .map_err(|_| invalid("--port needs a number"))?,
        None => 47_823,
    };
    let handle = server::start_server(dir, bind, port).map_err(runtime)?;
    let endpoint = lumen_orchestration::ApiEndpoint {
        url: handle.url(),
        token: handle.token.clone(),
    };
    if args.json() {
        print_json(&json!(endpoint))?;
    } else {
        println!("orchestration API listening on {}", handle.url());
        println!(
            "token written to {}",
            Store::new(dir).root().join("api.json").display()
        );
    }
    let _ = std::io::stdout().flush();
    // Serve until a termination signal; the endpoint file stays while this process runs and is
    // removed on the way out.
    lumen_core::shutdown::install();
    while !lumen_core::shutdown::requested() {
        std::thread::sleep(Duration::from_millis(200));
    }
    // What this server drives leaves with it.
    lumen_orchestration::quit::begin(dir).wait();
    handle.shutdown();
    Ok(0)
}

pub(crate) fn cmd_api(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &[], &["--json"])?;
    let store = Store::new(dir);
    let endpoint = store
        .read_api_endpoint()
        .ok_or_else(|| runtime("no orchestration API is running"))?;
    if args.json() {
        print_json(&json!(endpoint))?;
    } else {
        println!("{}", endpoint.url);
        println!("token: {}", endpoint.token);
    }
    Ok(0)
}

pub(crate) fn cmd_mcp(dir: &Path) -> Result<i32, CliError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    end_on_signal(dir);
    let served = mcp::serve(dir, stdin.lock(), &mut out);
    // What this server started leaves with it, also when its client goes away.
    lumen_orchestration::quit::begin(dir).wait();
    served.map_err(|err| runtime(format!("mcp: {err}")))?;
    Ok(0)
}

/// An amount in dollars as millionths.
fn dollars(raw: &str) -> Result<u64, CliError> {
    let wrong = || invalid("an amount in dollars, such as 5 or 2.50");
    let (whole, part) = raw.split_once('.').unwrap_or((raw, ""));
    if part.len() > 6 || !part.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(wrong());
    }
    let whole: u64 = whole.parse().map_err(|_| wrong())?;
    let part: u64 = format!("{part:0<6}").parse().map_err(|_| wrong())?;
    whole
        .checked_mul(1_000_000)
        .and_then(|micro| micro.checked_add(part))
        .ok_or_else(wrong)
}

/// `lumen orchestrate budget --add <dollars>`: a person lets a held run cost more.
pub(crate) fn cmd_budget(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--run", "--add"], &[])?;
    let amount = dollars(args.required("--add")?)?;
    let run_id = resolve_run_id(&Orchestrator::open(dir), args.value("--run"))?;
    permit_approval(dir, Some(&run_id), Action::Configure { grants: true }, true)?;
    Store::new(dir)
        .add_budget(&run_id, amount)
        .map_err(runtime)?;
    println!("added to the budget of {run_id}");
    Ok(0)
}
