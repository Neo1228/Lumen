//! The network client handed to plugins.

use super::*;

/// Real outbound HTTP for `net.fetch` and catalogs: the vetted addresses only, one request, no
/// redirects.
#[derive(Debug, Default)]
pub struct UreqNet;

impl NetClient for UreqNet {
    fn fetch_once(&self, request: &NetRequest) -> Result<NetResponse, String> {
        let response = lumen_integrations::fetch_once_pinned(
            &request.method,
            &request.url,
            &request.addrs,
            &request.headers,
            request.body.clone(),
            request.timeout,
            request.max_bytes,
        )?;
        Ok(NetResponse {
            status: response.status,
            headers: response.headers,
            body: response.body,
            truncated: response.truncated,
        })
    }
}

/// Give the plugin copies that run outside the app's runtime this client too.
pub fn install_plugin_net() {
    lumen_workspace::plugins::v2::standalone::install_net(Arc::new(UreqNet));
}
