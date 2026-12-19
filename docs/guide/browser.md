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
- Design Mode stores annotations in `design-annotations.json` keyed by workspace. Annotations can be formatted into a chat prompt with their selector, label, and note.
- Browser history lives in `browser-history.json`, also keyed by workspace.

## Live panel

Opening the panel (`/browser panel` or navigating to a URL) attaches a persistent CDP connection to the active page:

- **Frames** — the page streams PNG frames with `Page.startScreencast` at the pane's size and every frame is acknowledged with `Page.screencastFrameAck`. Only PNG is requested; JPEG is not decoded. The bridge holds one pending frame and the view holds one decoded image; a new frame replaces an unconsumed pending frame and counts it as dropped, so a slow consumer cannot grow memory.
- **Input** — pointer move, primary/secondary click, double/triple click and wheel are forwarded with `Input.dispatchMouseEvent` in page-local pixels. Keys and modifier chords use `Input.dispatchKeyEvent`; printable ASCII text is sent as a key press, IME composition uses `Input.imeSetComposition` with a visible composition pill, and committed or non-ASCII text uses `Input.insertText`. Clicking the page focuses it; `Tab`, `Space`, `Enter` and `Escape` reach the page, and `Escape` closes an open find bar first. App shortcuts (command palette, quick open, settings, tab commands) still work.
- **Cursor** — an injected script reports the CSS `cursor` under the pointer through a CDP binding; the host switches the I-beam, pointer, crosshair and resize cursors accordingly.
- **Resize** — the page viewport follows the pane through `Emulation.setDeviceMetricsOverride` and a restarted screencast. An active device preset keeps its own dimensions until cleared.
- **Loading** — frame/load lifecycle events drive a 2 px progress bar along the top of the page viewport; an empty viewport shows the page title with **Loading… N%**, and the reload button becomes **Stop** while a load is running.
- **Disconnected page** — when the attached browser drops while a page URL is set, the viewport shows **Page unavailable** with the disconnect reason and a **Refresh** action instead of a stale frame; reconnecting restores the live frame.
- **Fitting chrome** — header title and status split the available row width and omit the device chip below 560 px; the find row drops its match summary below 420 px and fields, tabs, log headers and footer actions size to their localized labels. Hovering the address, page title, status, device, tab, find summary, download, notice, composition or log tab shows the full text when it is shortened.
- **Title and favicon** — title changes come from a title observer binding and load queries. The header and tab list show a letter tile derived from the first alphanumeric character of the title, else the host.
- **Find and logs** — the find bar highlights and cycles matches in the page over the live connection; console and network tabs update from the same event loop and stay bounded.
- **Downloads** — page download start/progress events show a banner with the file name and percentage, with a Dismiss action; the notice clears on the next main-frame navigation.
- **Reconnect** — a dropped socket is reported as disconnected and retried with bounded backoff; a dead DevTools port relaunches the browser once and shows the recovered status.
- **Resource bounds** — one pending frame buffer is capped at 8 MiB, console/network logs keep the newest 200 entries, and waiting-response bookkeeping is capped and expires. Closing the panel stops the screencast.

## Limits and behavior

- The client implements the minimal CDP subset needed for navigation, live frames, input, DOM inspection, screenshots, logs, emulation, downloads, and annotation; it is not a general browser automation runtime.
- Console and network logs are bounded for display.
- The browser profile is workspace-scoped but not shared between workspaces.
- Clear cookies, storage, and cache only for the active workspace profile.
- The live panel works on the active page target; switching tabs reattaches to the selected target.
- Set `LUMEN_CHROME_E2E=1` and run the ignored `real_headless_chrome_live_e2e` test to exercise the live stream and input against a real headless browser.

## Related pages

- [Search](search.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Environment variables](../reference/environment.md)
- [File formats and data layout](../reference/file-formats.md)
