use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::*;

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn registry_is_send_sync() {
    assert_send_sync::<ProviderRegistry>();
}

fn test_request(provider: &str, model: &str) -> ChatRequest {
    ChatRequest {
        provider: provider.to_string(),
        model: model.to_string(),
        effort: Effort::High,
        mode: HarnessMode::Plan,
        cwd: std::env::temp_dir(),
        system: "You are a test.".to_string(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "Say OK".to_string(),
            images: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    }
}

#[test]
fn registry_rejects_unknown_model_with_error_event() {
    let registry = ProviderRegistry::discover();
    let request = test_request("does-not-exist", "none");
    let mut events = Vec::new();
    let result = registry.send(&request, &mut |event| events.push(event));
    assert!(result.is_err());
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Error(_))));
    assert!(
        !registry
            .models()
            .iter()
            .any(|m| m.provider == "does-not-exist")
    );
    let providers: Vec<&str> = registry
        .models()
        .iter()
        .map(|m| m.provider.as_str())
        .collect();
    if let Some(first) = providers.first() {
        assert_eq!(*first, "opengateway");
    }
    assert!(registry.find("codex-cli", "gpt-6.3-astra").is_some());
    assert!(registry.find("claude-cli", "opus").is_some());
}

#[test]
fn registry_cancel_is_honored_before_send() {
    let registry = ProviderRegistry::discover();
    let request = test_request("opengateway", "deepseek/deepseek-v4.1-flash-eco");
    request
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let mut events = Vec::new();
    let result = registry.send(&request, &mut |event| events.push(event));
    assert!(matches!(result, Err(ProviderError::Cancelled)));
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Error(_))));
}

#[test]
#[ignore = "live network call to OpenGateway; run with --ignored"]
fn live_opengateway_chat() {
    let registry = ProviderRegistry::discover();
    assert!(
        registry
            .find("opengateway", "deepseek/deepseek-v4.1-flash-eco")
            .is_some(),
        "opengateway model missing from registry"
    );
    let Some(spec) = registry.find("opengateway", "deepseek/deepseek-v4.1-flash-eco") else {
        return;
    };
    assert!(
        spec.available,
        "opengateway model unavailable (missing key?)"
    );
    let mut request = test_request("opengateway", "deepseek/deepseek-v4.1-flash-eco");
    request.effort = Effort::Low;
    request.messages = vec![ChatMessage {
        role: Role::User,
        content: "Reply with exactly one word: OK".to_string(),
        images: Vec::new(),
    }];
    let mut events = Vec::new();
    let result = registry.send(&request, &mut |event| events.push(event));
    assert!(
        result.is_ok(),
        "live send failed: {:?}",
        result.as_ref().err()
    );
    if result.is_err() {
        return;
    }
    let errors: Vec<&String> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Error(m) => Some(m),
            _ => None,
        })
        .collect();
    assert!(errors.is_empty(), "live send emitted errors: {errors:?}");
    let done_text = events.iter().find_map(|e| match e {
        ChatEvent::Done { text } => Some(text.clone()),
        _ => None,
    });
    assert!(done_text.is_some(), "live send emitted no Done event");
    let text = done_text.unwrap_or_default();
    eprintln!("live opengateway reply: {text:?}");
    assert!(!text.trim().is_empty(), "live reply text was empty");
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Usage { .. })));
}

#[test]
#[ignore = "live network call to OpenGateway via lumen-native tool loop; run with --ignored"]
fn live_lumen_native_tool_loop() {
    let registry = ProviderRegistry::discover();
    assert!(
        registry
            .find("lumen-native", "deepseek/deepseek-v4.1-flash-eco")
            .is_some(),
        "lumen-native model missing from registry"
    );
    let base = std::env::temp_dir().join(format!(
        "lumen-native-live-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    if std::fs::create_dir_all(&base).is_err()
        || std::fs::write(base.join("alpha.txt"), "a").is_err()
        || std::fs::write(base.join("beta.txt"), "b").is_err()
    {
        return;
    }
    let request = ChatRequest {
        provider: "lumen-native".to_string(),
        model: "deepseek/deepseek-v4.1-flash-eco".to_string(),
        effort: Effort::Low,
        mode: HarnessMode::Build,
        cwd: base.clone(),
        system: "You are a concise coding agent. Use tools to inspect files before answering.".to_string(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "You must call list_dir on '.' first. Then answer with only the file names joined by commas.".to_string(),
            images: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    };
    let mut events = Vec::new();
    let result = registry.send(&request, &mut |event| events.push(event));
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        result.is_ok(),
        "native send failed: {:?}",
        result.as_ref().err()
    );
    let errors: Vec<&String> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Error(m) => Some(m),
            _ => None,
        })
        .collect();
    assert!(errors.is_empty(), "native send emitted errors: {errors:?}");
    let tools: Vec<&ToolActivity> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Tool(t) => Some(t),
            _ => None,
        })
        .collect();
    eprintln!("native tool events: {tools:?}");
    assert!(
        tools
            .iter()
            .any(|t| t.name == "list_dir" && t.status == lumen_common::ToolStatus::Done),
        "expected list_dir tool event"
    );
    let done_text = events.iter().find_map(|e| match e {
        ChatEvent::Done { text } => Some(text.clone()),
        _ => None,
    });
    assert!(done_text.is_some(), "native send emitted no Done event");
    eprintln!("native reply: {done_text:?}");
}
