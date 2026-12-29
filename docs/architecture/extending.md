# Extending Lumen

Where a new provider, agent, connector, forge or MCP transport goes. Paths are under `crates/`.

## LLM provider

1. Write `provider/src/<name>.rs`: `PROVIDER_ID`, `models()` and a `send_<name>` function that
   turns a `ChatRequest` into `ChatEvent`s. Read server-sent events with `sse::SseReader`.
2. Declare the module in `provider/src/lib.rs`.
3. Add one row to `PROVIDERS` in `provider/src/registry/table.rs`. Start from `..BASE` and set
   what differs. The row order is the model list order.

The row drives listing, dispatch, the administrator's provider and base-URL rules, the privacy
list, effort levels, built-in tools, token counting and transcription. Its tests are at the end of
the same file.

A provider that needs an API key or a base URL of its own also needs a field on
`ProviderRegistry` (`registry/mod.rs`) and its variables in `provider/src/config/gateway.rs`.

## Agent CLI in a terminal tab

1. Add an `AgentSpec` to `AGENTS` in a group file under `lumen-agents/src/catalog/`, list it in `AGENTS`
   (`catalog.rs`) and raise the array length. Status hooks, process detection and title keywords are
   one `AgentHooks` row in `lumen-agent-status/src/agents.rs`.
2. Only for new behaviour, add a variant in `lumen-agents/src/spec.rs` (`TrustKind`,
   `ReadySignal`, `PromptInjection`) and handle it where the compiler asks.

`lumen-agents/tests/catalog.rs` checks that ids and commands are unique and entries complete.

## Agent driven over ACP

Add an `AcpSpec` to `BUILTIN` in `provider/src/agentproto/catalog.rs`; per-agent differences go in
`provider/src/agentproto/acp_quirks.rs`. Users add their own in `acp_agents.json` in the data
directory, with no code change.

## Bot connector

1. Write `lumen-bots/src/connector/<name>.rs` with a `spawn` function (returns the `Poster` and
   the thread) and a `pub(super) const SPEC: ConnectorSpec`.
2. Declare the module in `connector/mod.rs` and add one line to `connectors!` in
   `connector/kind.rs`.
3. Say how its settings form differs from a plain bot account in the spec's `form`
   (`ConnectorForm::BOT` is the default). Only a new one-click setup step needs a `SetupKind`
   variant and its arm in `State::bots_run_connector_setup`.

## Code host (forge)

1. Add the `ForgeKind` variant in `lumen-integrations/src/forge/remote.rs`, fill the arms the
   compiler asks for, and add its host names to `kind_for_host` (not compiler-checked).
2. Write `forge/<name>.rs` implementing `HostedReview` (REST) or `Forge` (CLI).
3. Return it from `forge_for_remote` in `forge/mod.rs`.

A host with a stored account also needs a `Provider` variant in `accounts.rs`, its row in
`accounts/spec.rs` (description, form fields, sign-in buttons), a branch in `connect.rs` and a
brand colour in `apps/lumen/src/view/settings/integrations.rs`. Report a refused token as
`IntegrationsError::Rejected` (`FailureKind::error` does this for HTTP 401).

## Settings pane, page or inspector tab

1. Add the variant and its row to `panes!` in `lumen-state/src/pane_kinds.rs`. A settings pane
   also needs its slug and title in the i18n pane table.
2. Add the arm the compiler asks for in `apps/lumen/src/view/panes.rs` and write the module it
   points to.
3. Make its rows searchable: append to `lumen-state/src/settings/search_entries/more.rs`.

## MCP transport

1. Write `provider/src/mcp/<name>_transport.rs` with the methods of `McpSession`.
2. Add the type to `sessions!` and a branch to `connect` in `provider/src/mcp/session.rs`.
3. Add the settings that select it to `McpServerConfig` in `provider/src/mcp/config.rs`.
