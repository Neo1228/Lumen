//! The connector table: which chat services exist and what each one declares.
//!
//! A new service is a module with a `ConnectorSpec` and one line in the `connectors!` list below
//! (see [how to extend](../../../../docs/architecture/extending.md)). The list builds
//! [`ConnectorKind`], [`ConnectorKind::ALL`] and the lookup, so none of them can miss a row.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

use super::{ConnectorEnv, Delivery, Poster, StatusCell};
use super::{discord, imessage, lark, slack, telegram};

/// Starts the connector thread; incoming messages go to the sender.
pub(super) type Spawn = fn(
    ConnectorEnv,
    Sender<Delivery>,
    StatusCell,
    Arc<AtomicBool>,
) -> (Arc<dyn Poster>, JoinHandle<()>);

/// What one chat service declares about itself.
#[derive(Debug)]
pub(super) struct ConnectorSpec {
    /// Stable lowercase name used in files, secret accounts and keys.
    pub(super) slug: &'static str,
    /// Display name.
    pub(super) title: &'static str,
    /// Longest reply one message may carry, in characters.
    pub(super) message_limit: usize,
    /// Secret fields the connector needs (name, label).
    pub(super) secret_fields: &'static [(&'static str, &'static str)],
    pub(super) form: ConnectorForm,
    pub(super) spawn: Spawn,
}

/// What the settings form of a connector shows. Strings are source text; the view translates
/// them.
#[derive(Debug)]
pub struct ConnectorForm {
    /// Help under each unsaved secret field, parallel to the secret fields. `None` (or a
    /// missing entry) takes the generic "stored apart from the bot" text.
    pub secret_hints: &'static [Option<&'static str>],
    /// Show the "Allowed chats" row.
    pub chats: bool,
    /// Help under "Allowed people".
    pub people_hint: &'static str,
    /// Placeholder text of the "Allowed people" input.
    pub people_placeholder: &'static str,
    /// Help under the "Save and connect" row.
    pub apply_hint: &'static str,
    /// A one-click setup step offered above the access rows.
    pub setup: Option<SetupAction>,
    /// Show the code that pairs the owner's private chat.
    pub pairing_code: bool,
    /// The bot can join group rooms on this service.
    pub rooms: bool,
    /// The service also delivers room messages that do not address the bot; they can only
    /// answer a waiting question.
    pub overhears_rooms: bool,
    /// Other people can be let in, so the access page offers adding chats.
    pub shared_access: bool,
}

/// A one-click setup step of a connector.
#[derive(Debug)]
pub struct SetupAction {
    pub kind: SetupKind,
    /// Row title and button label.
    pub title: &'static str,
    pub hint: &'static str,
    /// Element key of the button.
    pub key: &'static str,
}

/// Which setup step a [`SetupAction`] runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupKind {
    /// Create the Slack app from a configuration token.
    SlackApp,
}

impl ConnectorForm {
    /// The form of a chat service that people message with a bot account; each connector
    /// overrides what differs.
    pub(super) const BOT: Self = Self {
        secret_hints: &[],
        chats: true,
        people_hint: "User ids, separated by commas. Nobody else gets an answer.",
        people_placeholder: "42, 77",
        apply_hint: "Saving restarts this connector.",
        setup: None,
        pairing_code: false,
        rooms: false,
        overhears_rooms: false,
        shared_access: true,
    };
}

macro_rules! connectors {
    ($($(#[$meta:meta])* $variant:ident => $spec:path,)+) => {
        /// A chat service a bot can listen on.
        #[derive(
            Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize,
            Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum ConnectorKind {
            $($(#[$meta])* $variant,)+
        }

        impl ConnectorKind {
            /// Every connector, in the order the UI lists them.
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];

            pub(super) const fn spec(self) -> &'static ConnectorSpec {
                match self {
                    $(Self::$variant => &$spec,)+
                }
            }
        }
    };
}

connectors! {
    #[default]
    Telegram => telegram::SPEC,
    Slack => slack::SPEC,
    Discord => discord::SPEC,
    /// Lark, the international edition of the Feishu suite.
    Lark => lark::LARK,
    /// Feishu, the suite hosted in China.
    Feishu => lark::FEISHU,
    /// The Messages app on this Mac (the owner's own conversation).
    #[serde(rename = "imessage")]
    IMessage => imessage::SPEC,
}

impl ConnectorKind {
    /// Stable lowercase name used in files, secret accounts and keys.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        self.spec().slug
    }

    /// Display name.
    #[must_use]
    pub const fn title(self) -> &'static str {
        self.spec().title
    }

    /// Longest reply one message may carry, in characters.
    #[must_use]
    pub const fn message_limit(self) -> usize {
        self.spec().message_limit
    }

    /// Secret fields this connector needs (name, label).
    #[must_use]
    pub const fn secret_fields(self) -> &'static [(&'static str, &'static str)] {
        self.spec().secret_fields
    }

    /// What the settings form of this connector shows.
    #[must_use]
    pub const fn form(self) -> &'static ConnectorForm {
        &self.spec().form
    }

    /// The kind named `text`, any case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.slug().eq_ignore_ascii_case(text.trim()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_connector_is_named_once_and_complete() {
        let mut slugs = BTreeSet::new();
        for kind in ConnectorKind::ALL {
            let slug = kind.slug();
            assert!(slugs.insert(slug), "{slug} is used twice");
            // Settings files hold the serde name; secret accounts and keys hold the slug.
            let stored = serde_json::to_value(kind).expect("serialize");
            assert_eq!(stored.as_str(), Some(slug));
            assert_eq!(ConnectorKind::parse(slug), Some(kind));
            assert!(!kind.title().is_empty(), "{slug}");
            assert!(kind.message_limit() > 0, "{slug}");
            let mut fields = BTreeSet::new();
            for (name, label) in kind.secret_fields() {
                assert!(!label.is_empty() && fields.insert(name), "{slug} {name}");
            }
            let form = kind.form();
            assert!(
                form.secret_hints.len() <= kind.secret_fields().len(),
                "{slug}"
            );
            assert!(
                !form.people_hint.is_empty() && !form.apply_hint.is_empty(),
                "{slug}"
            );
        }
    }
}
