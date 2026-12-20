//! `lumen plugin ...`: author, validate, pack, install and manage plugins without the GUI.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use lumen_workspace::plugins::v2::audit::Audit;
use lumen_workspace::plugins::v2::consent;
use lumen_workspace::plugins::v2::devtools::{self, Report};
use lumen_workspace::plugins::v2::install::{self, Source, SystemGit, UpdateStatus};
use lumen_workspace::plugins::v2::process::log_path;
use lumen_workspace::plugins::v2::profile::Profile;
use lumen_workspace::plugins::v2::registry::summarize;
use lumen_workspace::plugins::v2::schema;
use lumen_workspace::plugins::v2::semver::Version;
use lumen_workspace::plugins::{self, Plugin};

use super::{invalid_argument, spec};
use crate::error::CliError;

fn data_dir_of(data_dir: Option<&Path>) -> PathBuf {
    data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

fn lumen_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| Version::new(0, 0, 0))
}

fn cwd() -> Result<PathBuf, CliError> {
    std::env::current_dir()
        .map_err(|err| format!("error: io: could not determine current directory: {err}").into())
}

fn io_err(message: impl std::fmt::Display) -> CliError {
    CliError::from(format!("error: plugin: {message}"))
}

pub(super) fn run_plugin(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen plugin <new|validate|pack|install|list|inspect|trust|untrust|enable|disable|update|uninstall|audit|logs|schema|api> [options]",
        ));
    };
    let key = vec!["plugin".to_owned(), sub.to_owned()];
    let Some((command, _)) = spec::find(&key) else {
        return Err(invalid_argument(format!(
            "unknown plugin subcommand '{sub}'. Try: lumen help"
        )));
    };
    let parsed = spec::parse(command, &args[1..])?;
    let json_out = parsed.has("--json");
    let one = |what: &str| -> Result<String, CliError> {
        match parsed.positionals.as_slice() {
            [only] => Ok(only.clone()),
            [] => Err(invalid_argument(format!("plugin {sub} requires {what}"))),
            _ => Err(invalid_argument(format!("plugin {sub} takes one {what}"))),
        }
    };
    let folder = || -> Result<PathBuf, CliError> {
        match parsed.positionals.as_slice() {
            [] => cwd(),
            [only] => Ok(PathBuf::from(only)),
            _ => Err(invalid_argument(format!("plugin {sub} takes one folder"))),
        }
    };
    let data = data_dir_of(data_dir);
    match sub {
        "new" => {
            let id = one("<id>")?;
            let profile_name = parsed.value("--profile").unwrap_or("declarative");
            let profile = Profile::parse(profile_name).ok_or_else(|| {
                invalid_argument(format!(
                    "--profile must be data, declarative, mcp or command, not '{profile_name}'"
                ))
            })?;
            let parent = parsed
                .value("--dir")
                .map_or_else(cwd, |dir| Ok(PathBuf::from(dir)))?;
            let files = devtools::scaffold(&parent, &id, profile).map_err(io_err)?;
            if json_out {
                println!(
                    "{}",
                    json!({"id": id, "dir": parent.join(&id), "files": files})
                );
            } else {
                println!(
                    "created {} ({} profile)",
                    parent.join(&id).display(),
                    profile.name()
                );
                for file in files {
                    println!("  {file}");
                }
                println!("next: cd {id} && lumen plugin validate");
            }
            Ok(0)
        }
        "validate" => {
            let report = devtools::validate_dir(&folder()?);
            if json_out {
                println!("{}", report_json(&report));
            } else {
                print!("{}", report.render());
            }
            Ok(i32::from(!report.is_ok()))
        }
        "pack" => {
            let out = parsed.value("--out").map_or_else(
                || folder().map(|dir| dir.join("dist")),
                |dir| Ok(PathBuf::from(dir)),
            )?;
            let packed = devtools::pack(&folder()?, &out).map_err(io_err)?;
            if json_out {
                println!(
                    "{}",
                    json!({"path": packed.path, "files": packed.files, "bytes": packed.bytes, "content_hash": packed.content_hash})
                );
            } else {
                println!(
                    "packed {} files into {} ({} bytes)\ncontent hash {}",
                    packed.files,
                    packed.path.display(),
                    packed.bytes,
                    packed.content_hash
                );
            }
            Ok(0)
        }
        "install" => {
            let source = Source::parse(&one("<git URL | folder | .zip>")?).map_err(io_err)?;
            let done =
                install::install(&data, &source, &SystemGit, &lumen_version()).map_err(io_err)?;
            if json_out {
                println!(
                    "{}",
                    json!({"id": done.id, "version": done.version, "dir": done.dir, "content_hash": done.content_hash, "replaced": done.replaced, "needs_consent": done.needs_consent})
                );
            } else {
                println!(
                    "installed {} {} in {}",
                    done.id,
                    done.version,
                    done.dir.display()
                );
                if done.needs_consent {
                    println!(
                        "it does nothing until you consent: lumen plugin trust {}",
                        done.id
                    );
                }
            }
            Ok(0)
        }
        "list" => {
            let found = plugins::discover(&cwd()?, &data);
            if json_out {
                println!("{}", Value::Array(found.iter().map(plugin_json).collect()));
            } else if found.is_empty() {
                println!("no plugins");
            } else {
                for plugin in &found {
                    println!("{}", plugin_line(plugin));
                }
            }
            Ok(0)
        }
        "inspect" => {
            let id = one("<id>")?;
            let found = plugins::discover(&cwd()?, &data);
            let plugin = find(&found, &id)?;
            if json_out {
                println!("{}", plugin_json(plugin));
            } else {
                print!("{}", inspect_text(plugin));
            }
            Ok(0)
        }
        "trust" => {
            let id = one("<id>")?;
            let found = plugins::discover(&cwd()?, &data);
            let plugin = find(&found, &id)?;
            match &plugin.v2 {
                Some(v2) => {
                    if !parsed.has("--yes") {
                        print!("{}", inspect_text(plugin));
                        println!(
                            "\nthis plugin will be allowed everything listed above; run again with --yes to consent"
                        );
                        return Ok(1);
                    }
                    consent::grant(&data, &v2.manifest, &plugin.manifest_hash, None)
                        .map_err(io_err)?;
                }
                None => {
                    plugins::set_trusted(&data, &id, true, &plugin.manifest_hash).map_err(io_err)?
                }
            }
            println!("trusted {id}");
            Ok(0)
        }
        "untrust" => {
            let id = one("<id>")?;
            plugins::set_trusted(&data, &id, false, "").map_err(io_err)?;
            consent::revoke(&data, &id).map_err(io_err)?;
            println!("untrusted {id}");
            Ok(0)
        }
        "enable" | "disable" => {
            let id = one("<id>")?;
            plugins::set_enabled(&data, &id, sub == "enable").map_err(io_err)?;
            println!("{sub}d {id}");
            Ok(0)
        }
        "update" => update(&parsed, &data, json_out),
        "uninstall" => {
            let id = one("<id>")?;
            install::uninstall(&data, &id, parsed.has("--keep-data")).map_err(io_err)?;
            println!("uninstalled {id}");
            Ok(0)
        }
        "audit" => {
            let limit = parsed.value("--limit").map_or(Ok(50), |text| {
                text.parse::<usize>()
                    .map_err(|_bad| invalid_argument("--limit takes a number"))
            })?;
            let id = parsed.positionals.first().map(String::as_str);
            let entries = Audit::new(&data.join("plugins")).tail(id, limit);
            for entry in &entries {
                if json_out {
                    println!(
                        "{}",
                        json!({"ts": entry.ts, "plugin": entry.plugin, "method": entry.method, "capability": entry.capability, "outcome": entry.outcome, "detail": entry.detail})
                    );
                } else {
                    println!(
                        "{}  {}  {}  {}  {}  {}",
                        entry.ts,
                        entry.plugin,
                        entry.outcome,
                        entry.method,
                        entry.capability.as_deref().unwrap_or("-"),
                        entry.detail
                    );
                }
            }
            if entries.is_empty() && !json_out {
                println!("no audit entries");
            }
            Ok(0)
        }
        "logs" => {
            let id = one("<id>")?;
            let text = std::fs::read_to_string(log_path(&data, &id)).unwrap_or_default();
            let lines: Vec<&str> = text.lines().collect();
            let skip = lines.len().saturating_sub(200);
            for line in &lines[skip..] {
                println!("{line}");
            }
            Ok(0)
        }
        "schema" => {
            print!("{}", schema::manifest_schema_text());
            Ok(0)
        }
        "api" => {
            print!("{}", schema::host_api_table());
            Ok(0)
        }
        _ => Err(invalid_argument(format!(
            "unknown plugin subcommand '{sub}'"
        ))),
    }
}

