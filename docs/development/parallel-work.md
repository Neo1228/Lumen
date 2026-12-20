# Parallel work: owners, parts and shared files

About twelve agents edit this repository at once, each in its own worktree, and the branches are
joined with `git merge`. A merge conflicts only when two branches change the same lines, so the
layout removes every place where two owners would write to the same lines:

- Every owner has a fixed set of files and directories (`docs/development/ownership.tsv`).
- Every list that used to be one shared table (messages, scenes, shortcuts, settings search rows,
  background jobs, module declarations, changelog) now has one **part file per owner**. The parts
  are merged by code at start-up, so adding an entry touches only the owner's own file.
- The few files that cannot be split are **shared registry files** ("shared hot"). Nobody edits them
  except the owner named **Fixup**, who runs last.

`scripts/ownership_check.sh <Owner>` fails when a branch touches a shared file or a file outside its
owner's globs. Run it before every commit and before reporting the work as done.

## Owners

| Owner | Area (the exact globs are in `docs/development/ownership.tsv`) |
| --- | --- |
| `SidebarHome` | Shell (sidebar, rail, header, workspaces list), menus, overlays and dialogs, onboarding, tour, toasts, rail pages (Tasks, Stats, History, Skills, Artifacts, Dashboard, Inbox), the Jump palette |
| `ChatAgents` | Chat transcript, composer, approvals, questions, queue and todo panels, pickers, agent and bot state, `crates/provider`, agent crates, orchestration, session tabs and panes |
| `SettingsA` | Settings panes General, Appearance, Agent, Accounts, Bots, MCP, Extensions and Plugins; general and pane preferences; Settings and theme guides |
| `SettingsB` | The remaining Settings panes (Terminal, Git, Repository, Browser, Voice, Remote, Mobile, Sharing, Skills, Usage, Tasks, About, Experimental and the rest), the Shortcuts pane and keymap view |
| `EditorFiles` | `crates/lumen-editor`, editor, files, viewers, notes, search, LSP and debugging state, the inspector views |
| `Git` | Source control, diffs, forge pages, pull requests, worktrees and branches |
| `TerminalBrowser` | `crates/lumen-terminal`, terminal, floating terminal, browser, ports, remote hosts, dock, status-bar popovers |
| `PlatformCli` | `crates/lumen-cli`, platform services, IPC, MCP server, updater, notifications, plugins host, packaging scripts, CI workflows |
| `A11yI18n` | Focus and accessibility (`crates/ui`, framework accessibility, IME), i18n core and language detection, fonts, the view localisation lint |
| `Pixel` | `crates/render`, `crates/ui`, `crates/framework` (except what `A11yI18n` and `Motion` own), widgets, theme tokens, icons, pixel gate |
| `Motion` | Animation in `crates/ui/src/runtime/animate*`, `theme_tokens_motion.rs`, enter and spinner widgets; views use it through those helpers only |
| `Fixup` | Every shared registry file, listed below, plus the final merge reconciliation |

