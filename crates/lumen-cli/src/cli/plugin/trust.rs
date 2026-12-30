//! Consent: trusting, enabling and disabling plugins.

use super::*;

/// Consent to the capabilities a plugin asks for.
pub(super) fn trust_plugin(parsed: &spec::Parsed, data: &Path) -> Result<i32, CliError> {
    let id = one(parsed, "trust", "<id>")?;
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
            consent::grant(&data, &v2.manifest, &plugin.manifest_hash, None).map_err(io_err)?;
        }
        None => plugins::set_trusted(&data, &id, true, &plugin.manifest_hash).map_err(io_err)?,
    }
    println!("trusted {id}");
    Ok(0)
}

/// Enable or disable; enabling an unapproved plugin needs its fingerprint.
pub(super) fn set_plugin_enabled(
    parsed: &spec::Parsed,
    data: &Path,
    sub: &str,
) -> Result<i32, CliError> {
    let id = one(parsed, sub, "<id>")?;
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
            plugins::set_trusted(&data, &id, true, &plugin.manifest_hash).map_err(io_err)?;
        }
    }
    plugins::set_enabled(&data, &id, sub == "enable").map_err(io_err)?;
    println!("{sub}d {id}");
    Ok(0)
}
