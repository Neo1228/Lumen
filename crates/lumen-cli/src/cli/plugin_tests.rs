//! `lumen plugin ...` end to end through the real dispatcher, in temporary folders.

use lumen_common::testutil::TestDir;
use std::path::Path;

use super::run_with_data_dir;

fn run(args: &[&str], data: &Path) -> Result<i32, String> {
    let args: Vec<String> = args.iter().map(|part| (*part).to_owned()).collect();
    run_with_data_dir(&args, Some(data)).map_err(|err| err.to_string())
}

#[test]
fn new_validate_pack_install_trust_and_remove() {
    let root = TestDir::new("flow");
    let (data, work) = (root.join("data"), root.join("work"));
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
    // Consent is explicit: without --yes it fails with the approval exit code (3), nothing is granted.
    let gate = run(&["plugin", "trust", "tools-pack"], &data).expect_err("needs approval");
    assert!(gate.contains("approval_required"), "{gate}");
    let args = ["plugin", "trust", "tools-pack"].map(str::to_owned);
    assert_eq!(
        run_with_data_dir(&args, Some(&data))
            .err()
            .map(|err| err.exit_code()),
        Some(3)
    );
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
fn catalogs_sign_add_search_and_refuse_a_wrong_key() {
    let root = TestDir::new("catalog");
    let data = root.join("data");
    let index = root.join("index.json");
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
            &[
                "plugin",
                "catalog",
                "add",
                "Cat",
                &file,
                "--key",
                &key,
                "--approve",
                "Cat"
            ],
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
            &[
                "plugin",
                "catalog",
                "add",
                "Cat",
                &file,
                "--key",
                &wrong,
                "--approve",
                "Cat"
            ],
            &data
        ),
        Ok(0)
    );
    assert_eq!(run(&["plugin", "catalog", "search", "hi"], &data), Ok(1));
    assert!(run(&["plugin", "catalog", "install", "hello"], &data).is_err());
    assert!(run(&["plugin", "catalog", "add", "Bad", "relative.json"], &data).is_err());
    assert!(run(&["plugin", "catalog"], &data).is_err());
}

/// This test runs without a terminal, as the commands of an agent do.
#[test]
fn a_judging_plugin_loses_its_say_only_through_a_person() {
    use lumen_workspace::plugins::{discover, v2::consent};
    let root = TestDir::new("judge-approval").canonical();
    let data = root.join("data");
    let source = root.join("judge");
    assert!(std::fs::create_dir_all(&source).is_ok());
    let mut manifest = serde_json::json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"}, "main": {"program": "sh"},
        "contributes": {"hooks": [{"event": "on_turn_complete"}]}
    });
    let write = |manifest: &serde_json::Value| {
        let file = source.join("lumen-plugin.json");
        assert!(std::fs::write(file, manifest.to_string()).is_ok());
    };
    write(&manifest);
    let from = source.display().to_string();
    // A plugin without that power is the command line's as before.
    assert_eq!(run(&["plugin", "install", &from], &data), Ok(0));
    for args in [
        &["trust", "judge", "--yes"][..],
        &["disable", "judge"],
        &["enable", "judge"],
    ] {
        assert_eq!(run(&[&["plugin"], args].concat(), &data), Ok(0), "{args:?}");
    }
    manifest["contributes"]["hooks"] = serde_json::json!([{"event": "on_pre_tool_use"}]);
    write(&manifest);
    assert_eq!(run(&["plugin", "install", &from], &data), Ok(0));
    assert_eq!(run(&["plugin", "trust", "judge", "--yes"], &data), Ok(0));
    let read = |name: &str| std::fs::read(data.join(name)).ok();
    let files = || {
        let names = [consent::FILE, consent::BACKUP, "plugin-state.json"];
        (names.map(read), read("plugins/judge/lumen-plugin.json"))
    };
    let before = files();
    for args in [
        &["disable", "judge"][..],
        &["disable", "local:judge"],
        &["untrust", "judge"],
        &["untrust", "all"],
        &["uninstall", "judge"],
        &["trust", "judge", "--yes"],
        &["install", &from],
        &["update", "judge"],
    ] {
        let full: Vec<String> = ["plugin"]
            .iter()
            .chain(args)
            .map(|a| (*a).to_owned())
            .collect();
        let refused = run_with_data_dir(&full, Some(&data)).expect_err("a person decides");
        assert_eq!(refused.exit_code(), 3, "{args:?}: {refused}");
        assert_eq!(files(), before, "{args:?}");
    }
    assert!(
        discover(&root, &data)
            .iter()
            .all(|plugin| plugin.trusted && plugin.enabled)
    );
    // Turning it on takes nothing away.
    assert_eq!(run(&["plugin", "enable", "judge"], &data), Ok(0));
}
