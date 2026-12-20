### Packaging and release
- macOS packaging limits document types to Markdown and tabular files, requires macOS 13.4, signs with hardened runtime and entitlements, adds an Applications link and ULFO DMG, and ships a Resource `bin/lumen` launcher.
- Linux packaging removes generic document MIME claims, adds GenericName/Keywords, aligns StartupWMClass, and adds a `postrm` cache refresh.
- Windows packaging ships a `lumen.cmd` shim plus additive per-user association register/unregister scripts.
