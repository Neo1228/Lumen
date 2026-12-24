//! Seeded remote hosts for `lumen --scene`: no `ssh` runs and nothing is written.

use std::cell::OnceCell;

use lumen_core::session::{Msg, ToolNote};
use lumen_provider::{Effort, ModelSpec};

use super::store::{HostKey, RemoteChat, RemoteModel, RemoteStore};
use super::{
    AskpassPrompt, RemoteChange, RemoteEntry, RemoteFound, RemotePanel, RemotePort, RemoteRepo,
    RemoteSetup, RemoteStatus, RemoteTab, RemoteWorktree,
};
use crate::State;
use crate::settings::RemoteHost;

fn entry(path: &str, kind: &str, depth: usize, expanded: bool) -> RemoteEntry {
    RemoteEntry {
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
        path: path.to_owned(),
        kind: kind.to_owned(),
        size: 0,
        depth,
        expanded,
    }
}

impl State {
    /// Two saved hosts, the first connected with its files open and two ports listening.
    pub(crate) fn scene_remote_hosts(&mut self) {
        self.settings_ui.workflow.remote_hosts = vec![
            RemoteHost {
                label: "Build machine".to_owned(),
                host: "build.internal".to_owned(),
                ..RemoteHost::default()
            },
            RemoteHost {
                label: "Staging".to_owned(),
                host: "10.20.30.40".to_owned(),
                ..RemoteHost::default()
            },
        ];
        let host = self.settings_ui.workflow.remote_hosts[0].clone();
        let ui = &mut self.settings_ui.remote;
        ui.restored = true;
        ui.files_open.insert(0);
        let session = ui.slot(0, &host, "ssh");
        session.status = RemoteStatus::Connected;
        session.version = env!("CARGO_PKG_VERSION").to_owned();
        session.hostname = "build".to_owned();
        session.workspace = Some("/srv/storefront".to_owned());
        session.tree = vec![
            entry("src", "dir", 0, true),
            entry("src/main.rs", "file", 1, false),
            entry("src/checkout.rs", "file", 1, false),
            entry("tests", "dir", 0, false),
            entry("README.md", "file", 0, false),
        ];
        session.ports = vec![
            RemotePort {
                port: 3000,
                process: "node".to_owned(),
                workspace: true,
            },
            RemotePort {
                port: 5432,
                process: "postgres".to_owned(),
                workspace: false,
            },
        ];
    }

    /// A chat bound to the connected host, with a finished turn.
    pub(crate) fn scene_remote_chat(&mut self) {
        self.scene_remote_hosts();
        self.new_session();
        let index = self.active_index();
        let Some(session) = self.sessions.get_mut(index) else {
            return;
        };
        session.title = "Build machine · storefront".to_owned();
        let mut reply = Msg::assistant(
            "The checkout test failed because the tax rounding changed. I fixed it and the suite \
             passes now.",
        );
        reply.tools.push(ToolNote {
            name: "run_command".to_owned(),
            detail: "cargo test checkout".to_owned(),
            status: "done".to_owned(),
            result: "test result: ok. 12 passed".to_owned(),
            id: String::new(),
            parent: String::new(),
        });
        session.messages = vec![Msg::user("Fix the failing checkout test"), reply];
        let id = session.id.clone();
        let mut store = RemoteStore::default();
        store.chats.insert(
            id,
            RemoteChat {
                model: None,
                host: HostKey::of(&self.settings_ui.workflow.remote_hosts[0]),
                label: "Build machine".to_owned(),
                workspace: "/srv/storefront".to_owned(),
                remote_session: None,
                turn: None,
            },
        );
        self.settings_ui.remote.store = OnceCell::from(store);
    }

    /// `ssh` asking for a passphrase.
    pub(crate) fn scene_remote_askpass(&mut self) {
        self.scene_remote_hosts();
        let (reply, _) = std::sync::mpsc::channel();
        self.settings_ui.remote.question = Some(AskpassPrompt::seeded(
            "Enter passphrase for key '/home/dev/.ssh/id_ed25519': ",
            reply,
        ));
    }
}
