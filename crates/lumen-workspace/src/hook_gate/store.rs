//! The memory of which workspaces had trusted gates, kept in two copies so damage stays closed.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

/// Which workspaces have trusted gates, in the data directory.
pub const GATE_STORE: &str = "hook-gates.json";

/// Second copy of [`GATE_STORE`], so one damaged file forgets nothing.
pub const GATE_STORE_BACKUP: &str = "hook-gates.backup.json";

const GATE_STORE_LOCK: &str = "hook-gates.lock";

const GATE_STORE_WAIT: Duration = Duration::from_secs(5);

fn marker_key(cwd: &Path) -> String {
    lumen_common::paths::canonicalize(cwd)
        .unwrap_or_else(|_| cwd.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

type Markers = serde_json::Map<String, Value>;

/// One copy of the store with whether every running watch knows it; `Ok(None)` when it was never
/// written.
fn read_store(path: &Path) -> Result<Option<(Markers, bool)>, ()> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let sound = lumen_common::guarded::agrees(path, Some(text.as_bytes()));
            serde_json::from_str(&text)
                .map(|store| Some((store, sound)))
                .map_err(|_damage| ())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// The folders with trusted gates, and whether no running watch sees a change in what they were
/// read from. `Err` when the store exists and neither copy can be read.
fn markers(data_dir: &Path) -> Result<(Markers, bool), ()> {
    let path = data_dir.join(GATE_STORE);
    let primary = read_store(&path);
    if let Ok(Some(store)) = primary {
        return Ok(store);
    }
    // A first copy that was there before and is missing or damaged now is a change too.
    let known = lumen_common::guarded::agrees(&path, None);
    let backup = data_dir.join(GATE_STORE_BACKUP);
    match (primary, read_store(&backup)) {
        (_, Ok(Some((store, sound)))) => Ok((store, sound && known)),
        (Ok(None), Ok(None)) => {
            let sound = known && lumen_common::guarded::agrees(&backup, None);
            Ok((Markers::new(), sound))
        }
        _ => Err(()),
    }
}

/// Whether `cwd` had trusted gates. A damaged memory says yes: it may not open anything.
pub(super) fn marked(data_dir: &Path, cwd: &Path) -> bool {
    markers(data_dir).map_or(true, |(store, _)| store.contains_key(&marker_key(cwd)))
}

/// Remember (or forget) that `cwd` has trusted gates. A store that cannot be read is left alone,
/// which keeps every folder closed until the user deletes it.
pub(crate) fn remember(data_dir: &Path, cwd: &Path, has_gates: bool) {
    let key = marker_key(cwd);
    if markers(data_dir).is_ok_and(|(store, _)| store.contains_key(&key) == has_gates) {
        return;
    }
    let Ok(_lock) =
        lumen_common::fslock::lock_file(&data_dir.join(GATE_STORE_LOCK), GATE_STORE_WAIT)
    else {
        return;
    };
    let Ok((mut store, sound)) = markers(data_dir) else {
        return;
    };
    if has_gates {
        store.insert(key, Value::Bool(true));
    } else {
        store.remove(&key);
    }
    let text = Value::Object(store).to_string();
    for name in [GATE_STORE, GATE_STORE_BACKUP] {
        let path = data_dir.join(name);
        // A marker that cannot be saved only loses the fail-closed memory, never adds a
        // permission.
        let _ = lumen_common::guarded::write(&path, text.as_bytes(), sound, || {
            lumen_core::fsutil::write_private(&path, &text)
        });
    }
}
