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
        self.app.settings_ui.workflow.remote_hosts = vec![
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
        let host = self.app.settings_ui.workflow.remote_hosts[0].clone();
        let ui = &mut self.app.settings_ui.remote;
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
        let Some(session) = self.chats.sessions.get_mut(index) else {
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
                host: HostKey::of(&self.app.settings_ui.workflow.remote_hosts[0]),
                label: "Build machine".to_owned(),
                workspace: "/srv/storefront".to_owned(),
                remote_session: None,
                turn: None,
                recorded: 0,
            },
        );
        self.app.settings_ui.remote.store = OnceCell::from(store);
    }

    /// The remote host dialog on `tab`, filled as a connected host would fill it.
    pub(crate) fn scene_remote_panel(&mut self, tab: RemoteTab) {
        self.scene_remote_hosts();
        if tab == RemoteTab::Model {
            self.scene_remote_chat();
        }
        let host = self.app.settings_ui.workflow.remote_hosts[0].clone();
        let change = |code: &str, path: &str| RemoteChange {
            code: code.to_owned(),
            path: path.to_owned(),
            from: None,
        };
        let worktree = |path: &str, branch: &str, main, active| RemoteWorktree {
            path: path.to_owned(),
            branch: branch.to_owned(),
            head: "3f9a1c2e".to_owned(),
            main,
            active,
        };
        let found = |path: &str, line, text: &str| RemoteFound {
            path: path.to_owned(),
            line,
            column: 1,
            text: text.to_owned(),
        };
        let mut panel = RemotePanel {
            index: 0,
            key: HostKey::of(&host),
            label: host.label,
            tab,
            workspace: "/srv/storefront".to_owned(),
            ..RemotePanel::default()
        };
        match tab {
            RemoteTab::Files => {
                panel.query = "cart".to_owned();
                panel.searched = true;
                panel.found = vec![
                    found("src/cart.rs", 0, ""),
                    found("src/cart_tests.rs", 0, ""),
                    found("web/cart.ts", 0, ""),
                ];
            }
            RemoteTab::Text => {
                panel.query = "checkout".to_owned();
                panel.searched = true;
                panel.found = vec![
                    found(
                        "src/cart.rs",
                        41,
                        "pub fn checkout(cart: &Cart) -> Result<Order> {",
                    ),
                    found(
                        "src/api.rs",
                        12,
                        "    router.post(CHECKOUT_PATH, checkout);",
                    ),
                    found(
                        "README.md",
                        8,
                        "Run the checkout flow against the test ledger.",
                    ),
                ];
            }
            RemoteTab::Changes => {
                panel.message = "Round totals once".to_owned();
                panel.repo = Some(RemoteRepo {
                    is_repo: true,
                    files: vec![
                        change("M ", "src/cart.rs"),
                        change(" M", "src/api.rs"),
                        change("??", "src/totals.rs"),
                    ],
                    current: "fix/totals".to_owned(),
                    branches: vec!["fix/totals".to_owned(), "main".to_owned()],
                    ..RemoteRepo::default()
                });
            }
            RemoteTab::Worktrees => {
                panel.worktrees = Some(vec![
                    worktree("/srv/storefront", "main", true, false),
                    worktree("/srv/storefront-fix-totals", "fix/totals", false, true),
                ]);
            }
            RemoteTab::Folders => {
                fill_folders(&mut panel.folder, &mut panel.query, &mut panel.folders)
            }
            RemoteTab::Model => panel.models = Some(scene_models()),
            RemoteTab::Setup => {
                panel.setup = Some(RemoteSetup {
                    reachable: true,
                    system: "Linux x86_64".to_owned(),
                    git: true,
                    ..RemoteSetup::default()
                });
            }
        }
        self.app.settings_ui.remote.panel = Some(panel);
        // The scene's chat runs on the first model, set without writing the store.
        if let Some(store) = self.app.settings_ui.remote.store.get_mut() {
            for chat in store.chats.values_mut() {
                chat.model = Some(RemoteModel {
                    provider: "claude-cli".to_owned(),
                    id: "opus".to_owned(),
                    label: "Opus".to_owned(),
                    effort: Some(Effort::High),
                });
            }
        }
    }

    /// `ssh` asking for a passphrase.
    pub(crate) fn scene_remote_askpass(&mut self) {
        self.scene_remote_hosts();
        // Unbounded: a scene, nothing is sent.
        let (reply, _) = std::sync::mpsc::channel();
        self.app.settings_ui.remote.question = Some(AskpassPrompt::seeded(
            "Enter passphrase for key '/home/dev/.ssh/id_ed25519': ",
            reply,
        ));
    }
}

fn scene_models() -> Vec<ModelSpec> {
    let spec = |provider: &str, label: &str, id: &str, model: &str| ModelSpec {
        provider: provider.to_owned(),
        provider_label: label.to_owned(),
        id: id.to_owned(),
        label: model.to_owned(),
        efforts: vec![Effort::Low, Effort::Medium, Effort::High],
        available: true,
        note: String::new(),
        agentic: true,
    };
    vec![
        spec("claude-cli", "Claude Code", "opus", "Opus"),
        spec("claude-cli", "Claude Code", "sonnet", "Sonnet"),
        spec("codex-cli", "Codex", "gpt-codex", "GPT Codex"),
    ]
}

fn fill_folders(folder: &mut String, query: &mut String, folders: &mut Option<Vec<String>>) {
    "/srv".clone_into(folder);
    "/srv".clone_into(query);
    *folders = Some(vec![
        "/srv/billing".to_owned(),
        "/srv/storefront".to_owned(),
    ]);
}
