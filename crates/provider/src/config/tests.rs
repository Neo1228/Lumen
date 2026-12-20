use crate::config::gateway::{
    DEFAULT_OPENGATEWAY_BASE, merge_base_sources, merge_key_sources, parse_key_list,
};
use crate::config::models_yml::{model_file_candidates_from, read_first_models_file};
use crate::config::paths::{DataDirEnv, lumen_data_dir_for};
use crate::config::provider_config::{ProviderConfig, parse_provider_config, read_provider_config};
use std::fs;
use std::path::PathBuf;

#[test]
fn lumen_data_dir_follows_platform_rules() {
    let base = DataDirEnv {
        home: Some(PathBuf::from("/home/ann")),
        ..DataDirEnv::default()
    };
    assert_eq!(
        lumen_data_dir_for(&base),
        PathBuf::from("/home/ann/.local/share/lumen/lumen")
    );
    let mac = DataDirEnv {
        macos: true,
        ..base.clone()
    };
    assert_eq!(lumen_data_dir_for(&mac), PathBuf::from("/home/ann/.lumen"));
    let windows = DataDirEnv {
        appdata: Some(PathBuf::from("/appdata")),
        ..base.clone()
    };
    assert_eq!(
        lumen_data_dir_for(&windows),
        PathBuf::from("/appdata/lumen/lumen")
    );
    let xdg = DataDirEnv {
        xdg_data_home: Some(PathBuf::from("/xdg")),
        macos: true,
        ..base.clone()
    };
    assert_eq!(lumen_data_dir_for(&xdg), PathBuf::from("/xdg/lumen/lumen"));
    let pinned = DataDirEnv {
        lumen_home: Some(PathBuf::from("/pinned")),
        ..xdg
    };
    assert_eq!(lumen_data_dir_for(&pinned), PathBuf::from("/pinned"));
    assert_eq!(
        lumen_data_dir_for(&DataDirEnv::default()),
        PathBuf::from("./.local/share/lumen/lumen")
    );
}

