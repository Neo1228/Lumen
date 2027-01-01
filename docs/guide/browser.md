# Browser

Lumen launches an installed Chrome or Chromium-family browser with a workspace-scoped profile and talks to it over the Chrome DevTools Protocol (CDP). The browser panel is a live interactive view: the page streams frames into the pane and receives mouse, wheel, keyboard and IME input, with console and network logs updating as they happen. It also provides navigation, find in page, device emulation, downloads notices, screenshots, history, and Design Mode annotations.

## Launch requirements

Lumen discovers a browser in this order:

1. `LUMEN_BROWSER`, then `CHROME_PATH`, then `CHROMIUM_PATH`
2. Platform application paths and binaries (Chrome, Chromium, Brave, Edge; macOS Applications, Linux system paths, Windows install paths)
3. Browser binaries on `PATH`

Each workspace gets its own profile under `browser-profiles/<hash>` in the data directory, keyed by the canonical workspace path.

## Commands

```text
/browser <url>                         open a URL
/browser open <url>                    open a URL
/browser panel                         show the browser panel
/browser state                         refresh and report state
/browser tabs                          list targets
/browser back | forward | reload | stop
/browser find <query>                  find in page
/browser next | prev | find-close      cycle or close find
/browser console                       show console log
/browser network                       show network log
/browser emulate <preset|off>          device emulation
/browser clear [cookies|storage|cache] clear browser data
/browser shot [path] [--clip]          capture a PNG screenshot
/browser history                       recent browser history
/browser design <selector> [-- note]   annotate an element
/browser annotations [remove <id>]     list or remove annotations
/browser close                         detach the bridge
/design <selector> [-- note]           shorthand for /browser design
```

`/browser <url>` and `/browser open <url>` accept `http://` and `https://` URLs. `/browser` with no arguments prints usage.

## Screenshots and annotations

- `/browser shot` without a path saves to `lumen-browser.png` in the workspace. A relative path is resolved against the workspace; an absolute path is used as given.
- `--clip` also copies the screenshot to the clipboard. With `--clip` and no path, Lumen writes `browser-screenshots/shot-<stamp>.png` in the data directory and copies it.
- **Design Mode** — press the pencil button in the toolbar (or `Mod+Shift+C`), click an element, type what should change and choose **Add to message**. The composer draft gets the note, the element's selector, markup and styles, and a screenshot of the element as an image attachment. Nothing is sent until you press send. `Escape` or **Cancel** drops the pick.
- `/browser design <selector> -- note` does the same without clicking. Annotations are also kept in `design-annotations.json`, keyed by workspace.
- Browser history lives in `browser-history.json`, also keyed by workspace.

## Live panel

Opening the panel (`/browser panel` or navigating to a URL) attaches a persistent CDP connection to the active page:

