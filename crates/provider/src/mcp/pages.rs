//! Reading every page of an MCP list, for both transports.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::mcp::content::{MAX_PROMPTS, MAX_RESOURCES};
use crate::mcp::error::McpError;
use crate::mcp::jsonrpc::tools_list_params;
use crate::mcp::manager::{MAX_TOOL_PAGES, MAX_TOOLS};

/// One kind of list a server offers.
#[derive(Clone, Copy)]
pub(super) struct Listing {
    method: &'static str,
    /// The result field that holds the items.
    field: &'static str,
    max: usize,
}

impl Listing {
    pub(super) const TOOLS: Self = Self {
        method: "tools/list",
        field: "tools",
        max: MAX_TOOLS,
    };
    pub(super) const RESOURCES: Self = Self {
        method: "resources/list",
        field: "resources",
        max: MAX_RESOURCES,
    };
    pub(super) const SKILLS: Self = Self {
        method: "skills/list",
        field: "skills",
        max: MAX_PROMPTS,
    };
    pub(super) const PROMPTS: Self = Self {
        method: "prompts/list",
        field: "prompts",
        max: MAX_PROMPTS,
    };
}

/// A list read from a server.
pub(super) struct Pages<T> {
    /// Sorted by the caller's key, so a server that answers in another order each time still
    /// gives the same request prefix: the protocol asks for a deterministic order but cannot
    /// make servers keep it.
    pub(super) items: Vec<T>,
    /// The shortest `ttlMs` of the pages: the list is read again as a whole, so it is stale when
    /// its first page is. Zero when a page named none.
    pub(super) ttl_ms: u64,
}

/// Follow `nextCursor` through `listing`, asking `list` for each page and keeping what `accept`
/// returns for an item, up to the listing's cap.
pub(super) fn collect<C, T>(
    client: &mut C,
    listing: Listing,
    list: fn(&mut C, &str, Value) -> Result<Value, McpError>,
    mut accept: impl FnMut(&mut C, &Value) -> Option<T>,
    key: fn(&T) -> &str,
) -> Result<Pages<T>, McpError> {
    let mut items = Vec::new();
    let mut ttl_ms = u64::MAX;
    let mut cursor: Option<String> = None;
    let mut seen_cursors = BTreeSet::new();
    for _page in 0..MAX_TOOL_PAGES {
        let result = list(client, listing.method, tools_list_params(cursor.as_deref()))?;
        let Some(page) = result.get(listing.field).and_then(Value::as_array) else {
            return Err(McpError::Message(format!(
                "{} result missing {} array",
                listing.method, listing.field
            )));
        };
        ttl_ms = ttl_ms.min(result.get("ttlMs").and_then(Value::as_u64).unwrap_or(0));
        for item in page {
            if items.len() >= listing.max {
                break;
            }
            if let Some(item) = accept(client, item) {
                items.push(item);
            }
        }
        let next = result
            .get("nextCursor")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|next| !next.is_empty())
            .map(str::to_string);
        let Some(next) = next else {
            break;
        };
        if items.len() >= listing.max || !seen_cursors.insert(next.clone()) {
            break;
        }
        cursor = Some(next);
    }
    items.sort_by(|a, b| key(a).cmp(key(b)));
    Ok(Pages { items, ttl_ms })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A server with scripted pages; each request is answered by the next one.
    struct Scripted(Vec<Value>);

    fn page(server: &mut Scripted, _method: &str, _params: Value) -> Result<Value, McpError> {
        Ok(server.0.remove(0))
    }

    #[test]
    fn pages_are_joined_sorted_and_as_fresh_as_the_shortest_one() {
        let mut server = Scripted(vec![
            json!({"tools": ["b", "c"], "nextCursor": "2", "ttlMs": 9_000}),
            json!({"tools": ["a"], "ttlMs": 60_000}),
        ]);
        let read = collect(
            &mut server,
            Listing::TOOLS,
            page,
            |_, item| item.as_str().map(str::to_owned),
            |name| name,
        );
        let read = read.ok().map(|pages| (pages.items, pages.ttl_ms));
        assert_eq!(
            read,
            Some((["a", "b", "c"].map(str::to_owned).to_vec(), 9_000))
        );
    }

    #[test]
    fn a_repeated_cursor_ends_the_listing() {
        let again = json!({"prompts": ["a"], "nextCursor": "same"});
        let mut server = Scripted(vec![again.clone(), again]);
        let read = collect(
            &mut server,
            Listing::PROMPTS,
            page,
            |_, item| item.as_str().map(str::to_owned),
            |name| name,
        );
        assert_eq!(
            read.ok().map(|pages| (pages.items.len(), pages.ttl_ms)),
            Some((2, 0))
        );
    }
}
