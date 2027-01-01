# UI framework architecture

`lumen-ui`, `lumen-render`, `lumen-framework`, and `lumen-input` form Lumen's native UI layer. The same runtime drives native windows and headless tooling (`--snap`, `--tree`, `--script`, `--a11y`).

## 1. Layers

```text
lumen-framework (window host, winit/wgpu, AccessKit, IME, headless CLI)
  ├─ lumen-ui (retained El tree, layout, springs, focus, scroll, scene)
  │    └─ lumen-input (KeyInput, Chord, PointerDown, Clipboard, TextMeasure)
  ├─ lumen-render (wgpu renderer, cosmic-text/glyphon, glyph atlas, SVG)
  │    ├─ lumen-ui
  │    └─ lumen-input
  └─ lumen-input
```

- `lumen-ui`: no GPU or window dependency. Builds the element tree from state and view, then produces layout, hit targets, and `Scene`.
- `lumen-render`: no window dependency. Renders `Scene` to a surface or offscreen texture and reads back PNG.
- `lumen-framework`: owns both hosts and the public facade. Apps start with `lumen_framework::run(AppSpec::new(...))`.
- `lumen-input`: host-service contracts and input types. Without an installed service, clipboard reports failure and text measurement uses a fixed-ratio estimate.

## 2. Runtime model

| Step | Behavior |
| --- | --- |
| `commit` | Calls the view when state or layout is dirty and collects keyed tree, handlers, and motion targets. Springs retarget without resetting velocity. |
| `frame(dt)` | Advances the clock by real elapsed time (spring substep max 0.05 s). Rebuilds layout, hits, and scene from the retained tree without calling the view. |
| Pointer | Hit-tests the `HitTarget` list topmost first, runs queued `&mut S` closures, and marks the runtime dirty. |
| Focus | `request_focus(key)` applies immediately when a focusable target exists on the active layer, else holds the request for at most 3 rebuilds. Closing an overlay restores the previous focus. |
| Animation | The window host requests continuous redraws only while `animating()` is true. Springs integrate in closed form (`runtime/spring.rs`), so dropped frames land in the same place. Stepped loops (spinners, the working pulse) do not keep the loop running: `Runtime::next_step_in()` gives the host the next wake-up. Enter and exit motion, spinner rotation, shimmer and pulses patch the retained scene without running the view; see Motion in `development/design-tokens.md`. |
| Paint | Renders and presents only when `Scene::render_hash` changed or a frame is forced. Caret blink uses `Scene::blinkers` and stays paint-only. |

## 3. Element tree and layout

- `El` carries kind (container, text, divider, icon, image), style, key, role, label, checked state, focusability, handlers, and children.
- Builders cover row/column, Fixed/Grow/Auto/Percent sizes, min/max, aspect ratio, padding, gap, alignment, justification, absolute and anchored children, scroll (`scroll_x`, app-driven vertical), per-corner radii, clip and rounded clip, wrapped/max-lines/ellipsized text, image, icon, and springs.
- Flex layout: fixed items take their size; Grow items share the remainder by weight. Auto text uses intrinsic estimate or host measurement, and gaps are subtracted first. Justification offsets free space only when no Grow item exists.
- `Size::Percent`, min/max, and aspect ratio are supported. Min wins; Grow children clamped at their minimum hand space to siblings using the CSS freeze loop.
- `Position::Anchored(Anchor)`: flips to the opposite side when overflowing the window, then shifts back inside when the opposite side fits.
- Tree depth cap `MAX_TREE_DEPTH = 256`. Children below the cap get no layout or hits; `El` uses an iterative `Drop`.
- Hit targets carry per-corner radii and the unclipped rounded-clip outline. Hits with no label, role, or focusability (drag regions and similar) are excluded from the accessibility tree and signature.

### Scroll

- The runtime stores a per-key container offset (`scroll_offset_x`, `set_scroll_x`, `scroll_by_x`). Layout clamps it, survives view recommits, and re-clamps on resize.
- Layout emits one `ScrollRegion` per container in `Scene.scrolls`; the runtime paints a 12px track, 3px inset, 28px minimum thumb.
- Wheel input routes to the innermost movable scroller and chains outward; a higher layer that blocks it consumes nothing.

## 4. Scene and renderer

`Scene` is flat: `RectPrimitive`, `TextPrimitive`, `IconPrimitive`, `ImagePrimitive`, `HitTarget`, and the tree string.

- Backdrop and glass: backdrop layers render to an offscreen `Rgba8Unorm` texture, pass through a 9-tap blur, and glass rectangles read it with tint, top sheen, and refraction. Normal rectangles use anti-aliased fill and border blending.
- Rectangles draw in one instanced SDF call. Rounded clips are a second rounded rect and radii in the instance, multiplied in the fragment shader. Glyphs only scissor rectangles, so text splits into pixel-row bands that follow the arc.
- Text: cosmic-text plus glyphon. Pretendard/Geist (UI), JetBrains Mono (code) and a bundled NotoSansSC Han subset fallback (880 KB) are embedded. Weight travels in `TextPrimitive`. Italic uses synthetic oblique (14 degrees) with unchanged advance widths.
- Glyph colors: `ColorMode::Web` on non-sRGB targets (`Rgba8Unorm`, `Bgra8Unorm`); `Accurate` only on sRGB targets.
- Images: `El::image(Arc<Image>)` and `decode_png`. SVG icons rasterize with tiny-skia and cache as GPU textures. Invalid icons enter a bounded negative cache.
- Readback: row alignment uses `checked_next_multiple_of` against `COPY_BYTES_PER_ROW_ALIGNMENT`; `map_async` results arrive over a channel. Sizes above adapter limits return `RenderError::InvalidSize`.
- Device loss: a second consecutive surface loss or the device-lost callback rebuilds adapter, device, surface, and renderer. Uncaptured wgpu validation errors are logged.
- Rounded borderless window (macOS): transparent surface with `CompositeAlphaMode::PreMultiplied`; a shape pass cuts corners in alpha and draws a 1 logical px outline.