fn update(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let ids: Vec<String> = match parsed.positionals.as_slice() {
        [] => plugins::v2::lock::load(data).into_keys().collect(),
        [one] => vec![one.clone()],
        _ => return Err(invalid_argument("plugin update takes at most one id")),
    };
    let mut rows = Vec::new();
    let mut failed = false;
    for id in ids {
        let row = if parsed.has("--check") {
            match install::check_update(data, &id, &SystemGit) {
                Ok(UpdateStatus::UpToDate) => json!({"id": id, "status": "up-to-date"}),
                Ok(UpdateStatus::Available { installed, latest }) => {
                    json!({"id": id, "status": "available", "installed": installed, "latest": latest})
                }
                Ok(UpdateStatus::Unknown(why)) => {
                    json!({"id": id, "status": "unknown", "reason": why})
                }
                Err(err) => {
                    failed = true;
                    json!({"id": id, "status": "error", "error": err})
                }
            }
        } else {
            match install::update(data, &id, &SystemGit, &lumen_version()) {
                Ok(done) => {
                    json!({"id": id, "status": "updated", "version": done.version, "replaced": done.replaced, "needs_consent": done.needs_consent})
                }
                Err(err) => {
                    failed = true;
                    json!({"id": id, "status": "error", "error": err})
                }
            }
        };
        rows.push(row);
    }
    if json_out {
        println!("{}", Value::Array(rows));
    } else if rows.is_empty() {
        println!("no installed plugins");
    } else {
        for row in &rows {
            println!(
                "{}: {}{}",
                row["id"].as_str().unwrap_or("?"),
                row["status"].as_str().unwrap_or("?"),
                row["error"]
                    .as_str()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default()
            );
        }
    }
    Ok(i32::from(failed))
}

