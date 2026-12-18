use super::summary::summary_in;
use lumen_common::trust;

#[test]
fn mcp_summary_is_one_line_without_trailing_period() {
    let dir = std::env::temp_dir().join(format!("lumen-mcp-summary-{}", std::process::id()));
    let _ = std::fs::create_dir_all(dir.join(".lumen"));
    let data = dir.join("data");
    let empty = summary_in(&data, &dir);
    assert!(empty.starts_with("No servers configured"), "{empty}");
    assert!(empty.contains("add mcpServers"), "{empty}");
    assert!(!empty.contains('\n') && !empty.ends_with('.'), "{empty}");
    let _ = std::fs::write(
        dir.join(".lumen").join("mcp.json"),
        r#"{"mcpServers":{"files":{"command":"mcp-files","args":["--stdio"]}}}"#,
    );
    // A repository's own file is only described, never counted as configured, until it is trusted.
    let untrusted = summary_in(&data, &dir);
    assert!(
        untrusted.starts_with("No servers configured"),
        "{untrusted}"
    );
    assert!(
        untrusted.contains("not trusted yet (1 server)"),
        "{untrusted}"
    );
    let files = [dir.join(".lumen").join("mcp.json"), dir.join("mcp.json")];
    let Ok(trust::Access::Pending(pending)) = trust::read(&data, &dir, trust::Kind::Mcp, &files)
    else {
        panic!("the file must be pending");
    };
    assert!(trust::grant(&data, &pending, &files).is_ok());
    let configured = summary_in(&data, &dir);
    assert!(configured.contains("files (1 arg)"), "{configured}");
    assert!(configured.contains("require approval"), "{configured}");
    assert!(!configured.ends_with('.'), "{configured}");
    let _ = std::fs::remove_dir_all(&dir);
}