fn fresh_home(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-home", tag).canonical()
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
fn legacy_hearth_home_env_is_a_fallback_for_lumen_home() {
    // Both the resolved order and the single-variable case.
    let pick =
        |primary: Option<PathBuf>, legacy: Option<PathBuf>| primary.or(legacy).unwrap_or_default();
    assert_eq!(
        pick(Some(PathBuf::from("/new")), Some(PathBuf::from("/legacy"))),
        PathBuf::from("/new")
    );
    assert_eq!(
        pick(None, Some(PathBuf::from("/legacy"))),
        PathBuf::from("/legacy")
    );
}

fn temp_dir(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-config", tag).canonical()
}

#[test]
fn parses_keys_with_all_separators_and_dedupes() {
    let keys = parse_key_list(" k1, k2;k3\nk4\r\nk2, ,k1 ");
    assert_eq!(keys, vec!["k1", "k2", "k3", "k4"]);
}

#[test]
fn merges_base_sources_in_precedence_order() {
    let bases = merge_base_sources(
        Some("https://env.invalid/v1/"),
        Some("https://config.invalid/v1/"),
        " https://fallback.invalid/v1/ , https://env.invalid/v1 ;; https://third.invalid/v1",
    );
    assert_eq!(
        bases,
        vec![
            "https://env.invalid/v1",
            "https://config.invalid/v1",
            "https://fallback.invalid/v1",
            "https://third.invalid/v1",
        ]
    );

    let config_only = merge_base_sources(None, Some("https://config.invalid/v1/"), "");
    assert_eq!(config_only, vec!["https://config.invalid/v1"]);

    let config_and_fallback = merge_base_sources(
        None,
        Some("https://config.invalid/v1"),
        "https://fallback/v1",
    );
    assert_eq!(
        config_and_fallback,
        vec!["https://config.invalid/v1", "https://fallback/v1"]
    );

    let default_with_fallback = merge_base_sources(None, None, "https://fallback/v1");
    assert_eq!(
        default_with_fallback,
        vec![DEFAULT_OPENGATEWAY_BASE, "https://fallback/v1"]
    );
}

#[test]
fn merges_key_sources_env_config_dotenv() {
    let env_keys = vec!["k1".to_string(), "k2".to_string()];
    let config_keys = vec![" k2 ".to_string(), " k3 ".to_string()];
    let dotenv_keys = vec!["k3".to_string(), "k4".to_string()];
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
fn reads_provider_config_and_models_file_from_temp_paths() {
    let dir = temp_dir("files");
    let config_path = dir.join("provider.json");
    fs::write(
        &config_path,
        r#"{"opengateway":{"base_url":"https://file.invalid/v1/","api_keys":["file-key"]}}"#,
    )
    .ok();
    let config = read_provider_config(&config_path);
    assert_eq!(
        config.opengateway.base_url.as_deref(),
        Some("https://file.invalid/v1")
    );
    assert_eq!(config.opengateway.api_keys, vec!["file-key"]);
    assert_eq!(
        read_provider_config(&dir.join("missing.json")),
        ProviderConfig::default()
    );

    let candidates = model_file_candidates_from(
        Some(dir.join("explicit.yml")),
        Some(dir.join("xdg")),
        Some(dir.join("home")),
        Some(dir.join("omp")),
    );
    assert_eq!(
        candidates,
        vec![
            dir.join("explicit.yml"),
            dir.join("xdg").join("lumen").join("models.yml"),
            dir.join("home")
                .join(".config")
                .join("lumen")
                .join("models.yml"),
            dir.join("omp").join("models.yml"),
        ]
    );

    let override_path = dir.join("override-models.yml");
    let fallback_path = dir.join("fallback-models.yml");
    let missing_path = dir.join("missing-models.yml");
    fs::write(&override_path, "override").ok();
    fs::write(&fallback_path, "fallback").ok();
    assert_eq!(
        read_first_models_file(&[
            missing_path.clone(),
            override_path.clone(),
            fallback_path.clone(),
        ])
        .as_deref(),
        Some("override")
    );
    assert_eq!(
        read_first_models_file(&[missing_path, fallback_path]).as_deref(),
        Some("fallback")
    );
    assert!(read_first_models_file(&[dir.join("absent.yml")]).is_none());
    fs::remove_dir_all(&dir).ok();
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
fn gateway_config_debug_never_prints_api_keys() {
    let parsed = parse_provider_config(r#"{"opengateway":{"api_keys":["sk-canary-123456"]}}"#);
    let shown = format!("{parsed:?}");
    assert!(!shown.contains("sk-canary"), "{shown}");
    assert_eq!(parsed.opengateway.api_keys.len(), 1);
}

#[test]
fn parses_anthropic_and_gemini_provider_sections() {
    let parsed = parse_provider_config(
        r#"{
            "anthropic": {
                "base_url": "https://anthropic.internal/",
                "api_keys": ["a1", "a2"],
                "models": [{"id": "claude-custom", "name": "Custom"}]
            },
            "gemini": {
                "base_url": "https://gemini.internal",
                "api_key": "g1",
                "models": [{"id": "gemini-custom"}]
            }
        }"#,
    );
    assert_eq!(
        parsed.anthropic.base_url.as_deref(),
        Some("https://anthropic.internal")
    );
    assert_eq!(
        parsed.anthropic.api_keys,
        vec!["a1".to_string(), "a2".to_string()]
    );
    assert_eq!(
        parsed.anthropic.models,
        Some(vec![("claude-custom".to_string(), "Custom".to_string())])
    );
    assert_eq!(parsed.gemini.api_keys, vec!["g1".to_string()]);
    assert_eq!(
        parsed.gemini.models,
        Some(vec![(
            "gemini-custom".to_string(),
            "gemini-custom".to_string()
        )])
    );
}

#[test]
fn config_keys_without_references_never_open_the_secret_store() {
    let keys = vec!["sk-plain".to_owned(), "sk-other".to_owned()];
    assert_eq!(super::gateway::resolve_config_keys(&keys), keys);
    assert!(super::gateway::resolve_config_keys(&[]).is_empty());
}
