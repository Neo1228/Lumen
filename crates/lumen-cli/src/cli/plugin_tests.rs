//! `lumen plugin ...` end to end through the real dispatcher, in temporary folders.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::run_with_data_dir;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "lumen-cli-plugin-{tag}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        assert!(std::fs::create_dir_all(&path).is_ok());
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&str], data: &Path) -> Result<i32, String> {
    let args: Vec<String> = args.iter().map(|part| (*part).to_owned()).collect();
    run_with_data_dir(&args, Some(data)).map_err(|err| err.to_string())
}

#[test]
fn new_validate_pack_install_trust_and_remove() {
    let root = Dir::new("flow");
    let (data, work) = (root.0.join("data"), root.0.join("work"));
    assert!(std::fs::create_dir_all(&work).is_ok());
    let w = work.display().to_string();
    assert_eq!(
        run(
            &[
                "plugin",
                "new",
                "tools-pack",
                "--profile",
                "declarative",
                "--dir",
                &w
            ],
            &data
        ),
        Ok(0)
    );
    let folder = work.join("tools-pack").display().to_string();
    assert_eq!(run(&["plugin", "validate", &folder], &data), Ok(0));
    assert_eq!(
        run(
            &[
                "plugin",
                "pack",
                &folder,
                "--out",
                &work.join("out").display().to_string()
            ],
            &data
        ),
        Ok(0)
    );
    let archive = work.join("out").join("tools-pack-0.1.0.lumenplugin");
    assert!(archive.is_file());
    assert_eq!(
        run(
            &["plugin", "install", &archive.display().to_string()],
            &data
        ),
        Ok(0)
    );
    assert!(
        data.join("plugins")
            .join("tools-pack")
            .join("lumen-plugin.json")
            .is_file()
    );
    // Consent is explicit: without --yes it prints the review and exits 1, nothing is granted.
    assert_eq!(run(&["plugin", "trust", "tools-pack"], &data), Ok(1));
    assert!(!data.join("plugin-consent.json").exists());
    assert_eq!(
        run(&["plugin", "trust", "tools-pack", "--yes"], &data),
        Ok(0)
    );
    assert!(data.join("plugin-consent.json").is_file());
    assert_eq!(run(&["plugin", "list"], &data), Ok(0));
    assert_eq!(
        run(&["plugin", "inspect", "tools-pack", "--json"], &data),
        Ok(0)
    );
    assert_eq!(run(&["plugin", "disable", "tools-pack"], &data), Ok(0));
    assert_eq!(run(&["plugin", "enable", "tools-pack"], &data), Ok(0));
    assert_eq!(run(&["plugin", "update", "--check"], &data), Ok(0));
    assert_eq!(run(&["plugin", "audit"], &data), Ok(0));
    assert_eq!(run(&["plugin", "uninstall", "tools-pack"], &data), Ok(0));
    assert!(!data.join("plugins").join("tools-pack").exists());
    assert!(run(&["plugin", "inspect", "tools-pack"], &data).is_err());
}

#[test]
fn validate_reports_problems_with_exit_code_one() {
    let root = Dir::new("invalid");
    let data = root.0.join("data");
    let folder = root.0.join("bad");
    assert!(std::fs::create_dir_all(&folder).is_ok());
    assert!(
        std::fs::write(
            folder.join("lumen-plugin.json"),
            r#"{"manifestVersion": 2, "id": "BAD"}"#
        )
        .is_ok()
    );
    assert_eq!(
        run(
            &[
                "plugin",
                "validate",
                &folder.display().to_string(),
                "--json"
            ],
            &data
        ),
        Ok(1)
    );
    assert_eq!(
        run(
            &[
                "plugin",
                "validate",
                &root.0.join("missing").display().to_string()
            ],
            &data
        ),
        Ok(1)
    );
}

#[test]
fn usage_errors_are_usage_errors() {
    let root = Dir::new("usage");
    let data = root.0.join("data");
    assert!(run(&["plugin"], &data).is_err_and(|e| e.contains("usage")));
    assert!(
        run(&["plugin", "bogus"], &data).is_err_and(|e| e.contains("unknown plugin subcommand"))
    );
    assert!(run(&["plugin", "new"], &data).is_err_and(|e| e.contains("requires <id>")));
    assert!(
        run(&["plugin", "new", "x", "--profile", "root"], &data)
            .is_err_and(|e| e.contains("--profile"))
    );
    assert!(run(&["plugin", "install", "ext::sh -c id"], &data).is_err());
    assert!(run(&["plugin", "install", "http://git.acme.dev/a"], &data).is_err());
    assert!(run(&["plugin", "audit", "--limit", "many"], &data).is_err());
    assert_eq!(run(&["plugin", "schema"], &data), Ok(0));
    assert_eq!(run(&["plugin", "api"], &data), Ok(0));
}

#[test]
fn catalogs_sign_add_search_and_refuse_a_wrong_key() {
    let root = Dir::new("catalog");
    let data = root.0.join("data");
    let index = root.0.join("index.json");
    let body = serde_json::json!({"catalogVersion": 1, "id": "c", "name": "Cat", "plugins": [{
        "id": "hello", "version": "1.0.0", "description": "Says hi",
        "source": {"kind": "git", "url": "https://git.acme.dev/hello", "commit": "0123456789abcdef"}
    }]});
    assert!(std::fs::write(&index, body.to_string()).is_ok());
    let file = index.display().to_string();
    let seed = "07".repeat(32);
    assert_eq!(
        run(
            &["plugin", "catalog", "sign", &file, "--seed", &seed],
            &data
        ),
        Ok(0)
    );
    let signed = std::fs::read_to_string(&index).unwrap_or_default();
    assert!(signed.contains("\"signature\""));
    let key = lumen_workspace::plugins::v2::catalog::public_key_hex([7u8; 32]);
    assert_eq!(
        run(
            &["plugin", "catalog", "add", "Cat", &file, "--key", &key],
            &data
        ),
        Ok(0)
    );
    assert_eq!(run(&["plugin", "catalog", "search", "hi"], &data), Ok(0));
    assert_eq!(run(&["plugin", "catalog", "remove", "Cat"], &data), Ok(0));
    // The same index pinned to another key is refused: search reports the failure in its exit code.
    let wrong = lumen_workspace::plugins::v2::catalog::public_key_hex([8u8; 32]);
    assert_eq!(
        run(
            &["plugin", "catalog", "add", "Cat", &file, "--key", &wrong],
            &data
        ),
        Ok(0)
    );
    assert_eq!(run(&["plugin", "catalog", "search", "hi"], &data), Ok(1));
    assert!(run(&["plugin", "catalog", "install", "hello"], &data).is_err());
    assert!(run(&["plugin", "catalog", "add", "Bad", "relative.json"], &data).is_err());
    assert!(run(&["plugin", "catalog"], &data).is_err());
}
