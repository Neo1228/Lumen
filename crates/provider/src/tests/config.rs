use std::path::PathBuf;

use crate::Effort;
use crate::{config, native};

#[test]
fn effort_roundtrip_and_provider_lists() {
    assert_eq!(Effort::ALL.len(), 8);
    for effort in Effort::ALL {
        assert_eq!(Effort::parse(effort.as_str()), Some(effort));
        assert_eq!(
            Effort::parse(&effort.label().to_ascii_lowercase()),
            Some(effort)
        );
        assert!(!effort.as_str().is_empty());
        assert!(!effort.label().is_empty());
    }
    assert_eq!(Effort::parse("X-High"), Some(Effort::XHigh));
    assert_eq!(Effort::parse("nonsense"), None);
    assert_eq!(Effort::parse("  MAX "), Some(Effort::Max));

    let og = Effort::for_provider("opengateway");
    assert_eq!(
        og,
        vec![
            Effort::Minimal,
            Effort::Low,
            Effort::Medium,
            Effort::High,
            Effort::XHigh,
            Effort::Max
        ]
    );
    assert_eq!(Effort::for_provider("lumen-native"), og);
    let codex_efforts = Effort::for_provider("codex-cli");
    // These come from the account's model list, which not every model has.
    assert!(!codex_efforts.contains(&Effort::Ultra));
    assert!(!codex_efforts.contains(&Effort::Persistent));
    let claude_efforts = Effort::for_provider("claude-cli");
    assert_eq!(
        claude_efforts,
        vec![Effort::Low, Effort::Medium, Effort::High, Effort::Max]
    );
    assert_eq!(Effort::for_provider("ollama"), vec![Effort::Medium]);
}

#[test]
fn models_yml_parses_opengateway_only() {
    let input = r#"
providers:
  other:
    models:
      - id: should/not-appear
        name: Nope
  opengateway:
    baseUrl: https://base.invalid/v1
    models:
      - id: vendor/model-a
        name: Model A
        reasoning: true
      - id: vendor/model-b
        name: "Model B"
      - id: vendor/model-c
  after:
    models:
      - id: also/not
        name: Nope
"#;
    let parsed = config::parse_models_yml(input);
    assert_eq!(
        parsed,
        vec![
            ("vendor/model-a".to_string(), "Model A".to_string()),
            ("vendor/model-b".to_string(), "Model B".to_string()),
            ("vendor/model-c".to_string(), "vendor/model-c".to_string()),
        ]
    );
}

#[test]
fn sandbox_path_checks() {
    let root = PathBuf::from("/tmp/ws");
    assert!(native::is_within(&root, &root.join("a/b")));
    assert!(!native::is_within(&root, &PathBuf::from("/tmp/ws-evil/x")));

    let base = std::env::temp_dir().join(format!(
        "lumen-provider-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let ws = base.join("ws");
    let outside = base.join("out");
    if std::fs::create_dir_all(ws.join("sub")).is_err()
        || std::fs::create_dir_all(&outside).is_err()
    {
        return;
    }
    let Ok(root) = lumen_common::paths::canonicalize(&ws) else {
        return;
    };
    let Ok(out) = lumen_common::paths::canonicalize(&outside) else {
        return;
    };
    let inside = native::resolve_tool_path(&root, "sub/new.txt", false);
    assert!(matches!(inside, Ok(path) if path.starts_with(&root)));
    let escape = native::resolve_tool_path(&root, "../out/secret.txt", false);
    assert!(escape.is_err());
    let escape_abs =
        native::resolve_tool_path(&root, &out.join("secret.txt").to_string_lossy(), false);
    assert!(escape_abs.is_err());
    let full = native::resolve_tool_path(&root, "../out/secret.txt", true);
    assert!(matches!(full, Ok(path) if path.starts_with(&out)));
    let _ = std::fs::remove_dir_all(&base);
}
