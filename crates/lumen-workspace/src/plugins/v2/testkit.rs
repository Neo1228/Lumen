//! Test fixtures: a plugin context with chosen capabilities, a scriptable network, a fake app.

use super::audit::Audit;
use super::bridge::SharedBridge;
use super::host::{HostContext, HostParts, NetClient, NetRequest, NetResponse};
use super::live::LiveUi;
use super::manifest::{ManifestV2, parse_value};
use lumen_common::testutil::TestDir;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};

/// Network that answers from a script and records every request it was asked to make.
#[derive(Debug, Default)]
pub(super) struct FakeNet {
    pub(super) hosts: Mutex<Vec<(String, IpAddr)>>,
    pub(super) script: Mutex<Vec<NetResponse>>,
    pub(super) seen: Mutex<Vec<NetRequest>>,
}

impl FakeNet {
    pub(super) fn with_host(self, host: &str, ip: [u8; 4]) -> Self {
        if let Ok(mut hosts) = self.hosts.lock() {
            hosts.push((host.to_owned(), IpAddr::V4(Ipv4Addr::from(ip))));
        }
        self
    }

    pub(super) fn reply(self, status: u16, headers: &[(&str, &str)], body: &str) -> Self {
        if let Ok(mut script) = self.script.lock() {
            script.push(NetResponse {
                status,
                headers: headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
                body: body.as_bytes().to_vec(),
                truncated: false,
            });
        }
        self
    }

    pub(super) fn requests(&self) -> Vec<NetRequest> {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }
}

impl NetClient for FakeNet {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        let hosts = self
            .hosts
            .lock()
            .map_err(|_poisoned| "poisoned".to_owned())?;
        let found: Vec<SocketAddr> = hosts
            .iter()
            .filter(|(name, _)| name == host)
            .map(|(_, ip)| SocketAddr::new(*ip, port))
            .collect();
        if found.is_empty() {
            Err(format!("no such host {host}"))
        } else {
            Ok(found)
        }
    }

    fn fetch_once(&self, request: &NetRequest) -> Result<NetResponse, String> {
        self.seen
            .lock()
            .map_err(|_poisoned| "poisoned".to_owned())?
            .push(request.clone());
        let mut script = self
            .script
            .lock()
            .map_err(|_poisoned| "poisoned".to_owned())?;
        if script.is_empty() {
            Err("script exhausted".into())
        } else {
            Ok(script.remove(0))
        }
    }
}

pub(super) struct Fixture {
    pub(super) dir: TestDir,
    pub(super) ctx: HostContext,
    pub(super) bridge: Arc<SharedBridge>,
    pub(super) net: Arc<FakeNet>,
}

pub(super) fn manifest_with(caps: Value, host_api: &str, extra: Value) -> ManifestV2 {
    let mut value = json!({
        "manifestVersion": 2, "id": "probe", "name": "Probe", "version": "1.0.0", "execution": "command",
        "engines": {"lumen": ">=0.1.0", "hostApi": host_api}, "main": {"program": "node"}, "capabilities": caps,
    });
    if let (Some(target), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
        for (key, item) in extra {
            target.insert(key.clone(), item.clone());
        }
    }
    parse_value(&value).unwrap_or_else(|err| panic!("fixture manifest: {err}"))
}

/// A context whose grant is exactly the manifest's declared capabilities.
#[allow(
    clippy::clone_on_ref_ptr,
    reason = "the clones coerce to trait objects"
)]
pub(super) fn fixture(caps: Value, host_api: &str, extra: Value, net: FakeNet) -> Fixture {
    let dir = TestDir::new("host");
    let manifest = manifest_with(caps, host_api, extra);
    let plugin_dir = dir.join("plugin");
    let workspace = dir.join("work");
    let _ = std::fs::create_dir_all(&plugin_dir);
    let _ = std::fs::create_dir_all(&workspace);
    let bridge = Arc::new(SharedBridge::new());
    let net = Arc::new(net);
    let ctx = HostContext::new(HostParts {
        granted: manifest.capabilities.clone(),
        manifest: Arc::new(manifest),
        plugin_dir,
        data_dir: dir.join("data"),
        workspace: Some(workspace),
        bridge: bridge.clone(),
        net: net.clone(),
        live: Arc::new(LiveUi::default()),
    });
    Fixture {
        dir,
        ctx,
        bridge,
        net,
    }
}

impl Fixture {
    pub(super) fn audit(&self) -> Audit {
        Audit::new(&self.dir.join("data").join("plugins"))
    }
}
