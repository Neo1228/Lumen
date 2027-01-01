//! `lumen plugin catalog`: add, list, search, install from and sign catalogs.

use super::*;

pub(super) fn catalog(parsed: &spec::Parsed, data: &Path, json_out: bool) -> Result<i32, CliError> {
    let mut words = parsed.positionals.iter().map(String::as_str);
    let Some(action) = words.next() else {
        return Err(invalid_argument(
            "usage: lumen plugin catalog <list|add|remove|search|install|sign> [args]",
        ));
    };
    let rest: Vec<&str> = words.collect();
    match action {
        "add" => add_catalog(parsed, data, &rest),
        "remove" | "rm" => {
            let [name] = rest.as_slice() else {
                return Err(invalid_argument("usage: lumen plugin catalog rm <name>"));
            };
            plugins::v2::catalog::remove_source(data, name).map_err(io_err)?;
            println!("removed catalog {name}");
            Ok(0)
        }
        "list" | "search" => search_catalogs(parsed, data, &rest, json_out),
        "install" => install_from_catalog(parsed, data, &rest, json_out),
        "sign" => sign_catalog(parsed, &rest),
        other => Err(invalid_argument(format!(
            "unknown catalog action '{other}'"
        ))),
    }
}

/// Each catalog the request names, with what loading it gave.
pub(super) fn loaded_catalogs(
    parsed: &spec::Parsed,
    data: &Path,
) -> Vec<(
    plugins::v2::catalog::CatalogSource,
    Result<plugins::v2::catalog::Catalog, String>,
)> {
    use plugins::v2::catalog as cat;
    let wanted = parsed.value("--catalog");
    // With no catalog added, what ships with Lumen stands in.
    if cat::load_sources(data).is_empty() && parsed.value("--catalog").is_none() {
        return vec![(cat::bundled_source(), Ok(cat::bundled()))];
    }
    cat::load_sources(data)
        .into_iter()
        .filter(|source| wanted.is_none_or(|name| source.name.eq_ignore_ascii_case(name)))
        .map(|source| {
            let loaded = cat::load_catalog(&lumen_state::PluginNet, &source);
            (source, loaded)
        })
        .collect()
}

/// Add a catalog, which needs the user's approval.
pub(super) fn add_catalog(
    parsed: &spec::Parsed,
    data: &Path,
    rest: &[&str],
) -> Result<i32, CliError> {
    use plugins::v2::catalog as cat;
    use plugins::v2::catalog::CatalogSource;
    let (name, location) = match rest {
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

/// List or search what the catalogs offer.
pub(super) fn search_catalogs(
    parsed: &spec::Parsed,
    data: &Path,
    rest: &[&str],
    json_out: bool,
) -> Result<i32, CliError> {
    use plugins::v2::catalog::EntrySource;
    let query = rest.join(" ");
    let mut rows = Vec::new();
    let mut failed = false;
    for (source, loaded) in loaded_catalogs(parsed, data) {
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
        println!("{}", super::super::json_result(&Value::Array(rows))?);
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

/// Install an entry of a catalog.
pub(super) fn install_from_catalog(
    parsed: &spec::Parsed,
    data: &Path,
    rest: &[&str],
    json_out: bool,
) -> Result<i32, CliError> {
    use plugins::v2::catalog as cat;
    let [id] = rest else {
        return Err(invalid_argument(
            "usage: lumen plugin catalog install <id> [--catalog NAME]",
        ));
    };
    for (source, loaded) in loaded_catalogs(parsed, data) {
        let Ok(catalog) = loaded else {
            continue;
        };
        if !catalog.entries.iter().any(|entry| entry.id == *id) {
            continue;
        }
        approval::before(data, &PluginKey::data(id), "install")?;
        let done = cat::install_entry(
            data,
            &lumen_state::PluginNet,
            &SystemGit,
            &lumen_version(),
            &catalog,
            id,
        )
        .map_err(io_err)?;
        if json_out {
            println!(
                "{}",
                super::super::json_result(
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

/// Sign a catalog index with a seed.
pub(super) fn sign_catalog(parsed: &spec::Parsed, rest: &[&str]) -> Result<i32, CliError> {
    use plugins::v2::catalog as cat;
    let [file] = rest else {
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
    std::fs::write(out, serde_json::to_string_pretty(&signed).map_err(io_err)?).map_err(io_err)?;
    println!("signed {out}\npublic key {}", cat::public_key_hex(array));
    Ok(0)
}
