# Roadmap and open items

Open and unverified items based on the current tree and verification scope. Remove entries as they land and add new ones in the same format.

## Agent and conversation

- No diff-based edits with rollback; tool writes only check a per-file hash
- No automatic context compaction; the 24-message cap remains
- No cross-turn tool-result memory
- No web fetch tool
- No direct Anthropic or Gemini provider; only OpenGateway, Lumen Native, Codex CLI, Claude CLI, and Ollama adapters
- No image attachments
- No MCP resources or prompts; tool calls only
- No real attachments or approvals stored in transcripts
- Provider errors still cross some boundaries as `ChatEvent::Error(String)` and are interpreted in state

## Secondary agent platform

- No real external harness adapters; only the deterministic scripted harness
- No OS sandbox (Landlock, seccomp, namespaces, microVM); current scope check is simulated
- No durable event log or restart recovery; approvals and runs live in memory
- No credential broker or egress proxy; only policy and redaction contracts
- No web or messenger approval clients

## Storage and performance

- `sessions.json` is still fully rewritten; one-message save at 50k messages is about 107.9 ms
- Sessions over 64 MiB still parse slowly
- No viewer scrollbar and no 2x capture of a large-file viewer thumb; markdown preview stays capped at 1,200 lines
- Chat estimate reflects the code-wrap toggle, but a block entering the window can delay an update
- Store load and save peak memory is still proportional to the whole store
- Hit-target and text-primitive string allocations can be reduced further (some `Arc<str>` already applied)
- Some file-tree work still runs on the UI thread (`remove_dir_all` and similar)
- Automation schedules lack full IANA time-zone and DST precision
- Some `lumen-state` APIs still return `Result<_, String>`
- About 3,900 inline literals remain in view code
- Duplicate `edit.gutter.*` keys need cleanup

## Editor and terminal

- No multi-tab or split editors, no multi-cursor
- No JSON or CSV structured views
- No OSC 133 shell integration
- No JPEG or PDF preview
- No breadcrumbs
- Terminal splits mirroring the active tab need refinement
- Some terminal scrollback and editor click metrics are not tied to the new settings
- Notification sound appears on the test button only; verify other paths
- No reduced-motion preference support
- Pressed-state painting is incomplete
- Window height below 640 clips content
- Vim 3-set Korean and some `H`/`M`/`L` wrapped-row details remain outside the corpus
- DAP verified only with lldb-dap and debugpy; codelldb, dlv, and js-debug unverified
- DAP function-key chords untested in a live window; some Debug panel hints are macOS-only

## UI and accessibility

- No live VoiceOver, AT-SPI, or UIA verification
- The composer does not use the framework `El::text_input` (multi-line, pixel mapping, selection model)
- Menu focus uses app-state requests rather than AccessKit tree focus
- No `listbox` role on picker lists
- Table and text-range semantics can be extended
- Scene list has grown to 93, while the automatic pixel gate covers 17 scenes
- macOS fullscreen, snap, inactive traffic lights, and some Finder drag-and-drop untested
- macOS first-key jamo is covered by a repair layer; winit root fix needed. 3-set Korean, Chinese, and Japanese unverified
- No macOS app menu (needs a new dependency)
- No URL scheme or file association

## Platform and security

- Windows and Linux are type-checked only; interactive window, GPU, input, IME, linking, and packaging unverified
- No Windows packaging script
- No macOS notarization or Developer ID signing
- No real TLS proxy or real-device PWA end-to-end verification; real-browser `Secure` cookie path unverified
- Remote SSH accepts `authorized_keys` options (`from=`, `command=`) without enforcing them
- Unauthenticated SSH connections share the 24 h inactivity timeout
- Policy path comparison is lexical; symlink resolution belongs to an OS sandbox
- Mutation coverage for words, TZif, and URL policy is unverified
- Companion approval revoke from another device takes up to 15 s to appear

## Developer tooling

- No nightly scoped `cargo-mutants` job
- No `cargo-semver-checks` baseline tag
- No release tags or pipeline
- CI Linux jobs compile and run headless tests only
- `cargo udeps` and `cargo deny` advisories require network access
