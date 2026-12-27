# lumen (app)

Lumen desktop application: a native GPU-rendered coding-agent workspace with a three-column layout, tabs, multi-provider sessions, editor, terminal, browser and companion access.

## Public surface

- Binary `lumen`: dispatches headless subcommands through `lumen-cli`, then starts the GUI through `lumen-framework`
- `view/`: chat, editor, terminal, browser, agents, settings, picker and forge views over `lumen-state::State`
- `theme_tokens`, `icons`: design tokens and icon assets
- Headless flags from the framework: `--snap`, `--size`, `--scale`, `--scene`, `--tree`, `--script`, `--a11y`

## Dependencies

`lumen-framework`, `lumen-cli`, `lumen-core`, `lumen-state`, `lumen-terminal`, `lumen-provider`, `lumen-integrations`, `unicode-segmentation`; dev: `accesskit`, `roxmltree`. Also `lumen-editor`, `lumen-computer`, `lumen-platform`, `lumen-agent-history`, `lumen-render`.

## Test

```sh
cargo test -p lumen
```

## Status

Main application; see docs/architecture/README.md for the UI design.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
