//! The sub-structs of [`State`](crate::State), one file per concern.
//!
//! Each file holds the struct, its initial values and the methods that keep its invariants, so a
//! new field is added in one place. Fields with an invariant are private to their file.
//!
//! | New state for | File |
//! | --- | --- |
//! | a pane, tab, panel or scroll offset | `layout.rs` |
//! | a terminal pane | `terms.rs` |
//! | an agent run or agent CLI | `fleet.rs` |
//! | a bot connector | `automation.rs` (`BotsUi` owns the running connectors) |
//! | one owner's feature flag or dialog | the owner's `*_parts.rs` (`State::parts`) |
//!
//! See [State layout](../../../../docs/architecture/state.md).

mod app;
mod attention;
mod automation;
mod chat_runtime;
mod chats;
mod code;
mod composer;
mod deep_links;
mod ext;
mod files;
mod fleet;
mod frame;
mod host;
mod layout;
mod models;
mod palette;
mod preview;
mod terms;
mod transcript;
mod workspace;

pub(crate) use self::app::AppShell;
pub(crate) use self::attention::Attention;
pub(crate) use self::automation::AutomationState;
pub(crate) use self::chat_runtime::ChatRuntime;
pub(crate) use self::chats::ChatList;
pub(crate) use self::code::CodeTools;
pub(crate) use self::composer::Composer;
pub(crate) use self::ext::Extensions;
pub(crate) use self::files::FileOps;
pub(crate) use self::fleet::Fleet;
pub(crate) use self::frame::FrameState;
pub(crate) use self::host::Host;
pub(crate) use self::layout::Layout;
pub(crate) use self::models::ModelChoice;
pub(crate) use self::palette::Palette;
pub(crate) use self::preview::Preview;
pub(crate) use self::terms::Terminals;
pub(crate) use self::transcript::Transcript;
pub(crate) use self::workspace::WorkspaceState;
