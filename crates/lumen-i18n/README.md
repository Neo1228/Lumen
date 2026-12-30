# lumen-i18n

The localised message catalog: the frozen English base catalog, the ten locale overlays, the message parts by area and the formatting helpers (arguments, plurals, numbers, relative time). It depends on no other Lumen crate, so any crate can translate without pulling in application state.

## Public surface

- `Language`, the language table and display names.
- The merged catalog: the base catalog plus every part in `parts/`, looked up by message id.
- `Arg`, `display_arg` and the plural and number formatters.
- `tr`, `tr_args`, `text_args`, `count` and `tr_source`: rendering in the current or a named language.
- `set_packs`: the templates of plugin language packs; the host loads the files.
- `localize_keys` and `DesktopOs`: key names as the operating system prints them.
- `error_text`: translation of the English errors lower crates raise.
- `message_time` and `relative_time`, and their `_with` cores, which take the renderer.
- `coverage`: translated and total message counts per language; the published table in [Translation coverage](../../docs/development/i18n-coverage.md) must match it.
- `pseudolocalize` and `PSEUDO_ENV`: the pseudo-localization check for hard-coded strings and truncation.

`lumen-state` re-exports this crate as `lumen_state::i18n` and adds what needs application state: opening a referenced settings pane, local time, system language detection, `preference` and the status-line checks.

## Adding a message

Add it to the part file of the area that shows it, `src/parts/<area>.rs` (`errors`, `plurals`, `agents`, `chat`, `settings`, `workspace`, `git`, `editor`, `terminal`, `browser`, `platform`, `shell`), with the English source and all ten translations. The base catalog (`catalog.rs`) and the overlays (`lang_<code>.rs`) are frozen. The rules are in `src/parts/mod.rs` and are enforced by the tests.

## Dependencies

None outside the standard library.

## Test

```sh
cargo test -p lumen-i18n
```

See the [crate map](../../docs/architecture/crates.md).
