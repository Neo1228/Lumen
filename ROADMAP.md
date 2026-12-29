# Roadmap

Open items that the documentation already names, collected in one place. This is not a schedule: there are no dates and nothing here is promised. To work on one, open a [feature request](https://github.com/Neo1228/Lumen/issues/new?template=feature_request.yml) or comment on the existing issue first, so the approach can be agreed. When you close an item, update this file and the linked page.

## Platforms and packaging

- Verify Windows and Linux in a live desktop session: window, input, GPU, IME, trash and process-tree kill ([platform support](docs/development/platforms.md#unverified-list)).
- Release arm64 builds for Linux and Windows ([arm64 coverage](docs/development/packaging.md#arm64-coverage)).
- Publish the Homebrew tap and winget package by hand after a release; submission is not automated ([package managers](docs/development/packaging.md#package-managers)).
- Build a Windows installer (MSI or NSIS) and integrate the Linux archive and AppImage with the desktop ([not implemented](docs/development/packaging.md#not-implemented)).
- Run Mica, KDE Wayland and X11 window translucency on real desktops, and speak the standard Wayland blur protocol ([window translucency](docs/development/platforms.md#window-translucency-on-windows-and-linux)).

## Accessibility and languages

- Run real VoiceOver, NVDA, JAWS and AT-SPI screen reader sessions, and exercise UI Automation ([accessibility limits](docs/guide/accessibility.md#limits)).
- Report carets and selections of the editor and terminal to screen readers ([accessibility limits](docs/guide/accessibility.md#limits)).
- Support right-to-left languages ([internationalization](docs/development/i18n.md#languages-and-coverage)).
- Let plugin language packs cover more than Korean and English ([plugin limits](docs/guide/plugins.md#limits-of-this-build)).

## Agents, bots and tools

- Sign in to MCP tools from a bot, and add a settings screen for it ([bots: not included](docs/guide/bots.md#not-included)).
- Offer **Hand to bot** from the workspace menu ([bots: not included](docs/guide/bots.md#not-included)).
- Test the chat connectors against the real services ([bots: not included](docs/guide/bots.md#not-included)).
- Verify computer use on Windows and on GNOME and KDE Wayland ([computer use limits](docs/guide/computer-use.md#limits)).

## Security

- Sandbox agent commands on Windows ([command sandbox](docs/guide/agent-chat.md#command-sandbox)).
- Enforce remote `authorized_keys` options, verify Windows and Linux permission and sandbox paths at run time, and test the companion with a physical phone and an external TLS proxy ([open risks](docs/architecture/security.md#open-risks-and-unverified-areas)).
