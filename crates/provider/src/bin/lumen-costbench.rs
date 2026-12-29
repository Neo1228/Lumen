//! `lumen-costbench`: cost per successful task of the built-in agent. See
//! `docs/guide/evidence-and-costs.md`.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use lumen_provider::bench::{self, Arm, Cache, Options, Price};

const HELP: &str = "\
Measure cost per successful task of the built-in agent.

  lumen-costbench --fake
  lumen-costbench --base URL --model ID --confirm-spend [options]

Model
  --fake                 scripted local model; no network, no spend
  --base URL             OpenAI-compatible endpoint (its /v1 address)
  --key-env NAME         variable holding the API key [LUMEN_BENCH_API_KEY]
  --provider ID          catalog provider used for prices [openai]
  --model ID             baseline model; it is measured twice (A/A)
  --model-b ID           a second model to compare
  --explore-b ID         give the second arm this model for exploration subagents
  --price IN,CACHED,OUT  dollars per million tokens, instead of the catalog

Runs
  --tasks FILE           task list (JSON); the built-in set otherwise
  --repeats N            runs per task, arm and cache state [3]
  --cache cold|warm|both [both]
  --timeout SECONDS      per run [300]
  --allow-commands       let the model run commands and tasks use command checks
  --max-spend USD        stop starting runs after this spend [2]
  --confirm-spend        required for a real endpoint; refused when CI is set
  --out DIR              report folder [.local/costbench]
";

struct Args {
    options: Options,
    tasks: Option<PathBuf>,
    out: PathBuf,
    fake: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut fake = false;
    let mut confirm = false;
    let mut base = String::new();
    let mut key_env = "LUMEN_BENCH_API_KEY".to_owned();
    let mut provider = "openai".to_owned();
    let (mut model, mut model_b, mut explore_b) = (None, None, None);
    let mut price = None;
    let mut tasks = None;
    let mut repeats = 3;
    let mut caches = vec![Cache::Cold, Cache::Warm];
    let mut timeout = 300;
    let mut allow_commands = false;
    let mut max_spend = 2.0;
    let mut out = PathBuf::from(".local/costbench");
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "-h" | "--help" => return Ok(None),
            "--fake" => fake = true,
            "--confirm-spend" => confirm = true,
            "--allow-commands" => allow_commands = true,
            "--base" => base = value()?,
            "--key-env" => key_env = value()?,
            "--provider" => provider = value()?,
            "--model" => model = Some(value()?),
            "--model-b" => model_b = Some(value()?),
            "--explore-b" => explore_b = Some(value()?),
            "--price" => price = Some(parse_price(&value()?)?),
            "--tasks" => tasks = Some(PathBuf::from(value()?)),
            "--repeats" => repeats = number(&flag, &value()?)?,
            "--timeout" => timeout = number(&flag, &value()?)?,
            "--max-spend" => max_spend = number(&flag, &value()?)?,
            "--out" => out = PathBuf::from(value()?),
            "--cache" => {
                caches = match value()?.as_str() {
                    "cold" => vec![Cache::Cold],
                    "warm" => vec![Cache::Warm],
                    "both" => vec![Cache::Cold, Cache::Warm],
                    other => return Err(format!("unknown cache state {other}")),
                }
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let key = if fake {
        if !base.is_empty() {
            return Err("--fake and --base exclude each other".to_owned());
        }
        // Made-up prices, so that the fake run shows the cost columns.
        price.get_or_insert(Price {
            input: 1.0,
            cached_input: 0.1,
            output: 4.0,
        });
        String::new()
    } else {
        if base.is_empty() || model.is_none() {
            return Err("give --fake, or --base and --model".to_owned());
        }
        if lumen_common::proc::login_env::var_os("CI").is_some() {
            return Err("refusing to spend money in CI; use --fake".to_owned());
        }
        if !confirm {
            return Err("this calls a real model; add --confirm-spend".to_owned());
        }
        lumen_common::proc::login_env::var(&key_env).unwrap_or_default()
    };
    let model = model.unwrap_or_else(|| "fake-model".to_owned());
    let mut arms = vec![Arm {
        name: model.clone(),
        model: model.clone(),
        explore_model: None,
    }];
    if model_b.is_some() || explore_b.is_some() {
        let second = model_b.unwrap_or_else(|| model.clone());
        let name = explore_b.as_ref().map_or_else(
            || second.clone(),
            |explore| format!("{second} + explore {explore}"),
        );
        arms.push(Arm {
            name,
            model: second,
            explore_model: explore_b,
        });
    }
    Ok(Some(Args {
        options: Options {
            base,
            key,
            provider,
            arms,
            repeats,
            caches,
            timeout: Duration::from_secs(timeout),
            allow_commands,
            price,
            max_spend,
            work_dir: out.join("work"),
        },
        tasks,
        out,
        fake,
    }))
}

fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{flag}: {value} is not a number"))
}

