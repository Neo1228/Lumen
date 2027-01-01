//! Chat turns that run on a remote host and render in the normal chat view.
//!
//! A turn has its own `lumen remote --stdio` session: its events become the same
//! [`ChatEvent`]s a local provider emits, tool approvals go through the local approval card,
//! and Stop sends `stop` to the host. A dropped connection leaves the turn running on the
//! host, where a later session follows it again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lumen_core::session::{Msg, ToolStatus};
use lumen_core::timeutil::now_secs;
use lumen_provider::{
    AgentQuestion, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, CacheBreakCause,
    ChatEvent, FileChange, FileContent, ImageAttachment, ToolActivity, routing::Purpose,
};
use serde_json::{Value, json};

use super::rejoin::{Answers, Asks, Joining};
use super::store::{HostKey, RemoteChat, RemoteModel};
use super::upload;
use super::{RemoteConnect, RemoteLink, RemoteStatus};
use crate::State;
use crate::approvals::Owner;
use crate::status::StatusMessage;
use crate::turn_machine::Run;

mod link;
mod state;
mod turn_job;
use link::*;
pub(crate) use link::{LiveMeta, LiveTurn, decision_request};
pub use link::{TurnEnd, TurnHooks};
use turn_job::*;

/// The composer line that asks the host to put the latest turn's files back.
const RESTORE_LINE: &str = "/rewind files";
/// Events queued between the worker and `tick`.
const EVENT_QUEUE: usize = 256;
/// A host's agent is an external one: its questions and plans reach the user in every
/// approval mode, and only its tool calls follow the mode.
const HOST_AGENT: &str = "acp-remote-host";
/// How often the worker looks at Stop and Disconnect while the host is quiet.
const POLL: Duration = Duration::from_millis(100);
/// How long a stopped turn may take to answer before it is given up on.
const STOP_GRACE: Duration = Duration::from_secs(10);

#[cfg(test)]
mod cache_relay_tests {
    use super::*;

    #[test]
    fn a_hosts_compaction_and_cache_break_keep_their_names() {
        let row = serde_json::json!({"model": "m", "purpose": "compaction", "output_tokens": 3});
        assert!(matches!(
            usage_of(&row),
            ChatEvent::RoutedUsage {
                purpose: Purpose::Compaction,
                output_tokens: 3,
                ..
            }
        ));
        assert_eq!(break_cause("tools"), Some(CacheBreakCause::ToolsChanged));
        assert_eq!(break_cause("unheard"), None);
    }
}
