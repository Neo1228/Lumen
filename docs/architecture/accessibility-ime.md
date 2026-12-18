# Accessibility and input

## Accessibility tree

Accessibility builds on AccessKit (`accesskit`, `accesskit_winit`). `lumen-framework/src/accessibility/` builds the tree, roles, signatures, actions, and text ranges; `lumen-ui` hit targets supply hierarchy.

| Module | Role |
| --- | --- |
| `nodes.rs` | Create nodes from elements and hits |
| `tree.rs` | Assemble hierarchy, map keys to stable node IDs, emit incremental `TreeUpdate` |
| `roles.rs` | Map element roles to AccessKit roles |
| `signature.rs` | Tree signature hash for change detection |
| `actions.rs` | Forward accessibility actions to app callbacks |
| `text.rs` | Text values and selection ranges |

### Hierarchy and stable IDs

- `HitTarget::parent` links each hit to its nearest ancestor hit. The tree runs window → keyed containers with roles → content.
- Wrappers with no key, label, role, or focus are skipped; their children attach to the nearest visible ancestor.
- Node IDs derive from element keys via a collision-safe table, so they stay stable across frames.
- Updates send only nodes whose AccessKit `Node` changed and parents whose child list changed. A focus-only change sends no nodes. `full()` answers the platform's initial tree request.

### Exposed facts

- Base facts: role, label, checked, focusable, disabled, expanded, selected.
- `El::access(AccessInfo)`: text value and selection range, numeric value with min/max, live region, heading level, and other extended facts.
- `El::heading(level)`: level 1–6 (clamped). Sets role `heading` and `AccessInfo::heading_level`; maps to `Role::Heading` + `set_level` and hashes into the tree signature.
- `El::accessible_tree(children)`: lays children out as normal flow, marks one hit `group`, and gives unkeyed wrappers stable structural keys (`\0a11y\0tree\0<path>`).
- Live regions: `AppSpec::announce` drains `Announce { text, assertive }` items after a frame. A non-empty drain marks the frame dirty and carries into the next update.

### Focus and actions

- App request: `AppSpec::focus_request(fn(&mut S) -> Option<FocusRequest>)` with `FocusTarget::{Key(String), TreeId(TreeId), Clear}`.
- Applies immediately when a focusable target exists on the active layer; otherwise waits up to 3 frames (`FOCUS_REQUEST_FRAMES`) for a rebuild.
- Opening an overlay saves the previous focus; closing restores it. Menus and pickers request their first item key on open.
- `focus_read` mirrors the runtime's current focus into app state.
- Menus and pickers share `menu_nav`: Up/Down/Home/End/PageUp/PageDown, Enter/Space, Esc/Tab, typeahead, skipping disabled rows, focus restoration to the invoker. Accessibility roles are `menu` and `menuitem`.

### Current limits

- VoiceOver is not verified; AT-SPI and UIA are not verified.
- Menu focus uses app-state requests rather than AccessKit tree focus.
- Picker lists have no `listbox` role.
- Table and text-range semantics in `AccessInfo` can be extended.

## Text input

### Framework single-line field

`El::text_input(key, value, size, color)` (`lumen-ui/src/text_field/`).

- Role `textbox`, focusable. The runtime owns per-key caret, selection, composition, horizontal scroll, undo, and blink.
- Editing is by grapheme cluster; word movement follows UAX #29; undo coalesces typing and deleting runs.
- App `value` is taken over only when it changed since last time and differs from the field text.
- Reports through `on_input` and `on_submit`.

### Composer and editor

- The Lumen composer needs multi-line wrapping, vertical scroll and thumb, pixel-level pointer mapping, draft recall, and a selection model, so it does not use the single-line framework field. It shares `ComposerGeometry` and the pure text model in `lumen_core::textfield`.
- The editor body uses the `lumen-editor` buffer and Vim engine. Cursor, selection, and IME composition are owned by `lumen-state`.
- Composer selection offsets count plain-text chars; markdown layout changes must keep `plain_message` in sync.

## IME

### Platform bridge

- `AppSpec::wants_ime(fn(&S) -> bool)` enables the platform input method only while true.
- `AppSpec::ime_cursor_area(fn(&S) -> Option<Rect>)` positions the candidate window; framework `El::text_input` carets or focused text-role boxes are defaults.
- Maps `ImeEvent::{Preedit { text, cursor }, Commit, Clear}`.
- `INITIAL_IME_ALLOWED = false` plus `ime_allowed_change` fixes the input method starting disabled at launch.

### macOS first-key Hangul repair

- Symptom: on the first key of a process, the macOS Korean 2-set input method sends the raw jamo as `insertText:` instead of `setMarkedText:`. winit 0.30.12 ignores `insertText:` without marked text and forwards the key as plain input, so `a n t m` composes as separate jamo instead of `무스`.
- Cause: winit 0.30.12 (macOS) first-key handling. Window attributes, `set_ime_allowed` timing, and focus order do not change it.
- Repair: `window/first_key.rs` `FirstKey` shows the first jamo as preedit and merges it into the syllable built by following keys using standard 2-set composition. It releases immediately on a whole syllable or any unexpected event, and disarms permanently if `Ime::Enabled` arrives first.
- Verification: 16 unit tests and live osascript runs on Korean 2-set (`무스`, `한글`, `없다`, `달기`, `안녕 무`).
- Remaining: the root fix belongs in winit's `selectedRange` handling. 3-set Korean, Chinese, and Japanese input are unverified.
- With the input method off, the first key can still arrive as a raw jamo.

## Keyboard routing

`AppSpec` callback order:

1. `on_raw_chord` (raw terminal control bytes and editor chords when `wants_raw_ctrl` on Windows/Linux)
2. `on_chord` (app keymap; returns `true` when consumed)
3. When `wants_text_input`, characters, Enter, and Escape as text/key
4. Default `KeyInput` path

- Modifier `cmd` is Command on macOS, Control elsewhere; only `window/chord.rs` maps platforms.
- macOS Control, Windows/Linux Super, and Ctrl+Alt (AltGr) are not chords.
- One-shot chords (`Char`, `Enter`) are not re-offered on auto-repeat.
- `wants_raw_tab` sends Tab as text/terminal input instead of focus navigation.
- `wants_raw_escape` delivers Escape to the app; forwarding to the terminal is app policy.

## Shared text measurement

- `lumen_input::TextMeasureCache` is a process-wide, per-thread cache.
- `lumen-render::measure_text*`, `lumen-ui` layout and hit testing, and accessibility measurement share it.
- Keys: text, size, family/weight, scale, theme revision. `Runtime` sets the context on commit/rebuild; `set_theme` and `set_scale` invalidate.
- `TextMeasureCache::stats()` exposes (hits, misses, entries).
