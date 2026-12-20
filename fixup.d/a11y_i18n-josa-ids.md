# A11yI18n: Korean particles that depend on the final consonant (audit G8-09)

Six base ids hard-code a particle in the frozen `lang_ko.rs` ("main와", "Ctrl와", "…를"). The frozen overlay
cannot change, so `parts/a11y_i18n.rs` holds new ids whose Korean text uses `{x, josa, …}`. Switch each call site
to the new id (same arguments):

| old id | new id | call site |
|---|---|---|
| `scm.scope.compare_to` | `a11y_i18n.josa.compare_to` | search `scm.scope.compare_to` in `apps/lumen/src/view/inspector/` |
| `git.stash.drop_body` | `a11y_i18n.josa.stash_drop_body` | `apps/lumen/src/view/inspector/source_control_bulk.rs:376` |
| `settings.shortcuts_needs_modifier` | `a11y_i18n.josa.shortcuts_needs_modifier` | `apps/lumen/src/view/settings/shortcuts_pane.rs:1183` |
| `state.msg.type_slash_in_name_to_sign_in` | `a11y_i18n.josa.type_slash_to_sign_in` | `crates/lumen-state/src/agent_launch_plan.rs:279` |
| `overlay.details.notes_help` | `a11y_i18n.josa.notes_help` | `apps/lumen/src/view/overlay_dialogs/details.rs:826` |
| `state.msg.dap_starting_program_via_adapter` | `a11y_i18n.josa.dap_starting_program` | `crates/lumen-state/src/dap.rs:242` |

The old ids can stay in the catalog (frozen); tests that pin them keep passing.