If a change needs a file another owner holds, do not edit it: write a request (see
[Requests to another owner or to Fixup](#requests-to-another-owner-or-to-fixup)).

## Hard rules

1. **Existing ids and rows stay where they are.** `i18n/catalog.rs`, the ten `i18n/lang_<code>.rs`
   files, `BASE_SCENES`, the base keymap rows, `BASE_SETTINGS_ENTRIES` and `BASE_JOBS` are frozen.
   A test (`i18n::parts::tests::the_base_catalog_and_overlays_stay_frozen`) fails when the i18n base
   grows. New things go into a part file.
2. **Never edit a shared file.** The list is in
   [Shared registry files](#shared-registry-files). `scripts/ownership_check.sh <Owner>` reports
   each one.
3. **New modules go into your `<owner>_parts` module**, not into `lib.rs`, `view/mod.rs` or a
   `tests/mod.rs`. New files outside your globs are refused by the check, so they live under your
   `<owner>_parts/` directories.
4. **One changelog fragment per change**, never `CHANGELOG.md`.
5. **Only the owner's part files carry the owner's rows.** Do not add rows to another owner's part
   file, even to "help": two agents then write to the same file.
6. Keep the usual rules: no `unsafe`, no `unwrap`/`expect`/`panic!` outside tests, Conventional
   Commit subjects, small commits, `cargo fmt`, `clippy` clean.

Owner names in file names are snake case: `sidebar_home`, `chat_agents`, `settings_a`,
`settings_b`, `editor_files`, `git`, `terminal_browser`, `platform_cli`, `a11y_i18n`, `pixel`,
`motion`, `fixup`.

## Recipes

Replace `<owner>` with your snake-case owner name in every path.

### Add a user-facing string

Add one entry to `crates/lumen-state/src/i18n/parts/<owner>.rs`. One entry holds the English source
and all ten translations, so a message is never half translated:

```rust
msg!("<owner>.tab.colour_tip",
    en: "Colour of the tab", ko: "탭 색상", zh: "标签页颜色", zh_hant: "分頁顏色",
    ja: "タブの色", es: "Color de la pestaña", fr: "Couleur de l'onglet",
    pt: "Cor da guia", ru: "Цвет вкладки", tr: "Sekme rengi", de: "Farbe des Tabs"),
```

- Keep the entries of the file sorted by id, and start every id with `<owner>.` so two owners never
  pick the same id.
- The English text may contain `{name}` placeholders and `{n, plural, one {…} other {…}}` blocks.
  Every locale uses the same placeholder names. Locales with more plural categories list all of
  them (`docs/development/i18n-glossary.md`).
- Do not write literal `\u{…}` escapes inside the text; type the character.
- Use the id from code as before: `tr("<owner>.tab.colour_tip")` in views, `i18n::text(lang, id)`
  in state.
- A shortcut title or a settings-search title is looked up by its English text. Add a message whose
  `en` is exactly that title.

`cargo nextest run --offline -p lumen-state i18n::` checks: ids unique across the base catalog and
every part, sorted within a part, 100 % coverage for all locales, placeholder parity, plural
completeness, no literal escapes, and that the merged catalog resolves every part id.

### Add a scene

Add a row and its `impl State` helper to `crates/lumen-state/src/scenes/parts/<owner>.rs`:

```rust
use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("<owner>-tab-colour-menu", |state| state.scene_tab_colour_menu()),
];

impl crate::State {
    pub(crate) fn scene_tab_colour_menu(&mut self) {
        // put the state into the scene
    }
}
```

Scene names are lowercase kebab-case, unique across all owners (a test enforces it); prefix them
with the owner to keep that true. `lumen_state::scenes()` returns the frozen base scenes first, then
each owner's table in owner order. The view audits cover your scenes without any edit:
`view/tests/sweeps.rs` runs each sweep (fit audit, accessibility contract, robustness dimensions)
in 12 shards round-robin over the whole scene catalogue from `lumen_state::scenes()`, base scenes
and scene parts alike. A new scene joins the sweeps automatically. When a scene needs a reviewed
fit finding, add its identity to `apps/lumen/src/view/tests/fit_allow.d/<owner>.txt`.

### Add a keyboard shortcut

Add one `PartAction` to `crates/lumen-state/src/keymap/parts/<owner>.rs`:

```rust
use super::PartAction;
use crate::keymap::table::{Category, bindable};

pub(super) const ACTIONS: &[PartAction] = &[PartAction {
    def: bindable(
        "tab.colourMenu",
        "Colour the tab",
        Category::Tabs,
        &["Mod+Alt+K"],
        &["Mod+Alt+K"],
    ),
    run: |state| state.open_tab_colour_menu(),
}];
```

The row feeds chord dispatch, the Shortcuts pane, `/keys`, conflict detection and
`keybindings.json` like a base row. `.palette("command")`, `.scope(Scope::Editor)`, `.digits()` and
`.after_target()` chain as on base rows. Add the title as a message (see above). The `keymap` tests
check unique ids and no default chord clash across base rows and every part.

### Add a Settings search entry

Add `entry(pane, anchor, title, keywords)` to
`crates/lumen-state/src/settings/search_parts/<owner>.rs`:

```rust
pub(super) const ENTRIES: &[SettingsEntry] = &[
    entry(P::Terminal, "tab-colour", "Tab colour", "swatch palette label"),
];
```

The view gives the row the same `anchor`; the view test that renders every pane checks that each
anchor exists. A new settings **pane** (a `SettingsPane` variant) is a shared change: request it.

### Add a background job or per-frame poller

Add a `slot(...)` row and its wrapper functions to
`crates/lumen-state/src/tick/jobs_parts/<owner>.rs`:

```rust
pub(super) const SLOTS: &[JobSlot] = &[slot(
    "tab_colour_probe",
    &["TabColourProbe.rx"],      // struct fields the slot owns
    &["poll_tab_colour"],        // poll_* functions it drives
    Some(tab_colour_pending),
    poll_tab_colour,
    true,                        // settle_background_jobs waits for it
)];

fn poll_tab_colour(state: &mut State) -> bool { state.poll_tab_colour() }
fn tab_colour_pending(state: &State) -> bool { state.tab_colour_pending() }
```

The registration test in `tick/jobs.rs` still fails when a `*_job` / `*_rx` / `Receiver` field or a
`fn poll_*` anywhere in `lumen-state` is not named by some slot. Slot names must be unique.

### Add a module (state, view, tests)

| Where | Edit | File of the new module |
| --- | --- | --- |
| `lumen-state` | `crates/lumen-state/src/<owner>_parts.rs`: `mod tab_colour;` | `<owner>_parts/tab_colour.rs` |
| the app view | `apps/lumen/src/view/<owner>_parts.rs`: `pub(in crate::view) mod tab_colour;` | `view/<owner>_parts/tab_colour.rs` |
| `lumen-state` tests | `crates/lumen-state/src/tests/<owner>_parts.rs`: `mod tab_colour;` | `tests/<owner>_parts/tab_colour.rs` |
| view tests | `apps/lumen/src/view/tests/<owner>_parts.rs`: `mod tab_colour;` | `view/tests/<owner>_parts/tab_colour.rs` |

`pub use self::tab_colour::Item;` in `<owner>_parts.rs` makes an item reachable as
`lumen_state::<owner>_parts::Item`. The localisation lint (`view/i18n.rs`) scans every
`view/<owner>_parts` file for raw user-facing literals automatically. Your new files are inside
your globs; you never touch `lib.rs`, `view/mod.rs` or a `tests/mod.rs`.

### Add a field to `State`

Put the field into your `Ext` struct in `crates/lumen-state/src/<owner>_parts.rs` and read it as
`state.parts.<owner>.field`. `Ext` derives `Default`; give the field a type that has one. Anything
that must be saved goes through a request (`persist/` is shared).

### Add a changelog entry

Create `changelog.d/<owner>-<slug>.md`:

```text
section: Added
- **Tab colour picker** — a ten-colour swatch row in the tab context menu; the colour is saved
  with the tab and shown on the tab strip.
```

Sections: `Added`, `Changed`, `Fixed`, `Removed`, `Security`. Fixup runs
`scripts/changelog_assemble.sh --version <x.y.z>` at release time; it folds the fragments into a new
section of `CHANGELOG.md` and deletes them. `scripts/changelog_assemble.sh --check` validates the
fragments and runs inside `scripts/check_docs.sh`.

### Requests to another owner or to Fixup

A change that needs a shared or foreign file becomes a request file, in your own namespace:

```text
fixup.d/<owner>-<slug>.md
  File: crates/lumen-state/src/types.rs
  Add after `PickerKind::Jump`: `TabColour,`
  Why: the colour menu needs its own picker kind; used by view/<owner>_parts/tab_colour.rs
```

Fixup applies the requests last. Until then, write your code so it compiles without the shared
change when you can, or leave the call behind a clearly named function in your own parts.

### New crate or dependency

`Cargo.toml` files, `Cargo.lock` and the workspace member list are Fixup-owned: the root manifest
lists each member explicitly, because a glob would pick up stray directories inside `crates/`. Ask
for a dependency or a new crate in `fixup.d/`.

## Shared registry files

These files stay with Fixup because a change to them is a change to a table that all owners read.
The right-hand column says how an owner gets the effect without editing the file.

| Shared file | Why it is shared | What the owner does instead |
| --- | --- | --- |
| `crates/lumen-state/src/lib.rs` (`mod` list, `State` struct, constructor, re-exports) | one list and one struct | `<owner>_parts.rs` for modules and `state.parts.<owner>` for fields |
| `crates/lumen-state/src/owner_state.rs` | the `State.parts` struct | none needed |
| `crates/lumen-state/src/tests/mod.rs` | test module list | `tests/<owner>_parts.rs` |
| `apps/lumen/src/view/mod.rs`, `view/prelude.rs`, `view/tests/mod.rs` | module lists and `view()` | `view/<owner>_parts.rs`, `view/tests/<owner>_parts.rs`; a new top-level overlay or page hook is a request |
| `apps/lumen/src/main.rs` | the app entry | request |
| `i18n/catalog.rs`, `i18n/lang_*.rs`, `i18n/tests.rs` | frozen base catalog | `i18n/parts/<owner>.rs` |
| `scenes.rs`, `scenes/parts/mod.rs` | frozen base scenes and the registry | `scenes/parts/<owner>.rs` |
| `view/tests/{fit_audit,a11y,robustness,determinism,sweeps}.rs` | audit harness and whole-catalogue sweeps | none needed; `fit_allow.d/<owner>.txt` for reviewed findings |
| `keymap/{table,mod,actions,surface_actions,chord,disable,file}.rs`, `keymap/parts/mod.rs` | frozen base rows and dispatch | `keymap/parts/<owner>.rs` |
| `settings/nav.rs`, `settings.rs`, `settings/prefs.rs`, `settings/search_parts/mod.rs` | pane list, search list, preference struct | `settings/search_parts/<owner>.rs`; a new pane or preference is a request |
| `tick/{mod,jobs,io}.rs`, `tick/jobs_parts/mod.rs` | frozen base job registry | `tick/jobs_parts/<owner>.rs` |
| `view/settings/{mod,nav,rows,fields,select,link_row,metrics,glyphs,i18n}.rs` | row builders and the pane router used by every pane | a request; a change to a row builder affects every pane |
| `types.rs`, `model.rs`, `status.rs`, `errors.rs`, `util.rs`, `common.rs`, `session.rs`, `reads.rs`, `layout.rs`, `tasks.rs`, `drag.rs`, `clock.rs` (state) | shared enums and types | a request for a new variant or field |
| `persist/*`, `input/{mod,key,pointer}.rs` | storage schema and key/pointer dispatch | a request |
| `crates/lumen-core/*` (except text, markdown and git helpers), `crates/input/*` | shared foundations | a request |
| every `Cargo.toml`, `Cargo.lock` | dependencies | a request |
| `CHANGELOG.md`, `README.md`, `docs/README.md`, architecture and development docs, `docs/development/ownership.tsv` | single narrative | `changelog.d/` fragments; a docs change that belongs to a feature goes into that owner's guide pages |
| `.config/*`, `.cargo/*`, toolchain and lint files, `scripts/check_docs.sh` | gate configuration | a request |

The complete list is the `Fixup` block of `docs/development/ownership.tsv`.

### Files that could not be isolated

Some areas are split by *ownership* but still compile as one unit:

- **A changed enum**, such as `PickerKind`, `MenuAction`, `NavOverlay`, `SettingsPane`,
  `AppIcon` or `KeyInput`. Adding a variant edits the shared type, and an exhaustive `match` in the
  owner's own files then needs an arm. Ask Fixup for the variant first, or model the new state in
  your `Ext` instead.
- **The `State` constructor and `Prefs`** (preferences and their persistence). New preferences are
  Fixup requests.
- **The palette command table and the slash-command table** (`palette.rs`, `slash/table.rs`) belong
  to `SidebarHome` and `ChatAgents`. Two other owners adding commands there must ask those owners.
- **View sources shared by several features** (`view/text.rs`, `view/theme.rs`) belong to `Pixel`;
  ask `Pixel` for a helper.

## Test policy

Tests stay core and unit-level. Keep the suite small and fast:

- No new per-scene snapshot tests. New scenes are covered by the existing sweeps in
  `view/tests/sweeps.rs` automatically; do not add a test file for a scene.
- New tests only for parsers, state machines, security, persistence and regressions.
- Test code must stay well under production code size.
- Prefer table-driven tests over one test per case.
- Delete a test when its feature is deleted.

## Checks

```bash
scripts/ownership_check.sh <Owner>            # before every commit: branch diff vs feat/ui-parity-round
scripts/ownership_check.sh --lint             # the ownership table itself: disjoint, nothing unowned
scripts/changelog_assemble.sh --check         # fragment names and sections
scripts/check_docs.sh                         # also runs the two checks above
cargo nextest run --offline -p lumen-state -E 'test(/i18n::|scenes::|keymap|tick::|settings::/)'
```

`ownership_check.sh` compares against the merge-base of `HEAD` and the base branch (default
`feat/ui-parity-round`; `--base REF` or `OWNERSHIP_BASE` changes it) and includes uncommitted and
untracked files. A glob uses shell pattern rules where `*` also matches `/`.

## What Fixup does last

1. Merge all owner branches (conflict-free by construction; any conflict means a rule was broken,
   so find the owner and move the change).
2. Apply `fixup.d/*.md` requests, then delete them.
3. Resolve duplicate ids or scene names reported by the tests.
4. Assemble the changelog (`scripts/changelog_assemble.sh --version <x.y.z>`).
5. If the scene catalogue grew large enough to slow a sweep shard, raise the shard count (12
   today) in `view/tests/sweeps.rs` (and `SHARDS` in `view/tests/determinism.rs`).
6. Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo nextest run --workspace`, `scripts/check_docs.sh`, `cargo machete`, `cargo deny check`.
