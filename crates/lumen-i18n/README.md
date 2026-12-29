# lumen-i18n

The localised message catalog: the frozen English base catalog, the ten locale overlays, the per-owner message parts and the formatting helpers (arguments, plurals, numbers, relative time). It depends on no other Lumen crate, so any crate can translate without pulling in application state.

## Public surface

- `Language`, the language table and display names.
- The merged catalog: the base catalog plus every part in `parts/`, looked up by message id.
- `Arg`, `display_arg` and the plural and number formatters.
- `message_time_with` and `relative_time_with`: the cores of the time formatters, taking the renderer so plugin language packs still apply.
- `coverage`: translated and total message counts per language; the published table in [Translation coverage](../../docs/development/i18n-coverage.md) must match it.
- `pseudolocalize` and `PSEUDO_ENV`: the pseudo-localization check for hard-coded strings and truncation.

`lumen-state` re-exports this crate as `lumen_state::i18n` and adds `tr`, system language detection and `preference` and the status-line checks, which need application state.

## Adding a message

Add it to exactly one part file, `src/parts/<owner>.rs`, with the English source and all ten translations. The base catalog (`catalog.rs`) and the overlays (`lang_<code>.rs`) are frozen. The rules are in `src/parts/mod.rs` and are enforced by the tests.

## Dependencies

None outside the standard library.

## Test

```sh
cargo test -p lumen-i18n
```

See the [crate map](../../docs/architecture/crates.md).
