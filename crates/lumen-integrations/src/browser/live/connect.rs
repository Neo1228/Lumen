//! Finding or launching the browser and connecting to its page.

use super::*;

pub(super) enum Endpoint {
    Launch {
        workspace: PathBuf,
        data_dir: PathBuf,
        previous_port: Option<u16>,
        target_id: Option<String>,
        url_hint: Option<String>,
    },
    Direct {
        ws_url: String,
        port: u16,
    },
}

pub(super) struct Connection {
    pub(super) stream: ws::WsStream,
    pub(super) port: u16,
    pub(super) direct: bool,
    pub(super) tabs: Vec<PageTarget>,
    pub(super) active_tab: Option<String>,
    pub(super) fell_back: bool,
    pub(super) recover_reason: Option<String>,
}

pub(super) fn resolve_launch_target(
    port: u16,
    target_id: Option<&str>,
    url_hint: Option<&str>,
) -> Result<(String, Option<String>, bool), IntegrationsError> {
    if let Some(id) = target_id {
        match target::page_ws_url(port, id) {
            Ok(ws_url) => return Ok((ws_url, Some(id.to_owned()), false)),
            Err(target_err) => {
                if let Ok(ws_url) = target::find_page_ws_url(port, url_hint) {
                    let active = list_pages(port)
                        .ok()
                        .and_then(|pages| pages.into_iter().find(|page| page.ws_url == ws_url))
                        .map(|page| page.id);
                    return Ok((ws_url, active, true));
                }
                return Err(format!("page target {id} unavailable: {target_err}").into());
            }
        }
    }
    let ws_url = target::find_page_ws_url(port, url_hint)?;
    let active = list_pages(port)
        .ok()
        .and_then(|pages| pages.into_iter().find(|page| page.ws_url == ws_url))
        .map(|page| page.id);
    Ok((ws_url, active, false))
}

pub(super) fn connect_endpoint(
    endpoint: &Endpoint,
    reconnect: bool,
) -> Result<Connection, IntegrationsError> {
    match endpoint {
        Endpoint::Direct { ws_url, port } => {
            let stream = ws::connect(ws_url, (*port).max(1))?;
            Ok(Connection {
                stream,
                port: *port,
                direct: true,
                tabs: Vec::new(),
                active_tab: None,
                fell_back: false,
                recover_reason: reconnect.then(|| "connection restored".to_owned()),
            })
        }
        Endpoint::Launch {
            workspace,
            data_dir,
            previous_port,
            target_id,
            url_hint,
        } => {
            let profile = launch_browser(workspace, data_dir, url_hint.as_deref())?;
            let mut port = profile.port;
            let (ws_url, active_tab, fell_back) =
                match resolve_launch_target(port, target_id.as_deref(), url_hint.as_deref()) {
                    Ok(resolved) => resolved,
                    Err(err) => {
                        if endpoint_alive(port) {
                            return Err(err);
                        }
                        let relaunched = launch_browser(workspace, data_dir, url_hint.as_deref())?;
                        port = relaunched.port;
                        resolve_launch_target(port, target_id.as_deref(), url_hint.as_deref())
                            .map_err(|retry_err| {
                                format!("browser connection failed after restart: {retry_err}")
                            })?
                    }
                };
            let stream = ws::connect(&ws_url, port)?;
            let tabs = list_pages(port).unwrap_or_default();
            let recover_reason = if reconnect {
                Some("connection restored".to_owned())
            } else {
                previous_port
                    .filter(|previous| *previous != port)
                    .map(|previous| format!("port {previous} stopped answering"))
            };
            Ok(Connection {
                stream,
                port,
                direct: false,
                tabs,
                active_tab,
                fell_back,
                recover_reason,
            })
        }
    }
}
