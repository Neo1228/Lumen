# Roadmap and open items

Open and unverified items based on the current tree and verification scope. Remove entries as they land and add new ones in the same format.

## Agent and conversation

- Approval cards and file previews are not stored in transcripts; only tool notes and usage are
- Provider errors still cross some boundaries as `ChatEvent::Error(String)` and are interpreted in state

## Secondary agent platform

- No real external harness adapters; only the deterministic scripted harness
- No OS sandbox (Landlock, seccomp, namespaces, microVM); current scope check is simulated
- No durable event log or restart recovery; approvals and runs live in memory
- No credential broker or egress proxy; only policy and redaction contracts
- No web or messenger approval clients

## Storage and performance

- Sessions over 64 MiB still parse slowly
- No viewer scrollbar or 2x capture of a large-file viewer thumb; markdown preview renders a windowed block set without a scroll thumb
- Chat estimate reflects the code-wrap toggle, but a block entering the window can delay an update
- Store load and save peak memory is still proportional to the whole store
- Hit-target and text-primitive string allocations can be reduced further (some `Arc<str>` already applied)
- Some file-tree work still runs on the UI thread (`remove_dir_all` and similar)
- Automation schedules lack full IANA time-zone and DST precision
- Some `lumen-state` APIs outside `persist`, `files` and `git` still return `Result<_, String>`
- About 3,900 inline literals remain in view code

## Editor and terminal

- No PDF preview; WebP animations preview their first frame only
- Terminal split focus and pane switching can still feel surprising when a pane is hidden
- Vim 3-set Korean and some `H`/`M`/`L` wrapped-row details remain outside the corpus
- DAP verified only with lldb-dap and debugpy; codelldb, dlv, and js-debug unverified
- DAP function-key chords untested in a live window; some Debug panel hints are macOS-only

## UI and accessibility

- No live VoiceOver, AT-SPI, or UIA session: `scripts/ax_check.sh` proves the macOS tree and action path through the system accessibility API, not how a screen reader speaks it; Linux and Windows adapters compile but have never run
- The terminal exposes its visible lines as text (the editor body is not verified live) and neither reports a caret or selection to the platform; vertical scroll requests from assistive technology are not handled; the host High Contrast flag has no channel to the tree
- The composer does not use the framework `El::text_input` (multi-line, pixel mapping, selection model)
- Menu focus uses app-state requests rather than AccessKit tree focus
- No `listbox` role on picker lists
- Table and text-range semantics can be extended
- macOS fullscreen, snap, inactive traffic lights, and some Finder drag-and-drop untested
- macOS first-key jamo is covered by a repair layer; winit root fix needed. 3-set Korean, Chinese, and Japanese unverified
- The native macOS menu bar is built with `muda`; its rows are English only (the in-window bar's labels are not in the message catalog yet), and the Full Screen row has no shortcut because chords cannot express Control+Command
- URL scheme and file associations are declared in the macOS bundle, Linux desktop entry and Windows zip notes; a Windows installer that writes registry associations is still open

## Platform and security

- Windows and Linux CI builds and runs the headless smoke checks; interactive window, GPU, input, decorations, and IME remain unverified
- No macOS notarization or Developer ID signing
- Companion TLS and PWA installability are covered by in-process rustls handshakes, wrong-CA rejection, expiry rotation and an opt-in headless Chrome CDP run; a physical phone and an external TLS proxy remain unverified
- Remote SSH accepts `authorized_keys` options (`from=`, `command=`) without enforcing them
- Unauthenticated SSH connections share the 24 h inactivity timeout
- Policy path comparison is lexical; symlink resolution belongs to an OS sandbox
- Mutation coverage for words, TZif, and URL policy is unverified
- Companion approval revoke from another device takes up to 15 s to appear

## Developer tooling

- No nightly scoped `cargo-mutants` job
- No `cargo-semver-checks` baseline tag
- No release tags yet; the tag-driven release workflow exists and is unverified until the first tag push
- CI Linux smoke runs the built binary headlessly under xvfb when present; interactive Linux host stays unverified
- `cargo udeps` and `cargo deny` advisories require network access
