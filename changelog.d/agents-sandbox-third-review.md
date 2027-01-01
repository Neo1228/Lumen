section: Fixed
- With the command sandbox on, Lumen downloads missing Rust and Go dependencies for the language server and the compiler check, and says so above the editor. At **No network** it names the command instead.
- A compiler check that fails says why; it no longer reports "no diagnostics".
- A language server that is refused a write outside the project is reported once, with the path.
- Discarding a section, a folder or a selection, and stashing, leave files alone whose filter was not applied. Discarding one of them says what would be lost.
- **Abort** works for a rebase with `exec` lines.
- Staging in a project with many nested repositories is faster.
