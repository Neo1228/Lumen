# Fixup requests

An owner never edits a shared registry file. When a change needs one (a new `State` field in
`lib.rs`, a dependency in a `Cargo.toml`, a new settings pane, a new `PickerKind` variant), the
owner writes a request here:

    fixup.d/<owner>-<slug>.md

State the file, the exact lines to add and why. The Fixup owner applies the requests last and
deletes the files. Details: `docs/development/parallel-work.md`.
