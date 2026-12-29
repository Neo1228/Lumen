//! `lumen://` deep links beyond `lumen://open`: share links, bot and connector links, plugin
//! install links and settings links. Parsing is pure; the app decides what each route does.
//!
//! Every field is validated against a strict pattern and bounded, so a link from another
//! program can only name an item, never carry a path or a command.

/// Longest link accepted (the plugin install link is the longest legitimate one).
pub(crate) const MAX_LINK_BYTES: usize = 2048;
const MAX_ID_BYTES: usize = 128;
const MAX_EXTERNAL_ID_BYTES: usize = 512;
const MAX_CATALOG_BYTES: usize = 512;

/// A service a connector link comes back from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectorSource {
    Github,
    Linear,
}

impl ConnectorSource {
    /// Name as written in the link and shown to people.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Linear => "linear",
        }
    }
}

/// Where a plugin install link points for the plugin's catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginCatalog {
    Official,
    Community,
    /// A catalog repository named by an `https://` URL.
    Url(String),
}

/// One routed link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepLink {
    /// `lumen://skills/share/<id>`.
    SkillShare { id: String },
    /// `lumen://bots/share/<id>`.
    BotShare { id: String },
    /// `lumen://bot/<id>[?botItem=<n>&conversation=<source>:<id>]`.
    Bot {
        id: String,
        item: Option<u32>,
        conversation: Option<(String, String)>,
    },
    /// `lumen://bot/access-request?t=<token>`.
    BotAccessRequest { token: String },
    /// `lumen://<github|linear>/link?t=<token>`.
    ConnectorLink {
        source: ConnectorSource,
        token: String,
    },
    /// `lumen://plugins/<key>[?catalog=official|community|<https url>]`.
    PluginInstall { key: String, catalog: PluginCatalog },
    /// `lumen://settings[/<pane>]`.
    Settings { pane: Option<String> },
}

/// A share id from a bare id, a `lumen://<kind>/share/<id>` link or a production share page.
/// `kind` is `skills` or `bots`.
#[must_use]
pub(crate) fn parse_share_id(value: &str, kind: &str) -> Option<String> {
    let trimmed = value.trim();
    if valid_id(trimmed) {
        return Some(trimmed.to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    let path = if lower.starts_with("lumen:") {
        let rest = if let Some(after) = trimmed.get(8..).filter(|_| lower.starts_with("lumen://")) {
            after
        } else {
            trimmed.get(6..)?
        };
        let after_slashes = rest.trim_start_matches('/');
        let (host, path) = after_slashes.split_once('/')?;
        let host_lower = host.to_ascii_lowercase();
        if host_lower == kind {
            format!("/{kind}/{path}")
        } else if host_lower == "app" {
            format!("/{path}")
        } else {
            return None;
        }
    } else if lower.starts_with("https://")
        || (lower.starts_with("http://")
            && (lower.contains("localhost") || lower.contains("127.0.0.1")))
    {
        let scheme_len = if lower.starts_with("https://") { 8 } else { 7 };
        let rest = trimmed.get(scheme_len..)?;
        let (host, path) = rest.split_once('/')?;
        let host_lower = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
        let production = matches!(
            host_lower.as_str(),
            "app.lumen.dev" | "share.lumen.dev" | "share.onlumen.dev"
        );
        let local = host_lower == "localhost" || host_lower == "127.0.0.1";
        if !production && !local {
            return None;
        }
        format!("/{path}")
    } else {
        return None;
    };
    let path_lower = path.to_ascii_lowercase();
    let prefix = format!("/{kind}/share/");
    if !path_lower.starts_with(&prefix) {
        return None;
    }
    let rest = path[prefix.len()..].trim_end_matches('/');
    if rest.is_empty() || rest.contains('/') || !valid_id(rest) {
        return None;
    }
    Some(rest.to_owned())
}

/// Canonical routed link for share URLs and bare ids, for launcher routing.
#[must_use]
pub fn canonical_share_link(text: &str) -> Option<String> {
    for kind in ["skills", "bots"] {
        if (text.contains(&format!("/{kind}/share/"))
            || text.to_ascii_lowercase().starts_with("lumen:"))
            && let Some(id) = parse_share_id(text, kind)
        {
            let route = if kind == "skills" { "skills" } else { "bots" };
            return Some(format!("lumen://{route}/share/{id}"));
        }
    }
    None
}

/// Parse a routed link. `None` for anything else, including `lumen://open` (handled by the
/// launcher) and malformed or oversized links.
#[must_use]
pub fn parse(text: &str) -> Option<DeepLink> {
    let text = text.trim();
    if text.len() > MAX_LINK_BYTES {
        return None;
    }
    let rest = text
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("lumen://"))
        .and_then(|_| text.get(8..))?;
    let (route, query) = rest.split_once('?').unwrap_or((rest, ""));
    let segments: Vec<&str> = route.trim_matches('/').split('/').collect();
    let params = parse_query(query)?;
    match segments.as_slice() {
        ["skills", "share", id] => valid_id(id).then(|| DeepLink::SkillShare {
            id: (*id).to_owned(),
        }),
        ["bots", "share", id] => valid_id(id).then(|| DeepLink::BotShare {
            id: (*id).to_owned(),
        }),
        ["bot", "access-request"] => {
            let token = param(&params, "t")?;
            valid_id(token).then(|| DeepLink::BotAccessRequest {
                token: token.to_owned(),
            })
        }
        ["bot", id] if valid_id(id) => {
            let item = match param(&params, "botItem") {
                Some(value) => Some(parse_item_number(value)?),
                None => None,
            };
            let conversation = match param(&params, "conversation") {
                Some(value) => Some(parse_conversation(value)?),
                None => None,
            };
            Some(DeepLink::Bot {
                id: (*id).to_owned(),
                item,
                conversation,
            })
        }
        [source @ ("github" | "linear"), "link"] => {
            let token = param(&params, "t")?;
            valid_id(token).then(|| DeepLink::ConnectorLink {
                source: if *source == "github" {
                    ConnectorSource::Github
                } else {
                    ConnectorSource::Linear
                },
                token: token.to_owned(),
            })
        }
        ["plugins"] => Some(DeepLink::PluginInstall {
            key: String::new(),
            catalog: PluginCatalog::Official,
        }),
        ["plugins", key] if valid_plugin_key(key) => {
            let catalog = match param(&params, "catalog") {
                None | Some("official") => PluginCatalog::Official,
                Some("community") => PluginCatalog::Community,
                Some(url) => PluginCatalog::Url(valid_catalog_url(url)?),
            };
            Some(DeepLink::PluginInstall {
                key: (*key).to_owned(),
                catalog,
            })
        }
        ["settings"] => Some(DeepLink::Settings { pane: None }),
        ["settings", pane] if valid_id(pane) => Some(DeepLink::Settings {
            pane: Some((*pane).to_ascii_lowercase()),
        }),
        _ => None,
    }
}

/// Whether `text` is shaped like a routed link (valid or not), so a malformed one still gets
/// an error message instead of being treated as a path.
#[must_use]
pub fn is_routed_link(text: &str) -> bool {
    let text = text.trim();
    let Some(rest) = text
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("lumen://"))
        .and_then(|_| text.get(8..))
    else {
        return false;
    };
    let head = rest.split(['/', '?']).next().unwrap_or("");
    !head.eq_ignore_ascii_case("open") && !head.is_empty()
}

fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ID_BYTES
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A plugin key is `publisher.name`: dotted identifier parts.
fn valid_plugin_key(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ID_BYTES
        && text.contains('.')
        && !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn valid_catalog_url(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    (text.len() <= MAX_CATALOG_BYTES
        && lower.starts_with("https://")
        && text.bytes().all(|b| (0x21..0x7f).contains(&b)))
    .then(|| text.to_owned())
}

fn parse_item_number(text: &str) -> Option<u32> {
    let valid = !text.starts_with('0')
        && text.len() <= 9
        && !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| text.parse().ok()).flatten()
}

fn parse_conversation(text: &str) -> Option<(String, String)> {
    let (source, id) = text.split_once(':')?;
    let known = matches!(
        source,
        "slack" | "discord" | "telegram" | "github" | "linear" | "imessage" | "webhook"
    );
    (known
        && !id.is_empty()
        && id.len() <= MAX_EXTERNAL_ID_BYTES
        && id.bytes().all(|b| (0x21..0x7f).contains(&b)))
    .then(|| (source.to_owned(), id.to_owned()))
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn parse_query(query: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.push((percent_decode(key)?, percent_decode(value)?));
    }
    Some(out)
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = text.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_links_carry_one_strict_id() {
        assert_eq!(
            parse("lumen://skills/share/ab_C-9"),
            Some(DeepLink::SkillShare {
                id: "ab_C-9".into()
            })
        );
        assert_eq!(
            parse("LUMEN://bots/share/x1/"),
            Some(DeepLink::BotShare { id: "x1".into() })
        );
        for bad in [
            "lumen://skills/share/",
            "lumen://skills/share/a b",
            "lumen://skills/share/../x",
            "lumen://skills/share/a/b",
            "lumen://skills/shared/a",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn share_ids_parse_from_bare_ids_and_share_pages() {
        assert_eq!(
            parse_share_id("ab_C-9", "skills").as_deref(),
            Some("ab_C-9")
        );
        assert_eq!(
            parse_share_id("lumen://skills/share/ab_C-9", "skills").as_deref(),
            Some("ab_C-9")
        );
        assert_eq!(
            parse_share_id("https://share.lumen.dev/bots/share/x1", "bots").as_deref(),
            Some("x1")
        );
        assert_eq!(
            parse_share_id("https://app.lumen.dev/skills/share/abc/", "skills").as_deref(),
            Some("abc")
        );
        assert_eq!(
            parse_share_id("https://evil.invalid/skills/share/x", "skills"),
            None
        );
        assert_eq!(parse_share_id("not a share", "skills"), None);
        assert_eq!(
            canonical_share_link("https://share.lumen.dev/skills/share/abc"),
            Some("lumen://skills/share/abc".to_owned())
        );
        assert_eq!(
            parse("lumen://plugins"),
            Some(DeepLink::PluginInstall {
                key: String::new(),
                catalog: PluginCatalog::Official
            })
        );
    }

    #[test]
    fn plugin_links_pick_the_catalog() {
        assert_eq!(
            parse("lumen://plugins/acme.tool"),
            Some(DeepLink::PluginInstall {
                key: "acme.tool".into(),
                catalog: PluginCatalog::Official
            })
        );
        assert_eq!(
            parse("lumen://plugins/acme.tool?catalog=community"),
            Some(DeepLink::PluginInstall {
                key: "acme.tool".into(),
                catalog: PluginCatalog::Community
            })
        );
        assert_eq!(
            parse("lumen://plugins/acme.tool?catalog=https%3A%2F%2Fcatalog.test%2Fa.git"),
            Some(DeepLink::PluginInstall {
                key: "acme.tool".into(),
                catalog: PluginCatalog::Url("https://catalog.test/a.git".into())
            })
        );
        for bad in [
            "lumen://plugins/acme",
            "lumen://plugins/.acme.tool",
            "lumen://plugins/acme..tool",
            "lumen://plugins/acme.tool?catalog=http%3A%2F%2Fcatalog.test",
            "lumen://plugins/acme.tool?catalog=file%3A%2F%2F%2Ftmp",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
