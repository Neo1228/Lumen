//! What a server told us in its `initialize` result, reduced to what the editor uses.

use serde_json::Value;

use super::PositionEncoding;

/// How the server wants document changes (`TextDocumentSyncKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncKind {
    None,
    #[default]
    Full,
    Incremental,
}

/// Completion options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionCaps {
    pub triggers: Vec<char>,
    pub resolve: bool,
}

/// Signature help options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignatureCaps {
    pub triggers: Vec<char>,
    pub retriggers: Vec<char>,
}

/// Negotiated capabilities of one server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerCaps {
    pub name: String,
    pub encoding: PositionEncoding,
    pub sync: SyncKind,
    pub save: bool,
    pub hover: bool,
    pub definition: bool,
    pub completion: Option<CompletionCaps>,
    /// `Some(prepare_support)` when renaming works.
    pub rename: Option<bool>,
    pub formatting: bool,
    pub references: bool,
    pub implementation: bool,
    pub type_definition: bool,
    pub document_symbols: bool,
    pub workspace_symbols: bool,
    pub signature_help: Option<SignatureCaps>,
    /// `Some(resolve_provider)` when code actions work.
    pub code_actions: Option<bool>,
    /// Commands the server runs for `workspace/executeCommand` (empty: it offers none).
    pub commands: Vec<String>,
    pub inlay_hints: bool,
    pub semantic_tokens: bool,
    /// `semanticTokensProvider.legend.tokenTypes`, in the server's own order.
    pub semantic_token_types: Vec<String>,
}

fn char_list(value: Option<&Value>) -> Vec<char> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|c| c.as_str()?.chars().next())
                .collect()
        })
        .unwrap_or_default()
}

fn provider(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(on)) => *on,
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

