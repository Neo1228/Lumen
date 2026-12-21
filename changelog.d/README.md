# Changelog fragments

Do not edit `CHANGELOG.md` while working on a branch. Add one fragment file per change:

    changelog.d/<owner>-<slug>.md

`<owner>` is your owner name in snake case (`sidebar_home`, `chat_agents`, `settings_a`,
`settings_b`, `editor_files`, `git`, `terminal_browser`, `platform_cli`, `a11y_i18n`, `pixel`,
`motion`, `fixup`); `<slug>` is a short kebab-case name for the change. The first line names the
changelog section, the rest are Markdown bullets in the style of `CHANGELOG.md`:

    section: Added
    - **Tab colour picker** — a ten-colour swatch row in the tab context menu; the colour is saved
      with the tab and shown on the tab strip.

Valid sections: `Added`, `Changed`, `Fixed`, `Removed`, `Security`.

At release time `scripts/changelog_assemble.sh --version <x.y.z>` folds every fragment into a new
`## [x.y.z]` section at the top of `CHANGELOG.md` (owners in a fixed order, then by file name) and
deletes the fragments. `scripts/changelog_assemble.sh --check` validates the fragments and
`scripts/check_docs.sh` runs it. Details: `docs/development/parallel-work.md`.
