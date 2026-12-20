# SettingsB — default keep-awake mode (Fixup-owned lib.rs)

File: `crates/lumen-state/src/lib.rs:984` (Fixup-owned). Change the initial state default
`keepawake_mode: KeepAwakeMode::Busy` -> `KeepAwakeMode::Off` (audit PDEF-10, reference
`keepComputerAwakeWhileAgentsRun: false`). Verify `crates/lumen-state/src/workspaces/scene.rs:230`
and persist golden tests that explicitly set modes still pass.