## 5. Text input and IME

### Framework text field

`El::text_input(key, value, size, color)` is a single-line field: role `textbox`, focusable, with the runtime owning per-key caret, selection, composition, scroll, undo, and blink.

- Editing moves by grapheme cluster (Hangul jamo blocks, ZWJ emoji, combining marks).
- Word movement follows UAX #29; undo coalesces typing and deleting runs.
- The app `value` is taken over only when it changed since last time and differs from the field text. Mirroring does not disturb the caret.
- IME: `ImeEvent::{Preedit{text, cursor}, Commit, Clear}`. The platform input method is enabled only while `AppSpec::wants_ime` is true, and `ime_cursor_area` positions the candidate window.

### Application input

The Lumen composer needs multiple lines, hard breaks, vertical scroll, pixel-level pointer mapping, and draft recall, so it paints directly from `ComposerGeometry` instead of using `El::text_input`. `view::access::ime_cursor_area` supplies the IME cursor area.

The macOS first-key Hangul issue is repaired in `framework/src/window/first_key.rs`. When the input method sends the raw jamo of the process's first key as `insertText:`, the repair shows it as preedit and merges it into the syllable built by following keys. It disarms permanently once the input method behaves normally from the first key.

### Key routing

- `AppSpec::on_chord` runs before `KeyInput`. `Cmd` is Command on macOS and Control elsewhere.
- Named keys (arrows, Home/End, PageUp/Down, Backspace, Delete, Enter) chord with any modifiers. `ChordKey::Char` is lowercase ASCII and requires `cmd`. Shift/Alt+letter stays text.
- `ChordKey::{F(u8), Insert}` and `RawChord` deliver raw chords to the terminal and editor while `wants_raw_ctrl` is true.
- `wants_raw_escape` delivers Escape to the app; whether the app forwards it to the terminal is app policy.

## 6. Accessibility

- `HitTarget::parent` builds the hierarchy: window → keyed containers with roles → content.
- Node IDs derive from element keys via a collision-safe table. Updates send only changed nodes and parents whose child lists changed.
- `El::access(AccessInfo)` reports role, label, checked, selection, text value and selection range, numeric value with min/max, expanded, disabled, and heading level. `El::heading(level)` sets `Role::Heading` and level.
- `El::accessible_tree(children)` lays out as a container, marks a hit `access_tree`, and assigns structural keys.
- Live regions: `AppSpec::announce(fn(&mut S) -> Vec<Announce>)` drains once after a frame. A non-empty drain marks the frame dirty so the next accessibility update carries it.
- Focus: `AppSpec::focus_request` polls `FocusRequest::{Key, Clear}` every frame.

## 7. Text measurement

- `lumen-input::TextMeasureCache` is a process-wide, per-thread measurement cache. Keys include text, size, family/weight, scale, and theme revision.
- `lumen-render::measure_text*`, `lumen-ui` layout and hit testing, and accessibility measurement share the cache.
- `Runtime` sets the measurement context on commit/rebuild; `set_theme` and `set_scale` call `invalidate_text_measure()`. A font change is an explicit epoch.
- A 20k-target probe shapes each target once on the first frame; repeated frames are all hits with no duplicate shaping.

## 8. Fonts and cold start

- The font scan cache is stored on macOS in `LUMEN_FONT_CACHE_DIR` or `~/Library/Caches/lumen/font-scan-v1.tsv`. `LUMEN_FONT_CACHE=off` disables it.
- The cache key hashes path, size, and mtime of every font file in scanned directories plus `.GlobalPreferences.plist`. Parse errors, fingerprint mismatches, and I/O failures fall back to scanning.
- `fonts::warm_face_data` maps each font file once to cut per-weight matching cost. Font mapping runs on up to 8 threads.
- Other platforms scan on every run with no scan cache.

## 9. Headless tooling

| Flag | Effect |
| --- | --- |
| `--snap PATH` | Render the same scene into an offscreen wgpu texture and write PNG |
| `--tree [PATH]` | Print element tree, layout rects, keys, roles, labels, handlers |
| `--script FILE.json` | Replay `click`, `expect`, `wait`, `frames`, `snap` on a virtual clock; `click`, `context`, `focus` and `expect` take a `key` or a `role` and `label` |
| `--scene NAME` | Apply a named state modifier before rendering |
| `--size WxH` | Logical viewport size |
| `--scale N` | Snapshot scale |
| `--at SECONDS` | Advance the animation clock before snapshot |
| `--a11y` | Print the deterministic accessibility tree |

## 10. Known gaps

- First-party glyph shaping and rasterization replacement, outline text, hot reload, grid and block layout, a general framework vertical scroll container, more than one window per process (the app opens each extra window as its own process), and PDF decoding are not built. The framework itself decodes PNG only; the app decodes JPEG, GIF, WebP and BMP through `lumen-editor`.
- The framework text field is single-line; the composer is app-painted.
- `MAX_TREE_DEPTH` truncates silently; there is no debug log or `debug_assert`.
- Fullscreen, snap, and minimize behavior of the rounded borderless window are unverified live. Windows and Linux hosts are type-checked only.
- `prepare_text` holds the global font lock for the whole prepare step (single UI thread today).
- Resize storms coalesce to the redraw, but every `Resized` reconfigures the surface.
