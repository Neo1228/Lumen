use crate::config::gateway::{merge_key_sources, parse_key_list};
use crate::config::paths::{DataDirEnv, lumen_data_dir_for};
use crate::config::provider_config::{ProviderConfig, parse_provider_config};
use std::fs;

fn fresh_home(tag: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::TestDir::with_prefix("lumen-home", tag).canonical()
}

#[test]
fn legacy_hearth_data_dir_is_used_only_when_lumen_dir_is_absent() {
    let home = fresh_home("legacy");
    let legacy = home.join(".hearth").join("lumen");
    assert!(fs::create_dir_all(&legacy).is_ok());
    let env = DataDirEnv {
        home: Some(home.to_path_buf()),
        macos: true,
        ..DataDirEnv::default()
    };
    // Default ~/.lumen does not exist yet: the legacy store stays in use in place.
    assert_eq!(lumen_data_dir_for(&env), legacy);
    // An explicit override always wins, even while the legacy directory exists.
    let pinned = DataDirEnv {
        lumen_home: Some(home.join("pinned")),
        ..env.clone()
    };
    assert_eq!(lumen_data_dir_for(&pinned), home.join("pinned"));
    // Once ~/.lumen exists it wins over the legacy directory.
    assert!(fs::create_dir_all(home.join(".lumen")).is_ok());
    assert_eq!(lumen_data_dir_for(&env), home.join(".lumen"));
    assert!(legacy.is_dir(), "legacy directory is left untouched");
}

#[test]
fn parses_keys_with_all_separators_and_dedupes() {
    let keys = parse_key_list(" k1, k2;k3\nk4\r\nk2, ,k1 ");
    assert_eq!(keys, vec!["k1", "k2", "k3", "k4"]);
}

#[test]
fn merges_key_sources_env_config_dotenv() {
    let secrets = |keys: &[&str]| keys.iter().map(|key| (*key).into()).collect::<Vec<_>>();
    let env_keys = secrets(&["k1", "k2"]);
    let config_keys = secrets(&[" k2 ", " k3 "]);
    let dotenv_keys = secrets(&["k3", "k4"]);
    assert_eq!(
        merge_key_sources(&env_keys, &config_keys, &dotenv_keys),
        vec!["k1", "k2", "k3", "k4"]
    );
}

#[test]
fn parses_provider_config_json() {
    let config = parse_provider_config(
        r#"{
            "opengateway": {
                "base_url": "https://internal.invalid/v1/",
                "api_keys": ["cfg1", " cfg2 ", "cfg1", ""],
                "models": [
                    {"id": "model-a", "name": "Model A"},
                    {"id": "model-b"},
                    {"name": "missing-id"}
                ]
            }
        }"#,
    );
    assert_eq!(
        config.opengateway.base_url.as_deref(),
        Some("https://internal.invalid/v1")
    );
    assert_eq!(config.opengateway.api_keys, vec!["cfg1", "cfg2"]);
    assert_eq!(
        config.opengateway.models,
        Some(vec![
            ("model-a".to_string(), "Model A".to_string()),
            ("model-b".to_string(), "model-b".to_string()),
        ])
    );

    let partial = parse_provider_config(r#"{"opengateway":{"base_url":"https://only.invalid"}}"#);
    assert_eq!(
        partial.opengateway.base_url.as_deref(),
        Some("https://only.invalid")
    );
    assert!(partial.opengateway.models.is_none());

    let empty_models = parse_provider_config(r#"{"opengateway":{"models":[]}}"#);
    assert_eq!(empty_models.opengateway.models, Some(Vec::new()));

    assert_eq!(parse_provider_config("not json"), ProviderConfig::default());
    assert_eq!(
        parse_provider_config(r#"{"other":{}}"#),
        ProviderConfig::default()
    );
}

#[test]
fn insecure_gateway_bases_are_dropped_unless_opted_in_and_the_default_survives() {
    use super::gateway::keep_secure;
    let bases = vec![
        "http://gateway.corp:8080/v1".to_string(),
        "https://good.invalid/v1".to_string(),
        "http://127.0.0.1:9000/v1".to_string(),
    ];
    assert_eq!(
        keep_secure(bases.clone(), false),
        vec![
            "https://good.invalid/v1".to_string(),
            "http://127.0.0.1:9000/v1".to_string()
        ]
    );
    assert_eq!(keep_secure(bases.clone(), true), bases);
    let only_bad = keep_secure(vec!["http://gateway.corp/v1".to_string()], false);
    assert_eq!(only_bad.len(), 1);
    assert!(
        only_bad[0].starts_with("https://"),
        "falls back to the default endpoint: {only_bad:?}"
    );
}

#[test]
fn config_keys_without_references_never_open_the_secret_store() {
    let keys = vec!["sk-plain".into(), "sk-other".into()];
    assert_eq!(super::gateway::resolve_config_keys(&keys), keys);
    assert!(super::gateway::resolve_config_keys(&[]).is_empty());
}