fn parse_price(value: &str) -> Result<Price, String> {
    let parts: Vec<f64> = value
        .split(',')
        .map(|part| number("--price", part.trim()))
        .collect::<Result<_, _>>()?;
    match parts[..] {
        [input, cached_input, output] => Ok(Price {
            input,
            cached_input,
            output,
        }),
        _ => Err("--price takes three numbers: input,cached,output".to_owned()),
    }
}

fn execute(mut args: Args) -> Result<(), String> {
    let text = match &args.tasks {
        Some(path) => {
            std::fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?
        }
        None => bench::BUILTIN_TASKS.to_owned(),
    };
    let tasks = bench::parse_tasks(&text)?;
    std::fs::create_dir_all(&args.options.work_dir)
        .map_err(|err| format!("{}: {err}", args.options.work_dir.display()))?;
    // Commands and file tools need an absolute workspace.
    args.options.work_dir =
        std::path::absolute(&args.options.work_dir).map_err(|err| format!("work folder: {err}"))?;
    if args.fake {
        args.options.base =
            bench::serve_fake(tasks.clone()).map_err(|err| format!("fake model: {err}"))?;
    }
    let mut stderr = std::io::stderr();
    let records = bench::run(&args.options, &tasks, &mut |run| {
        let outcome = if run.success { "ok" } else { "failed" };
        let _ = writeln!(
            stderr,
            "{} {} {} #{}{}: {outcome}",
            run.arm,
            run.task,
            run.cache.as_str(),
            run.repeat + 1,
            if run.priming { " (priming)" } else { "" },
        );
    })?;
    let source = if args.fake {
        "Scripted local model with made-up prices: these numbers test the harness and say nothing \
         about any real model."
            .to_owned()
    } else {
        format!("Endpoint: {}.", args.options.base)
    };
    let heading = format!(
        "{source} {} tasks, {} repeats, timeout {} s.",
        tasks.len(),
        args.options.repeats,
        args.options.timeout.as_secs()
    );
    let report = bench::markdown(&heading, &records);
    let data = serde_json::json!({
        "runs": records,
        "summary": bench::summarize(&records),
    });
    let write = |name: &str, content: &str| {
        let path = args.out.join(name);
        std::fs::write(&path, content).map_err(|err| format!("{}: {err}", path.display()))
    };
    write("report.md", &report)?;
    write("report.json", &format!("{data:#}\n"))?;
    let _ = writeln!(std::io::stdout(), "{report}");
    Ok(())
}

fn main() -> ExitCode {
    let done = match parse(std::env::args().skip(1)) {
        Ok(Some(args)) => execute(args),
        Ok(None) => {
            let _ = write!(std::io::stdout(), "{HELP}");
            Ok(())
        }
        Err(err) => Err(format!("{err}\n\n{HELP}")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "lumen-costbench: {err}");
            ExitCode::FAILURE
        }
    }
}
