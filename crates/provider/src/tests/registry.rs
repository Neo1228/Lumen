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
        budget: Default::default(),
        agent_session: None,
        side: false,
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