- **Frames** — the page streams JPEG frames (quality 80) with `Page.startScreencast` at the pane's size and every frame is acknowledged with `Page.screencastFrameAck`. Once the page has been still for a quarter of a second, one PNG from `Page.captureScreenshot` replaces the last frame, so resting text is sharp. The bridge holds one pending frame and the view holds one decoded image; a new frame replaces an unconsumed pending frame and counts it as dropped, so a slow consumer cannot grow memory.
- **Input** — pointer move, primary/secondary click, double/triple click and wheel are forwarded with `Input.dispatchMouseEvent` in page-local pixels. Keys and modifier chords use `Input.dispatchKeyEvent`; printable ASCII text is sent as a key press, IME composition uses `Input.imeSetComposition` with a visible composition pill, and committed or non-ASCII text uses `Input.insertText`. Clicking the page focuses it; `Tab`, `Space`, `Enter` and `Escape` reach the page, and `Escape` closes an open find bar first. App shortcuts (command palette, quick open, settings, tab commands) still work.
- **Cursor** — an injected script reports the CSS `cursor` under the pointer through a CDP binding; the host switches the I-beam, pointer, crosshair and resize cursors accordingly.
- **Resize** — the page viewport follows the pane through `Emulation.setDeviceMetricsOverride` and a restarted screencast. An active device preset keeps its own dimensions until cleared.
- **Loading** — frame/load lifecycle events drive a 2 px progress bar along the top of the page viewport; an empty viewport shows the page title with **Loading… N%**, and the reload button becomes **Stop** while a load is running.
- **Disconnected page** — when the attached browser drops while a page URL is set, the viewport shows **Page unavailable** with the disconnect reason and a **Refresh** action instead of a stale frame; reconnecting restores the live frame.
- **Fitting chrome** — header title and status split the available row width and omit the device chip below 560 px; the find row drops its match summary below 420 px and fields, tabs, log headers and footer actions size to their localized labels. Hovering the address, page title, status, device, tab, find summary, download, notice, composition or log tab shows the full text when it is shortened.
- **Title and favicon** — title changes come from a title observer binding and load queries. The header and tab list show a letter tile derived from the first alphanumeric character of the title, else the host.
- **Find and logs** — the find bar highlights and cycles matches in the page over the live connection; console and network tabs update from the same event loop and stay bounded.
- **Downloads** — page download start/progress events show a banner with the file name and percentage, with a Dismiss action; the notice clears on the next main-frame navigation. The tab list header's download button opens a **Downloads** drawer listing every download in the session with progress bytes, **Show in folder** for finished ones and a dismiss action.
- **Bookmarks** — the star button beside the address bar saves or removes the active page in `browser-bookmarks.json` in the data directory. The tab list header's star opens a **Bookmarks** drawer with open and remove per row; saved pages also appear as quick rows on the New Tab page.
- **History drawer** — the tab list header's history button opens a **History** drawer loaded from the workspace `browser-history.json`, newest first, with a search field that filters by title or URL. Choosing a row navigates the active page, and live navigations refresh an open drawer.
- **New Tab page** — **New tab** (`browser_new_tab`) shows a local start page in the viewport with the saved bookmarks and recent visits as rows; typing a URL or choosing any row returns to the live page. Selecting a tab also leaves the New Tab page.
- **Tab reordering** — drag a row in the page list onto another row and release to reorder it; the active page stays selected. Keyboard and programmatic reordering by one row is available as `browser_tab_move(id, delta)` and `browser_reorder_tab(from, to)`.
- **Toolbar** — the address row is a rounded URL pill with a globe glyph: the page-list button, back, forward and reload/stop sit to its left; the bookmark star, the overflow **⋯** button, **Design Mode** and **Developer tools** sit to its right, followed by a status dot only while the browser is not connected. Developer tools (off by default, remembered) shows the device presets and the console/network log below the page. The page list folds away with its button and on narrow panes. The overflow menu holds New tab, Find on page, a Zoom row (minus, percentage, plus, reset, 50–300% in 10% steps; the page lays out at the zoomed size and the site keeps its level), History, Bookmarks, Downloads, Reload, Developer tools, Screenshot, Copy PNG, Clear cookies, Clear storage, Clear cache (each asks first), Open in default browser and Browser settings. Submitting the address field (`Enter`) navigates; there is no separate Go button. Close the panel with its tab.
- **Reconnect** — a dropped socket is reported as disconnected and retried with bounded backoff; a dead DevTools port relaunches the browser once and shows the recovered status.
- **Resource bounds** — one pending frame buffer is capped at 8 MiB, console/network logs keep the newest 200 entries, and waiting-response bookkeeping is capped and expires. Closing the panel stops the screencast.

## Browser settings

Settings → Browser acts on the live panel and on the links that open it:

