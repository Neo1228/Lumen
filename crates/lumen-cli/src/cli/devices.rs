//! `lumen pair`: pair phones with the running companion server and revoke them.

use std::path::Path;

use lumen_companion::pwa;
use serde_json::{Value, json};

use super::groups::{Out, needed};
use super::{invalid_argument, spec};
use crate::error::CliError;

pub(super) fn run(sub: &str, parsed: &spec::Parsed, dir: &Path, out: Out) -> Result<i32, CliError> {
    match sub {
        "new" => {
            let (code, url) =
                pwa::issue_pairing_code(dir).map_err(|err| CliError::coded("unavailable", err))?;
            out.emit(&json!({"code": code, "pair_url": url}), || {
                println!("Pair URL: {url}");
                println!(
                    "Pairing code: {code} (works once, for {} minutes)",
                    pwa::PAIRING_TTL_MINUTES
                );
            })
        }
        "devices" => {
            let rows: Vec<Value> = pwa::list_paired_devices(dir)
                .into_iter()
                .map(|device| {
                    json!({
                        "id": device.id, "name": device.name,
                        "created": device.created_unix, "last_seen": device.last_seen_unix,
                    })
                })
                .collect();
            out.emit(&json!({"devices": rows}), || {
                if rows.is_empty() {
                    println!("no paired devices");
                }
                for row in &rows {
                    println!(
                        "{}  {}",
                        row["id"].as_str().unwrap_or(""),
                        row["name"].as_str().unwrap_or("")
                    );
                }
            })
        }
        "revoke" => {
            let id = match parsed.positionals.first() {
                Some(id) => id.as_str(),
                None => needed(parsed, "--device", "pair revoke")?,
            };
            let removed =
                pwa::revoke_paired_device(dir, id).map_err(|err| CliError::coded("io", err))?;
            if !removed {
                return Err(CliError::coded(
                    "not_found",
                    format!("no paired device '{id}'; see `lumen pair devices`"),
                ));
            }
            out.emit(&json!({"revoked": id}), || println!("revoked {id}"))
        }
        other => Err(invalid_argument(format!(
            "unknown pair subcommand '{other}'"
        ))),
    }
}
