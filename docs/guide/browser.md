# Browser

Lumen launches an installed Chrome or Chromium-family browser with a workspace-scoped profile and talks to it over the Chrome DevTools Protocol (CDP). The browser panel provides navigation, console and network inspection, device emulation, screenshots, history, and Design Mode annotations.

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

## Limits and behavior

- The client implements the minimal CDP subset needed for navigation, DOM inspection, screenshots, logs, emulation, and annotation; it is not a general browser automation runtime.
- Console and network logs are bounded for display.
- The browser profile is workspace-scoped but not shared between workspaces.
- Clear cookies, storage, and cache only for the active workspace profile.

## Related pages

- [Search](search.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Environment variables](../reference/environment.md)
- [File formats and data layout](../reference/file-formats.md)