- **Tabs** — the panel opens and closes tabs through CDP `Target.createTarget` and `Target.closeTarget` on the browser-level DevTools endpoint (`/json/version`). Every tab row has a close button; the last tab is kept. Only `http(s)` and `about:blank` URLs open as new tabs.
- **Default zoom** — 50–150%. A page zoomed from the toolbar keeps that level per site for the session; other sites follow the default. Zoom resizes the CSS viewport and raises the device pixel ratio by the same factor (`Emulation.setDeviceMetricsOverride`), and pointer coordinates are divided by the zoom before they reach the page.
- **Memory Saver** — while the panel is attached, a tab that stayed out of view for the **Unviewed for** time (15 or 30 minutes, 1 or 4 hours) is closed in the browser and stays in the list; selecting it opens its URL in a new tab. Only `http(s)` tabs are unloaded; the page in view never is. A tab with typed or changed form input stays loaded. Scroll position and history of an unloaded tab are not kept, and a tab that plays audio is not detected.
- **Browser identity** — Native keeps the browser's own user agent. Clean sends the reduced Chrome user agent with trimmed client hints (`Emulation.setUserAgentOverride` with `userAgentMetadata`). Custom sends the string typed under the setting (one line, up to 512 bytes). A device preset owns the user agent while it is on.
- **Link routing** — Open in Lumen, Open in the system browser, or **Ask each time**, which shows a dialog with both choices and a **Remember my choice** toggle that stores the answer as the setting. Escape cancels without opening. The Shift setting turns Ask into Open in Lumen.
- **Open links as / in the background** — links from terminals, chats and Markdown load in the current page (Split), in a new tab, or in a new browser window. With **Open links in the background** the link opens as a background tab (`background: true`) and the panel, page and focus stay as they are. The browser fills one pane, so Split cannot show a second browser beside the first.
- **Plain click / Middle click** — a click on a link in a terminal either shows an **Open Link / Copy Link** menu, opens the link, or only selects. A middle click does the same on web links. Cmd/Ctrl-click always opens the link; a drag across a link or a program that tracks the mouse is never a click on it.
- **Profile for new tabs** — **Share the Default profile** uses one profile directory for every workspace; **Give each worktree a profile** keeps one per workspace. The choice applies to browsers launched afterwards; a running browser keeps its profile.
- **Remote browsing** — with **Open on the remote host** (the default), a `localhost` link from a remote host's terminal or chat goes through an SSH port forward (`ssh -N -L`) to that host's port, reusing a running forward. The setting for remote server workspaces applies when that host has an open workspace; the SSH workspaces setting applies otherwise. Links from this computer are not rewritten.

## Agent browser tools

Native agents in the Lumen Native harness can drive the same workspace browser pane the user sees. Tools: `browser_navigate`, `browser_snapshot` (accessibility tree with 1-based element indices, password values masked, DOM fallback), `browser_click` (index, selector or coordinates; button, count and modifiers), `browser_type`, `browser_screenshot` (PNG returned to the model as an image content block), `browser_evaluate` (gated), `browser_tabs` (list, new, activate, close), `browser_wait` (selector, text, URL fragment, load or fixed delay), `browser_network` and `browser_allow_origin`.

- **Permissions per workspace** — the agent connects to the workspace browser's DevTools port and applies `browser-agent/<workspace-hash>.json` under the data directory. Localhost and loopback origins are allowed by default; any other origin must be listed in `allowed_origins` (the `browser_allow_origin` tool adds it with approval). Remote destinations also pass the strict outbound URL policy (SSRF check) before navigation. A click that lands on a disallowed origin is stopped and reported. Snapshots, screenshots, clicks, typing, evaluation, content waits and the network log are refused while the current page is on an origin that is not listed, even when you opened it yourself.
- **Approval** — navigation, clicking, typing, evaluation and origin changes require the per-call approval card when approvals are on. Plan mode refuses every mutating browser tool. `Agent browser use` in Settings → Browser & computer use turns the whole tool set off; the switch is written to `agent-tools.json`.
- **Agent cursor and ripple** — every click moves an injected overlay in the page (an arrow rect, a label pill and an animated click ripple) that appears in the live screencast pane; the live bridge also copies the cursor position and pulse into the pane state for a native arrow/label/ripple overlay.
- **Snapshots** — `Accessibility.getFullAXTree` is tried first; when a browser or fake server returns no tree, a DOM query fallback lists interactive elements with their on-screen centres. Snapshot indices are cached per workspace and port between stateless tool calls.

## Limits and behavior

- The client implements the minimal CDP subset needed for navigation, live frames, input, DOM inspection, screenshots, logs, emulation, downloads, and annotation; it is not a general browser automation runtime.
- Console and network logs are bounded for display.
- The browser profile is per workspace or one shared Default profile, as Settings → Browser → Profile for new tabs says.
- Clear cookies, storage, and cache only for the active workspace profile.
- The live panel works on the active page target; switching tabs reattaches to the selected target.
- `LUMEN_CHROME_E2E=1 scripts/real-tools.sh` runs the ignored `real_browser_*` tests: tabs, identity and zoom in an installed browser.

## Related pages

- [Search](search.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Environment variables](../reference/environment.md)
- [File formats and data layout](../reference/file-formats.md)