fn find<'a>(found: &'a [Plugin], id: &str) -> Result<&'a Plugin, CliError> {
    found.iter().find(|plugin| plugin.id == id).ok_or_else(|| {
        CliError::from(format!(
            "error: not_found: no plugin '{id}' (try: lumen plugin list)"
        ))
    })
}

fn state_word(plugin: &Plugin) -> &'static str {
    match (plugin.trusted, plugin.changed, plugin.enabled) {
        (_, _, false) => "disabled",
        (_, true, _) => "changed",
        (true, _, true) => "active",
        (false, _, true) => "needs consent",
    }
}

fn plugin_line(plugin: &Plugin) -> String {
    let format = if plugin.v2.is_some() { "v2" } else { "v1" };
    let profile = plugin
        .v2
        .as_ref()
        .map_or("-", |v2| v2.manifest.profile.name());
    format!(
        "{:<24} {:<8} {:<5} {:<11} {:<14} {}",
        plugin.id,
        plugin.manifest.version,
        format,
        profile,
        state_word(plugin),
        plugin.source
    )
}

fn plugin_json(plugin: &Plugin) -> Value {
    let mut row = json!({
        "id": plugin.id, "name": plugin.manifest.name, "version": plugin.manifest.version, "source": plugin.source,
        "format": if plugin.v2.is_some() { 2 } else { 1 }, "state": state_word(plugin), "enabled": plugin.enabled, "trusted": plugin.trusted,
        "content_hash": plugin.manifest_hash, "dir": plugin.dir,
    });
    if let Some(v2) = &plugin.v2 {
        let summary = summarize(v2);
        row["profile"] = json!(v2.manifest.profile.name());
        row["capabilities"] = json!(
            summary
                .capabilities
                .iter()
                .map(|c| json!({"kind": c.kind, "scope": c.scope, "granted": c.granted}))
                .collect::<Vec<_>>()
        );
        row["contributions"] = json!(
            summary
                .contributions
                .iter()
                .map(|(point, n)| json!({"point": point, "count": n}))
                .collect::<Vec<_>>()
        );
        row["provenance"] = v2.provenance.as_ref().map_or(Value::Null, |p| json!({"kind": p.kind.name(), "origin": p.origin, "commit": p.commit, "reference": p.reference}));
    }
    row
}

fn inspect_text(plugin: &Plugin) -> String {
    let mut out = format!(
        "{} {} ({})\n{}\n",
        plugin.manifest.name, plugin.manifest.version, plugin.id, plugin.manifest.description
    );
    let Some(v2) = &plugin.v2 else {
        out.push_str(&format!("format 1 plugin, {}\n", state_word(plugin)));
        return out;
    };
    let summary = summarize(v2);
    out.push_str(&format!(
        "profile: {}\nstate: {}\n",
        summary.profile_line,
        state_word(plugin)
    ));
    if let Some(p) = &v2.provenance {
        out.push_str(&format!(
            "source: {} {}{}\n",
            p.kind.name(),
            p.origin,
            p.commit
                .as_deref()
                .map(|c| format!(" @ {c}"))
                .unwrap_or_default()
        ));
    }
    out.push_str("permissions:\n");
    if summary.capabilities.is_empty() {
        out.push_str("  none\n");
    }
    for row in &summary.capabilities {
        let scope = if row.scope.is_empty() {
            String::new()
        } else {
            format!(" [{}]", row.scope)
        };
        out.push_str(&format!(
            "  {}{} {}{}: {}\n",
            if row.sensitive { "! " } else { "" },
            row.kind,
            if row.granted { "(granted)" } else { "" },
            scope,
            row.description
        ));
    }
    out.push_str("contributes:");
    for (point, count) in &summary.contributions {
        out.push_str(&format!(" {point}={count}"));
    }
    out.push('\n');
    for warning in &summary.warnings {
        out.push_str(&format!("note: {warning}\n"));
    }
    out
}

fn report_json(report: &Report) -> Value {
    json!({
        "ok": report.is_ok(),
        "id": report.manifest.as_ref().map(|m| m.id.clone()),
        "version": report.manifest.as_ref().map(|m| m.version.to_string()),
        "profile": report.manifest.as_ref().map(|m| m.profile.name()),
        "files": report.files, "errors": report.errors, "warnings": report.warnings,
    })
}