impl ServerCaps {
    /// Read the `InitializeResult`.
    pub fn from_initialize(result: &Value) -> Self {
        let caps = result.get("capabilities").unwrap_or(&Value::Null);
        let sync_value = caps.get("textDocumentSync");
        let (sync, save) = match sync_value {
            Some(Value::Number(kind)) => (kind_from(kind.as_u64()), false),
            Some(Value::Object(options)) => (
                kind_from(options.get("change").and_then(Value::as_u64)),
                provider(options.get("save")),
            ),
            _ => (SyncKind::Full, false),
        };
        let completion = caps
            .get("completionProvider")
            .filter(|v| v.is_object())
            .map(|options| CompletionCaps {
                triggers: char_list(options.get("triggerCharacters")),
                resolve: options
                    .get("resolveProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        let rename = match caps.get("renameProvider") {
            Some(Value::Bool(true)) => Some(false),
            Some(Value::Object(options)) => Some(
                options
                    .get("prepareProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        Self {
            name: result
                .get("serverInfo")
                .and_then(|info| info.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            encoding: caps
                .get("positionEncoding")
                .and_then(Value::as_str)
                .and_then(PositionEncoding::from_wire)
                .unwrap_or_default(),
            sync,
            save,
            hover: provider(caps.get("hoverProvider")),
            definition: provider(caps.get("definitionProvider")),
            completion,
            rename,
            formatting: provider(caps.get("documentFormattingProvider")),
            references: provider(caps.get("referencesProvider")),
            implementation: provider(caps.get("implementationProvider")),
            type_definition: provider(caps.get("typeDefinitionProvider")),
            document_symbols: provider(caps.get("documentSymbolProvider")),
            workspace_symbols: provider(caps.get("workspaceSymbolProvider")),
            signature_help: caps
                .get("signatureHelpProvider")
                .filter(|v| v.is_object())
                .map(|options| SignatureCaps {
                    triggers: char_list(options.get("triggerCharacters")),
                    retriggers: char_list(options.get("retriggerCharacters")),
                }),
            code_actions: match caps.get("codeActionProvider") {
                Some(Value::Bool(true)) => Some(false),
                Some(Value::Object(options)) => Some(
                    options
                        .get("resolveProvider")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                ),
                _ => None,
            },
            commands: caps
                .get("executeCommandProvider")
                .and_then(|p| p.get("commands"))
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            inlay_hints: provider(caps.get("inlayHintProvider")),
            semantic_tokens: caps
                .get("semanticTokensProvider")
                .is_some_and(Value::is_object),
            semantic_token_types: caps
                .get("semanticTokensProvider")
                .and_then(|provider| provider.get("legend"))
                .and_then(|legend| legend.get("tokenTypes"))
                .and_then(Value::as_array)
                .map(|types| {
                    types
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

fn kind_from(kind: Option<u64>) -> SyncKind {
    match kind {
        Some(0) => SyncKind::None,
        Some(2) => SyncKind::Incremental,
        _ => SyncKind::Full,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn capabilities_read_both_the_short_and_the_object_forms() {
        let caps = ServerCaps::from_initialize(&json!({
            "serverInfo": {"name": "stub"},
            "capabilities": {
                "positionEncoding": "utf-8",
                "textDocumentSync": {"change": 2, "save": {"includeText": false}},
                "hoverProvider": true,
                "definitionProvider": {"workDoneProgress": false},
                "completionProvider": {"triggerCharacters": [".", ":"], "resolveProvider": true},
                "renameProvider": {"prepareProvider": true},
                "documentFormattingProvider": false
            }
        }));
        assert_eq!(caps.name, "stub");
        assert_eq!(caps.encoding, PositionEncoding::Utf8);
        assert_eq!((caps.sync, caps.save), (SyncKind::Incremental, true));
        assert!(caps.hover && caps.definition && !caps.formatting);
        assert_eq!(
            caps.completion
                .as_ref()
                .map(|c| (c.triggers.clone(), c.resolve)),
            Some((vec!['.', ':'], true))
        );
        assert_eq!(caps.rename, Some(true));
        let old = ServerCaps::from_initialize(
            &json!({"capabilities": {"textDocumentSync": 1, "renameProvider": true}}),
        );
        assert_eq!(
            (old.sync, old.rename, old.encoding),
            (SyncKind::Full, Some(false), PositionEncoding::Utf16)
        );
        let rich = ServerCaps::from_initialize(&json!({"capabilities": {
            "referencesProvider": true, "implementationProvider": {}, "typeDefinitionProvider": true,
            "documentSymbolProvider": true, "workspaceSymbolProvider": {"resolveProvider": true},
            "signatureHelpProvider": {"triggerCharacters": ["(", ","], "retriggerCharacters": [")"]},
            "codeActionProvider": {"resolveProvider": true},
            "executeCommandProvider": {"commands": ["a.b", "c.d"]},
            "inlayHintProvider": true
        }}));
        assert!(
            rich.references
                && rich.implementation
                && rich.type_definition
                && rich.document_symbols
                && rich.workspace_symbols
                && rich.inlay_hints
                && !rich.semantic_tokens
        );
        let semantic = ServerCaps::from_initialize(&json!({"capabilities": {
            "semanticTokensProvider": {"legend": {"tokenTypes": ["keyword", "number"]}}
        }}));
        assert!(semantic.semantic_tokens);
        assert_eq!(semantic.semantic_token_types, ["keyword", "number"]);
        assert_eq!(
            rich.signature_help,
            Some(SignatureCaps {
                triggers: vec!['(', ','],
                retriggers: vec![')']
            })
        );
        assert_eq!(rich.code_actions, Some(true));
        assert_eq!(rich.commands, ["a.b", "c.d"]);
        let plain =
            ServerCaps::from_initialize(&json!({"capabilities": {"codeActionProvider": true}}));
        assert_eq!(
            (plain.code_actions, plain.signature_help),
            (Some(false), None)
        );
        let none = ServerCaps::from_initialize(&json!({"capabilities": {"textDocumentSync": 0}}));
        assert_eq!(none.sync, SyncKind::None);
        assert_eq!(
            ServerCaps::from_initialize(&Value::Null).sync,
            SyncKind::Full,
            "no capabilities: be safe and send everything"
        );
    }
}
