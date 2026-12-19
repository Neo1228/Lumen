# Accessibility and screen readers

Lumen draws its own interface on the GPU, so the operating system cannot read it the way it reads native controls. Lumen therefore describes every frame to the platform itself, through [AccessKit](https://accesskit.dev): VoiceOver on macOS, UI Automation (NVDA, Narrator, JAWS) on Windows and AT-SPI (the GNOME screen reader and others) on Linux read the same tree.

## What a screen reader sees

| Part of the app | What is exposed |
| --- | --- |
| Window | One window node titled with the app name; focus follows the keyboard focus ring |
| Buttons, toggles, tabs, links, menus | Role, name, checked or selected state, and the actions Click and Focus. Tabs sit in a tab list, menu items in a menu, options in a list box |
| Rail and sidebar | Toggles with their state, section headings with a level, workspace and session lists |
| Chat | The transcript is a list; every painted paragraph, list item, heading and code line is a text node under its message, in reading order. Streaming text and status changes are announced (below) |
| Composer, search boxes, settings fields | Role text field, name, value, caret and selection, with multi-line values split into lines. Password fields expose one bullet per character, never the characters |
| Terminal, file tree, panes | Their visible rows and lines are text nodes under the pane, named by the pane's label (the terminal group is "Terminal output"). The terminal does not report a caret or a selection to the platform yet |
| Editor | Any text the editor paints as a text run is exposed the same way; the editor body has not been inspected through the live accessibility API and reports no caret or selection |
| Sliders and counters | Numeric value with minimum, maximum and step, and the Increment and Decrement actions |
| Scroll strips | Scroll offset and the Scroll Left, Scroll Right and Set Scroll Offset actions |

Text that a control already names (the "Send" painted on the Send button, a row's title inside its row) is not read a second time. Text outside every control belongs to the window.

## Actions from the screen reader

| Request | What Lumen does |
| --- | --- |
| Press (VoiceOver Control-Option-Space, NVDA Enter) | Runs the control's click handler |
| Focus, Blur | Moves or clears the keyboard focus |
| Set value | Replaces the text of a field. Fields the app owns (composer, search boxes) receive Select All and the new text as ordinary key input, so the app handles them exactly as typing |
| Replace selected text | Types the text at the caret as key input |
| Set text selection | Places the caret or selection in fields the framework edits itself |
| Increment, Decrement | Steps sliders and counters |
| Scroll Left, Scroll Right, Set Scroll Offset | Scrolls horizontal strips |

Vertical scroll requests from assistive technology are not carried out yet; move with the keyboard or the scroll wheel.

## Live announcements

Status changes (a turn started, finished or failed), tool approvals that need an answer, and streamed assistant text (about every 200 characters) are announced through a polite or assertive live region. Reduce Motion is read from the system settings and stops caret blink and animation. The host High Contrast flag is read too (`State::system_high_contrast`), but nothing recolours the interface from it yet, and AccessKit has no high-contrast signal to send to a screen reader, so the tree carries no hint for it.

## Checking with a screen reader

Turn VoiceOver on with Command-F5 (macOS), NVDA with Control-Alt-N (Windows) or the GNOME screen reader with Super-Alt-S. Then:

1. Move with the screen reader's navigation keys and confirm buttons, toggles and tabs are announced with name, role and state.
2. In a chat, navigate the transcript: each paragraph and code line reads as text.
3. Focus the composer and type; the screen reader echoes characters and follows the caret.
4. Start a turn and listen for the status and streaming announcements.

## Developer check without a screen reader

`scripts/ax_check.sh` launches the debug build with an isolated data directory, reads the tree through the macOS accessibility API (`osascript` and System Events, plus the Swift probe `scripts/axprobe.swift`) and asserts roles, names, text nodes and values, then drives AXPress and a set-value action through the app. It needs a logged-in desktop and Accessibility permission for the terminal, and exits 77 without it.

```sh
cargo build -p lumen
scripts/ax_check.sh target/debug/lumen
```

Everywhere else, `lumen --scene <name> --a11y` prints the deterministic tree of a scene without a window (see the [CLI reference](../reference/cli.md)).

## Limits

- Real VoiceOver, NVDA, JAWS and AT-SPI screen reader sessions have not been run: the script proves the tree and the action path, not how a screen reader speaks or orders it. AT-SPI and UI Automation are not exercised at all (the Linux and Windows code compiles and shares the tree builder).
- Editor and terminal carets and selections are not reported; the terminal's text is exposed as visible lines only, and the editor body is unverified.
- Text field line boxes are estimates (one band of the field per line), so braille cursor routing and magnification can be off by a line in long wrapped drafts.
- A control that exists only as a mouse target (no name, no role, no focus) stays out of the tree.
