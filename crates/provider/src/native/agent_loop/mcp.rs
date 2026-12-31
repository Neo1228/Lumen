use super::chat::cache_key;
use super::*;

/// Start the MCP servers from the workspace config plus the host's extra servers.
pub(crate) fn start_mcp(
    root: &std::path::Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> crate::mcp::McpManager {
    // Plan mode refuses every MCP tool, so spawning a server there would only run code for nothing.
    if request.mode == HarnessMode::Plan || super::super::routing::current().isolated {
        return crate::mcp::McpManager::none();
    }
    let mut mcp_config = crate::mcp::McpConfig::load_in(&crate::mcp::config_dir(), root);
    for extra in &request.mcp_servers {
        if !mcp_config
            .servers
            .iter()
            .any(|existing| existing.name == extra.name)
        {
            mcp_config.servers.push(extra.clone());
        }
    }
    let mut mcp = crate::mcp::McpManager::start_with_config(root, mcp_config);
    mcp.resume(cache_key(root, request));
    mcp.set_asker(request.approval.clone());
    if let Some(status) = mcp.status_summary() {
        emit(ChatEvent::Status(status));
    }
    mcp
}
