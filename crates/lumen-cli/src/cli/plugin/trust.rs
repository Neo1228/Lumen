//! Consent: trusting, enabling and disabling plugins.

use super::*;

/// Consent to the capabilities a plugin asks for.
pub(super) fn trust_plugin(parsed: &spec::Parsed, data: &Path) -> Result<i32, CliError> {
    let id = one(parsed, "trust", "<id>")?;
    let found = plugins::discover(&cwd()?, data);
    let plugin = find(&found, &id)?;
    match &plugin.v2 {
        Some(_) => {
            if !parsed.has("--yes") {
                print!("{}", inspect_text(plugin));
                return Err(CliError::approval_required(
                    "this plugin asks for the capabilities listed above; run again with --yes to consent",
                ));
            }
            // A new consent replaces what the person allowed before.
            approval::before(data, &plugin.key(), "trust")?;
            consent::grant_plugin(data, plugin).map_err(io_err)?;
        }
        None => plugins::set_trusted(data, &plugin.key(), true, &plugin.manifest_hash)
            .map_err(io_err)?,
    }
    println!("trusted {id}");
    Ok(0)
}

/// Withdraw the trust of one plugin, or with `all` every consent there is.
pub(super) fn untrust_plugin(parsed: &spec::Parsed, data: &Path) -> Result<i32, CliError> {
    let id = one(parsed, "untrust", "<id>")?;
    if id == "all" {
        approval::before_all(data, "untrust")?;
        consent::revoke_all(data).map_err(io_err)?;
    } else {
        let cwd = cwd()?;
        let key =
            plugins::named(data, &cwd, &plugins::discover(&cwd, data), &id).map_err(io_err)?;
        approval::before(data, &key, "untrust")?;
        plugins::set_trusted(data, &key, false, "").map_err(io_err)?;
        consent::revoke(data, &key).map_err(io_err)?;
    }
    println!("untrusted {id}");
    Ok(0)
}

/// Enable or disable; enabling an unapproved plugin needs its fingerprint.
pub(super) fn set_plugin_enabled(
    parsed: &spec::Parsed,
    data: &Path,
    sub: &str,
) -> Result<i32, CliError> {
    let id = one(parsed, sub, "<id>")?;
    let cwd = cwd()?;
    let found = plugins::discover(&cwd, data);
    let key = plugins::named(data, &cwd, &found, &id).map_err(io_err)?;
    if sub == "disable" {
        approval::before(data, &key, "disable")?;
    } else {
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
            plugins::set_trusted(data, &key, true, &plugin.manifest_hash).map_err(io_err)?;
        }
    }
    plugins::set_enabled(data, &key, sub == "enable").map_err(io_err)?;
    println!("{sub}d {id}");
    Ok(0)
}
