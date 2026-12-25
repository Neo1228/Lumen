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
use lumen_workspace::plugins::v2::sandbox;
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
    let Some(raw_sub) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen plugin <new|validate|pack|install|list|inspect|trust|untrust|enable|disable|update|uninstall|audit|logs|catalog|schema|api> [options]",
        ));
    };
    let sub = raw_sub;
    let mut full = vec!["plugin".to_owned()];
    full.extend(args.iter().cloned());
    let Some((command, used)) = spec::find(&full) else {
        return Err(invalid_argument(format!(
            "unknown plugin subcommand '{sub}'. Try: lumen help"
        )));
    };
    let mut parsed = spec::parse(command, &full[used..])?;
    if raw_sub == "catalog" && used >= 3 && args.len() >= 2 {
        let action = match args[1].as_str() {
            "remove" => "rm",
            other => other,
        };
        parsed.prepend_positional(action);
    }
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
                    super::json_result(
                        &json!({"id": id, "dir": parent.join(&id), "files": files})
                    )?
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
        "create" => {
            let target = parsed
                .positionals
                .first()
                .map(PathBuf::from)
                .or_else(|| parsed.value("--dir").map(PathBuf::from));
            let (parent, inferred_id) = match target {
                Some(path) if path.file_name().is_none() => (path, None),
                Some(path) if path.is_dir() => {
                    let empty =
                        std::fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_none());
                    if empty && parsed.value("--id").is_none() && parsed.value("--name").is_none() {
                        let inferred = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned());
                        let parent = path
                            .parent()
                            .map_or_else(cwd, |parent| Ok(parent.to_path_buf()))?;
                        let _ = std::fs::remove_dir(&path);
                        (parent, inferred)
                    } else {
                        (path, None)
                    }
                }
                Some(path) => {
                    let parent = path
                        .parent()
                        .map_or_else(cwd, |parent| Ok(parent.to_path_buf()))?;
                    let inferred = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned());
                    (parent, inferred)
                }
                None => (cwd()?, None),
            };
            let id = parsed
                .value("--id")
                .map(str::to_owned)
                .or(inferred_id)
                .or_else(|| parsed.value("--name").map(slug_id))
                .ok_or_else(|| {
                    invalid_argument("plugin create requires a target folder or --id")
                })?;
            let template = parsed.value("--template").unwrap_or("declarative");
            let profile = match template.to_ascii_lowercase().as_str() {
                "data" | "theme" | "themes" | "language" | "languages" | "icon-theme" => {
                    Profile::Data
                }
                "declarative" | "editor" | "component" | "components" | "panel"
                | "quick-command" => Profile::Declarative,
                "mcp" => Profile::Mcp,
                "command" | "worker" | "worker-panel" | "hook" | "trusted-worker" | "action" => {
                    Profile::Command
                }
                other => Profile::parse(other).ok_or_else(|| {
                    invalid_argument(format!("unknown plugin template '{template}'"))
                })?,
            };
            let files = devtools::scaffold(&parent, &id, profile).map_err(io_err)?;
            let dir = parent.join(&id);
            if json_out {
                println!(
                    "{}",
                    super::json_result(
                        &json!({"id": id, "dir": dir, "template": template, "files": files})
                    )?
                );
            } else {
                println!("created {} ({} profile)", dir.display(), profile.name());
                for file in files {
                    println!("  {file}");
                }
                println!("next: cd {} && lumen plugin validate", dir.display());
            }
            Ok(0)
        }
        "validate" => {
            let report = devtools::validate_dir(&folder()?);
            if json_out {
                println!("{}", super::json_result(&report_json(&report))?);
            } else {
                print!("{}", report.render());
            }
            Ok(if report.is_ok() { 0 } else { 2 })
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
                    super::json_result(
                        &json!({"path": packed.path, "files": packed.files, "bytes": packed.bytes, "content_hash": packed.content_hash})
                    )?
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
            let requested = one("<git URL | folder | .zip | catalog id>")?;
            let approved = parsed.value("--approve");
            // Catalog ids and `owner/repo[@ref]` shorthands resolve before direct source parsing.
            let catalog_id = requested.split('@').next().unwrap_or(&requested);
            let mut installed_from_catalog = None;
            // With no catalog added, what ships with Lumen stands in; a folder or URL the user
            // typed is never mistaken for one of its ids.
            let added = plugins::v2::catalog::load_sources(&data);
            let seed = (added.is_empty()
                && parsed.value("--catalog").is_none()
                && !Path::new(&requested).exists())
            .then(|| {
                (
                    plugins::v2::catalog::bundled_source(),
                    plugins::v2::catalog::bundled(),
                )
            });
            let catalogs: Vec<_> = added
                .into_iter()
                .filter(|source| {
                    parsed
                        .value("--catalog")
                        .is_none_or(|name| source.name.eq_ignore_ascii_case(name))
                })
                .filter_map(|source| {
                    let loaded =
                        plugins::v2::catalog::load_catalog(&lumen_state::PluginNet, &source)
                            .ok()?;
                    Some((source, loaded))
                })
                .chain(seed)
                .collect();
            let found = catalogs
                .into_iter()
                .find(|(_, catalog)| catalog.entries.iter().any(|entry| entry.id == catalog_id));
            if let Some((source, catalog)) = found {
                let Some(fingerprint) = approved else {
                    return Err(CliError::coded(
                        "approval_required",
                        "installing executable plugin code from a catalog needs --approve FINGERPRINT",
                    ));
                };
                if fingerprint.trim().is_empty() {
                    return Err(CliError::coded(
                        "approval_required",
                        "--approve needs the approved plugin fingerprint",
                    ));
                }
                let done = plugins::v2::catalog::install_entry(
                    &data,
                    &lumen_state::PluginNet,
                    &SystemGit,
                    &lumen_version(),
                    &catalog,
                    catalog_id,
                )
                .map_err(io_err)?;
                installed_from_catalog = Some((source.name.clone(), done));
            }
            let done = if let Some((_, done)) = installed_from_catalog {
                done
            } else {
                let source_text = if let Some((owner_repo, ref_part)) = requested.rsplit_once('@') {
                    if !owner_repo.starts_with("http://")
                        && !owner_repo.starts_with("https://")
                        && !owner_repo.starts_with("ssh://")
                        && !owner_repo.starts_with("git@")
                        && owner_repo.matches('/').count() == 1
                    {
                        format!("https://github.com/{owner_repo}#{ref_part}")
                    } else {
                        requested.clone()
                    }
                } else if requested.matches('/').count() == 1
                    && !requested.starts_with('.')
                    && !Path::new(&requested).exists()
                    && !requested.starts_with("http")
                    && !requested.starts_with("git@")
                {
                    format!("https://github.com/{requested}")
                } else {
                    requested.clone()
                };
                let source_text = match parsed.value("--ref") {
                    Some(reference)
                        if !source_text.contains('#') && source_text.contains("://") =>
                    {
                        format!("{source_text}#{reference}")
                    }
                    _ => source_text,
                };
                let source = Source::parse(&source_text).map_err(io_err)?;
                install::install(&data, &source, &SystemGit, &lumen_version()).map_err(io_err)?
            };
            if json_out {
                println!(
                    "{}",
                    super::json_result(
                        &json!({"id": done.id, "version": done.version, "dir": done.dir, "content_hash": done.content_hash, "replaced": done.replaced, "needs_consent": done.needs_consent})
                    )?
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
                println!(
                    "{}",
                    super::json_result(&Value::Array(found.iter().map(plugin_json).collect()))?
                );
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
                println!("{}", super::json_result(&plugin_json(plugin))?);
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
                        return Err(CliError::approval_required(
                            "this plugin asks for the capabilities listed above; run again with --yes to consent",
                        ));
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
            if sub == "enable" {
                let found = plugins::discover(&cwd()?, &data);
                if let Some(plugin) = found.iter().find(|plugin| plugin.id == id)
                    && plugin.v2.is_some()
                    && !plugin.trusted
                {
                    let Some(approve) = parsed.value("--approve") else {
                        return Err(CliError::coded(
                            "approval_required",
                            format!(
                                "plugin '{id}' needs approval before enabling: run lumen plugin trust {id} or pass --approve {}",
                                plugin.manifest_hash
                            ),
                        ));
                    };
                    if !approves(&plugin.manifest_hash, approve) {
                        return Err(CliError::coded(
                            "approval_required",
                            format!(
                                "--approve does not match the plugin fingerprint {}",
                                plugin.manifest_hash
                            ),
                        ));
                    }
                    plugins::set_trusted(&data, &id, true, &plugin.manifest_hash)
                        .map_err(io_err)?;
                }
            }
            plugins::set_enabled(&data, &id, sub == "enable").map_err(io_err)?;
            println!("{sub}d {id}");
            Ok(0)
        }
        "update" => update(&parsed, &data, json_out),
        "catalog" => catalog(&parsed, &data, json_out),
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
                        super::json_result(
                            &json!({"ts": entry.ts, "plugin": entry.plugin, "method": entry.method, "capability": entry.capability, "outcome": entry.outcome, "detail": entry.detail})
                        )?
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
        println!("{}", super::json_result(&Value::Array(rows))?);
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
    if let Some(catalog) = v2.provenance.as_ref().and_then(|p| p.catalog.as_deref()) {
        out.push_str(&format!("catalog: {catalog}\n"));
    }
    if summary.profile == Profile::Command {
        let granted = v2.granted();
        out.push_str(&format!(
            "sandbox: {}\n",
            sandbox::consent_line(&granted, &sandbox::detect())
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

fn catalog(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    use plugins::v2::catalog::{self as cat, Catalog, CatalogSource, EntrySource};
    let net = lumen_state::PluginNet;
    let mut words = parsed.positionals.iter().map(String::as_str);
    let Some(action) = words.next() else {
        return Err(invalid_argument(
            "usage: lumen plugin catalog <list|add|remove|search|install|sign> [args]",
        ));
    };
    let rest: Vec<&str> = words.collect();
    let wanted = parsed.value("--catalog");
    let sources = || -> Vec<CatalogSource> {
        cat::load_sources(data)
            .into_iter()
            .filter(|source| wanted.is_none_or(|name| source.name.eq_ignore_ascii_case(name)))
            .collect()
    };
    let load_all = || -> Vec<(CatalogSource, Result<Catalog, String>)> {
        // With no catalog added, what ships with Lumen stands in.
        if cat::load_sources(data).is_empty() && parsed.value("--catalog").is_none() {
            return vec![(cat::bundled_source(), Ok(cat::bundled()))];
        }
        sources()
            .into_iter()
            .map(|source| {
                let loaded = cat::load_catalog(&net, &source);
                (source, loaded)
            })
            .collect()
    };
    match action {
        "add" => {
            let (name, location) = match rest.as_slice() {
                [name, location] => ((*name).to_owned(), (*location).to_owned()),
                [source] => {
                    let location = if source.starts_with("http://")
                        || source.starts_with("https://")
                        || source.starts_with("git@")
                        || source.starts_with("file://")
                    {
                        (*source).to_owned()
                    } else if source.matches('/').count() == 1 && !Path::new(source).exists() {
                        format!("https://github.com/{source}")
                    } else {
                        (*source).to_owned()
                    };
                    let name = source
                        .trim_end_matches('/')
                        .rsplit(['/', ':'])
                        .next()
                        .unwrap_or("catalog")
                        .trim_end_matches(".git")
                        .to_owned();
                    (
                        if name.is_empty() {
                            "catalog".to_owned()
                        } else {
                            name
                        },
                        location,
                    )
                }
                _ => {
                    return Err(invalid_argument(
                        "usage: lumen plugin catalog add <ownerrepo|git-url> --approve APPROVE [--ref REF]",
                    ));
                }
            };
            let approved = parsed.value("--approve").ok_or_else(|| {
                invalid_argument("plugin catalog add needs --approve (explicit user approval)")
            })?;
            if approved.trim().is_empty()
                || matches!(approved.to_ascii_lowercase().as_str(), "no" | "false" | "0")
            {
                return Err(invalid_argument("plugin catalog add was not approved"));
            }
            let name = if let Some(explicit) = parsed.value("--catalog") {
                explicit.to_owned()
            } else {
                name
            };
            cat::add_source(
                data,
                CatalogSource {
                    name: name.clone(),
                    location,
                    key: parsed.value("--key").map(str::to_owned),
                },
            )
            .map_err(io_err)?;
            println!("added catalog {name}");
            Ok(0)
        }
        "remove" | "rm" => {
            let [name] = rest.as_slice() else {
                return Err(invalid_argument("usage: lumen plugin catalog rm <name>"));
            };
            cat::remove_source(data, name).map_err(io_err)?;
            println!("removed catalog {name}");
            Ok(0)
        }
        "list" | "search" => {
            let query = rest.join(" ");
            let mut rows = Vec::new();
            let mut failed = false;
            for (source, loaded) in load_all() {
                match loaded {
                    Ok(catalog) => {
                        for entry in catalog.search(&query) {
                            rows.push(json!({
                                "catalog": source.name, "trust": catalog.trust.label(), "id": entry.id,
                                "name": entry.name, "version": entry.version, "author": entry.author,
                                "description": entry.description, "capabilities": entry.capabilities,
                                "source": match &entry.source {
                                    EntrySource::Archive { url, .. } | EntrySource::Git { url, .. } => url,
                                    EntrySource::Bundled { .. } => "bundled",
                                },
                            }));
                        }
                    }
                    Err(err) => {
                        failed = true;
                        eprintln!("catalog {}: {err}", source.name);
                    }
                }
            }
            if json_out {
                println!("{}", super::json_result(&Value::Array(rows))?);
            } else if rows.is_empty() {
                println!("no plugins found");
            } else {
                for row in &rows {
                    println!(
                        "{}  {}  {}  [{} / {}]  {}",
                        row["id"].as_str().unwrap_or_default(),
                        row["version"].as_str().unwrap_or_default(),
                        row["name"].as_str().unwrap_or_default(),
                        row["catalog"].as_str().unwrap_or_default(),
                        row["trust"].as_str().unwrap_or_default(),
                        row["description"].as_str().unwrap_or_default(),
                    );
                }
            }
            Ok(i32::from(failed))
        }
        "install" => {
            let [id] = rest.as_slice() else {
                return Err(invalid_argument(
                    "usage: lumen plugin catalog install <id> [--catalog NAME]",
                ));
            };
            for (source, loaded) in load_all() {
                let Ok(catalog) = loaded else {
                    continue;
                };
                if !catalog.entries.iter().any(|entry| entry.id == *id) {
                    continue;
                }
                let done =
                    cat::install_entry(data, &net, &SystemGit, &lumen_version(), &catalog, id)
                        .map_err(io_err)?;
                if json_out {
                    println!(
                        "{}",
                        super::json_result(
                            &json!({"id": done.id, "version": done.version, "catalog": source.name, "trust": catalog.trust.label(), "needs_consent": done.needs_consent})
                        )?
                    );
                } else {
                    println!(
                        "installed {} {} from {} ({})",
                        done.id,
                        done.version,
                        source.name,
                        catalog.trust.label()
                    );
                    if done.needs_consent {
                        println!(
                            "it does nothing until you consent: lumen plugin trust {}",
                            done.id
                        );
                    }
                }
                return Ok(0);
            }
            Err(io_err(format!("no catalog lists \"{id}\"")))
        }
        "sign" => {
            let [file] = rest.as_slice() else {
                return Err(invalid_argument(
                    "usage: lumen plugin catalog sign <index.json> --seed HEX [--out FILE]",
                ));
            };
            let seed = parsed
                .value("--seed")
                .ok_or_else(|| invalid_argument("sign needs --seed (64 hex characters)"))?;
            let bytes: Vec<u8> = (0..seed.len())
                .step_by(2)
                .map(|at| {
                    seed.get(at..at + 2)
                        .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                })
                .collect::<Option<_>>()
                .filter(|bytes: &Vec<u8>| bytes.len() == 32)
                .ok_or_else(|| invalid_argument("--seed is 64 hex characters"))?;
            let mut array = [0u8; 32];
            array.copy_from_slice(&bytes);
            let text = std::fs::read_to_string(file).map_err(io_err)?;
            let value: Value = serde_json::from_str(&text).map_err(io_err)?;
            cat::parse_index(text.as_bytes(), None).map_err(io_err)?;
            let signed = cat::sign_index(&value, array).map_err(io_err)?;
            let out = parsed.value("--out").unwrap_or(file);
            std::fs::write(out, serde_json::to_string_pretty(&signed).map_err(io_err)?)
                .map_err(io_err)?;
            println!("signed {out}\npublic key {}", cat::public_key_hex(array));
            Ok(0)
        }
        other => Err(invalid_argument(format!(
            "unknown catalog action '{other}'"
        ))),
    }
}

fn slug_id(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "plugin".to_owned()
    } else {
        out
    }
}

/// Whether `approve` names the plugin fingerprint: all of it, or a prefix long enough that an
/// empty or mistyped variable cannot match.
fn approves(hash: &str, approve: &str) -> bool {
    approve == hash || (approve.len() >= 8 && hash.starts_with(approve))
}

#[cfg(test)]
mod approval_tests {
    use super::approves;

    #[test]
    fn an_empty_or_short_fingerprint_approves_nothing() {
        let hash = "0123456789abcdef";
        assert!(!approves(hash, ""));
        assert!(!approves(hash, "0"));
        assert!(approves(hash, "01234567"));
        assert!(approves(hash, hash));
    }
}
