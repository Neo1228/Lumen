# Size scale

Tokens live in `crates/ui/src/scale.rs` (`lumen_ui::scale`). Rules: `.local/proposals/DESIGN-RULES.md`.

Status: work in progress. Not done: the literal guard test, states (pressed), line-length caps, the after counts and the exception list.

## Scale

| Kind | Values (px) | Rule |
| --- | --- | --- |
| Text | 11, 12, 13, 14, 18, 24; Hangul drawn at 12 or more | T1, T2 |
| Line height | 16, 16, 20, 20, 24, 32 in the same order; code 12 on 16 | T3 |
| Weight | 400, 500, 600 | T5 |
| Spacing | 2, 4, 6, 8, 12, 16, 20, 24, 32 | S1 (Fluent 2, Primer) |
| Radius | 4, 6, 8, 12, pill; nested = outer minus gap, at least 4 | D1 |
| Icon | 12 (11 text), 14 (12, 13), 16 (13, 14), 20 (18) | I1 |
| Control height | 24, 28, 32; 20 inside a control; target at least 24 | C1, C2 (WCAG 2.5.8) |
| Row | 28 one line, 44 two lines | R1, R2 |
| Line length | help 520, prose 600 (tokens only, not applied) | T4 |

## Measured before (main at 866e1227f)

Source literals and token uses, by script; test code excluded.

### text size: 19 distinct values, 2454 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 9 | 8 | 1 | `view/settings/surface_tiles.rs` 8 |
| 9.5 | 1 | 1 | `view/settings/surface_tiles.rs` 1 |
| 10 | 93 | 32 | `view/settings/surface_tiles.rs` 11, `view/inspector/source_control_scope.rs` 7, `view/inspector/source_control_history.rs` 6 |
| 10.5 | 2 | 1 | `view/settings/surface_tiles.rs` 2 |
| 10.8 | 2 | 1 | `view/settings/surface_tiles.rs` 2 |
| 11 | 558 | 139 | `view/skills/dialogs.rs` 17, `view/inspector/search.rs` 16, `view/shell/dialogs_new/dialog.rs` 15 |
| 11.5 | 195 | 43 | `view/inspector/viewer_editor/footer.rs` 22, `view/inspector/viewer_table.rs` 13, `view/onboarding.rs` 9 |
| 12 | 988 | 196 | `view/approval/attention.rs` 22, `view/automations/list.rs` 22, `view/composer_chrome.rs` 21 |
| 12.5 | 80 | 31 | `view/bots_templates/dialog.rs` 12, `view/settings/mcp/list.rs` 6, `view/settings/accounts.rs` 5 |
| 13 | 399 | 119 | `view/plugin_page.rs` 24, `view/settings/nav.rs` 19, `view/chat/tools.rs` 16 |
| 14 | 74 | 30 | `view/settings/mcp/catalog.rs` 6, `view/terminal/search.rs` 6, `view/browser/new_tab.rs` 4 |
| 15 | 2 | 1 | `view/settings/orchestration.rs` 2 |
| 16 | 5 | 4 | `view/inspector/viewer_notebook.rs` 2, `view/browser/new_tab.rs` 1, `view/orchestration/body.rs` 1 |
| 18 | 38 | 19 | `view/overlay_dialogs/agent.rs` 4, `view/bots_templates/dialog.rs` 3, `view/shell/dialogs.rs` 3 |
| 20 | 3 | 3 | `view/forge_pages/pr_page.rs` 1, `view/shell/dialogs_setup.rs` 1, `view/stats.rs` 1 |
| 22 | 1 | 1 | `view/mobile.rs` 1 |
| 24 | 2 | 1 | `view/mobile.rs` 2 |
| 26 | 1 | 1 | `view/mobile.rs` 1 |
| 28 | 2 | 1 | `view/chat/landing.rs` 2 |

### line height: 21 distinct values, 742 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 1.25 | 1 | 1 | `view/chat/metrics.rs` 1 |
| 1.35 | 1 | 1 | `ui/style.rs` 1 |
| 1.5 | 1 | 1 | `view/chat/metrics.rs` 1 |
| 1.7 | 1 | 1 | `view/chat/blocks.rs` 1 |
| 12 | 2 | 1 | `view/settings/surface_tiles.rs` 2 |
| 13 | 1 | 1 | `view/settings/surface_tiles.rs` 1 |
| 14 | 37 | 15 | `view/settings/surface_tiles.rs` 7, `view/inspector/diff_conflict.rs` 4, `view/inspector/diff_author.rs` 3 |
| 15 | 50 | 28 | `view/skills/dialogs.rs` 8, `view/skills/list.rs` 7, `view/pickers/quick_open.rs` 3 |
| 16 | 355 | 109 | `view/plugin_page.rs` 25, `view/inspector/search.rs` 17, `view/shell/dialogs_task.rs` 13 |
| 16.5 | 1 | 1 | `view/inbox/rows.rs` 1 |
| 17 | 44 | 27 | `view/automations/list.rs` 7, `view/artifacts.rs` 5, `view/stats.rs` 5 |
| 17.875 | 1 | 1 | `view/settings/orchestration.rs` 1 |
| 18 | 152 | 58 | `view/plugin_page.rs` 32, `view/overlay_dialogs/platform.rs` 9, `view/orchestration/start.rs` 6 |
| 18.5 | 1 | 1 | `view/inspector/viewer_markdown.rs` 1 |
| 19 | 5 | 5 | `view/history.rs` 1, `view/history_cli.rs` 1, `view/settings/mod.rs` 1 |
| 20 | 77 | 50 | `view/settings/nav.rs` 8, `view/approval/compact.rs` 6, `view/settings/general_sub/open_in.rs` 4 |
| 21 | 1 | 1 | `view/approval/attention.rs` 1 |
| 22 | 2 | 2 | `view/evidence.rs` 1, `view/overlay_dialogs/updates.rs` 1 |
| 24 | 6 | 5 | `view/queue_panel.rs` 2, `view/inspector/source_control_menus.rs` 1, `view/inspector/viewer_notebook.rs` 1 |
| 28 | 1 | 1 | `view/pickers/model_footer.rs` 1 |
| 32 | 2 | 2 | `view/agent_cards.rs` 1, `view/settings/metrics.rs` 1 |

### weight: 4 distinct values, 357 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| bold | 11 | 9 | `view/chat/landing.rs` 2, `view/shell/bots.rs` 2, `view/forge_pr_files/tree.rs` 1 |
| medium | 224 | 107 | `view/widgets/buttons.rs` 7, `view/widgets/labels.rs` 7, `view/inbox/page.rs` 6 |
| regular | 21 | 14 | `view/approval/attention.rs` 3, `view/widgets/segmented.rs` 3, `view/settings/link_row.rs` 2 |
| semibold | 101 | 69 | `view/agent_cards.rs` 4, `view/settings/mcp/catalog.rs` 4, `view/automations/list.rs` 3 |

### letter spacing: 0 distinct values, 0 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |

### gap: 17 distinct values, 972 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| -4 | 1 | 1 | `view/shell/bots.rs` 1 |
| 1 | 19 | 17 | `view/automations/list.rs` 2, `view/widgets/marks.rs` 2, `view/agents_catalog.rs` 1 |
| 2 | 66 | 51 | `view/agents_catalog.rs` 3, `view/dashboard.rs` 3, `view/bots_templates/detail.rs` 2 |
| 3 | 9 | 9 | `view/agents_catalog.rs` 1, `view/agents_registry.rs` 1, `view/bots_templates/list.rs` 1 |
| 4 | 186 | 104 | `view/inspector/source_control_history.rs` 8, `view/inspector/files.rs` 7, `view/automations/sidebar.rs` 6 |
| 5 | 4 | 4 | `view/browser/tabs.rs` 1, `view/forge_projects/table.rs` 1, `view/inspector/viewer_tabs.rs` 1 |
| 6 | 205 | 114 | `view/forge_pages/details.rs` 7, `view/history_cli.rs` 5, `view/forge_pr_edit.rs` 4 |
| 7 | 2 | 2 | `view/bots_templates/list.rs` 1, `view/settings/remote.rs` 1 |
| 8 | 343 | 158 | `view/automations/list.rs` 11, `view/orchestration/body.rs` 10, `view/bots_templates/dialog.rs` 9 |
| 10 | 59 | 45 | `view/agents_catalog.rs` 3, `view/settings/terminal_themes.rs` 3, `view/shell/popovers/ports.rs` 3 |
| 12 | 57 | 37 | `view/shell/dialogs_new/dialog.rs` 5, `view/mobile.rs` 3, `view/settings/mcp/catalog.rs` 3 |
| 14 | 8 | 6 | `view/settings/link_row.rs` 2, `view/settings/surface_tiles.rs` 2, `view/bots_templates/detail.rs` 1 |
| 16 | 9 | 7 | `view/forge_projects/roadmap.rs` 2, `view/settings/rows.rs` 2, `view/chat/landing.rs` 1 |
| 20 | 1 | 1 | `view/forge_pages/details.rs` 1 |
| 24 | 1 | 1 | `view/shell/dialogs_setup.rs` 1 |
| 28 | 1 | 1 | `view/mobile.rs` 1 |
| 32 | 1 | 1 | `view/browser/new_tab.rs` 1 |

### padding: 22 distinct values, 1356 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 1 | 39 | 16 | `view/agent_cards.rs` 8, `view/approval/compact.rs` 8, `view/user_input_card.rs` 4 |
| 2 | 55 | 27 | `view/inspector/files.rs` 12, `view/inspector/search.rs` 3, `view/shell/popovers/ports.rs` 3 |
| 3 | 10 | 8 | `view/inspector/viewer_tabs.rs` 2, `view/widgets/segmented.rs` 2, `view/chat/blocks/list.rs` 1 |
| 4 | 173 | 76 | `view/inbox/paired.rs` 9, `view/inspector/source_control_list.rs` 7, `view/chat/rollup.rs` 6 |
| 5 | 12 | 10 | `view/agents_catalog.rs` 2, `view/chat/rollup.rs` 2, `view/browser/logs.rs` 1 |
| 6 | 122 | 67 | `view/queue_panel.rs` 6, `view/approval/compact.rs` 4, `view/approval/preview.rs` 4 |
| 7 | 7 | 2 | `view/shell/quick_menu.rs` 6, `view/widgets/text_area.rs` 1 |
| 8 | 382 | 143 | `view/shell/sidebar.rs` 13, `view/forge_projects/pickers.rs` 10, `view/inspector/files.rs` 10 |
| 9 | 7 | 6 | `view/approval/preview.rs` 2, `view/inspector/files.rs` 1, `view/settings/general_sub.rs` 1 |
| 10 | 140 | 65 | `view/agents_catalog.rs` 7, `view/inspector/source_control_bulk.rs` 7, `view/automations/editor_dialog.rs` 6 |
| 11 | 4 | 4 | `view/chat/messages/bubble.rs` 1, `view/mod.rs` 1, `view/settings/nav.rs` 1 |
| 12 | 218 | 95 | `view/settings/nav.rs` 14, `view/inspector/source_control_history.rs` 12, `view/inspector/source_control_refs.rs` 8 |
| 13 | 4 | 1 | `view/pickers/jump.rs` 4 |
| 14 | 32 | 20 | `view/orchestration/cards.rs` 4, `view/agent_cards.rs` 3, `view/inspector/viewer_header.rs` 3 |
| 15 | 2 | 1 | `view/toasts.rs` 2 |
| 16 | 71 | 38 | `view/forge_pages/conversation.rs` 9, `view/bots_templates/dialog.rs` 6, `view/shell/dialogs/cleanup.rs` 5 |
| 18 | 6 | 4 | `view/inspector/debug.rs` 2, `view/inspector/viewer_markdown.rs` 2, `view/shell/dialogs_setup.rs` 1 |
| 20 | 41 | 20 | `view/agents_registry.rs` 4, `view/automations/editor_dialog.rs` 4, `view/browser/viewport.rs` 4 |
| 22 | 4 | 3 | `view/inspector/source_control_menus.rs` 2, `view/chat/messages.rs` 1, `view/chat/messages/errors.rs` 1 |
| 24 | 21 | 12 | `view/tasks_page.rs` 4, `view/forge_projects.rs` 3, `view/browser/viewport.rs` 2 |
| 28 | 5 | 4 | `view/shell/dialogs_setup.rs` 2, `view/settings/nav.rs` 1, `view/shell/bots.rs` 1 |
| 32 | 1 | 1 | `view/chat/mod.rs` 1 |

### radius: 14 distinct values, 777 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 1 | 2 | 1 | `view/widgets/drag.rs` 2 |
| 1.5 | 1 | 1 | `view/widgets/marks.rs` 1 |
| 2 | 25 | 16 | `view/shell/pet.rs` 6, `view/chat/blocks/list.rs` 2, `view/forge_pr_files/header.rs` 2 |
| 3 | 38 | 28 | `view/inspector/viewer_tabs.rs` 4, `view/composer/dictation.rs` 2, `view/onboarding.rs` 2 |
| 4 | 70 | 47 | `view/inspector/viewer_editor/footer.rs` 5, `view/inspector/viewer_editor_lsp.rs` 5, `view/inspector/viewer/image.rs` 4 |
| 6 | 200 | 99 | `view/inspector/search.rs` 8, `view/forge_pr_files/header.rs` 6, `view/inspector/files.rs` 6 |
| 8 | 333 | 157 | `view/overlay_dialogs/details.rs` 9, `view/shell/sidebar.rs` 8, `view/agent_cards.rs` 7 |
| 9 | 1 | 1 | `view/pickers/quick_open.rs` 1 |
| 10 | 84 | 50 | `view/settings/surface_tiles.rs` 7, `view/approval/attention.rs` 4, `view/forge_pages/conversation.rs` 4 |
| 11 | 1 | 1 | `view/shell/new_tab.rs` 1 |
| 12 | 11 | 10 | `view/mobile.rs` 2, `view/composer/dictation.rs` 1, `view/forge_pages/details.rs` 1 |
| 14 | 6 | 6 | `view/agent_cards.rs` 1, `view/chat/messages/bubble.rs` 1, `view/composer.rs` 1 |
| 18 | 4 | 4 | `view/browser/new_tab.rs` 1, `view/chat/mod.rs` 1, `view/composer/send.rs` 1 |
| 24 | 1 | 1 | `view/bots_templates/dialog.rs` 1 |

### icon size: 13 distinct values, 720 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 8 | 3 | 3 | `view/settings/surface_tiles.rs` 1, `view/shell/window_controls.rs` 1, `view/terminal/content.rs` 1 |
| 10 | 34 | 17 | `view/settings/surface_tiles.rs` 5, `view/inspector/diff_author.rs` 3, `view/inspector/source_control_bulk.rs` 3 |
| 11 | 7 | 3 | `view/inspector/diff/notes.rs` 3, `view/dashboard/agent_rows.rs` 2, `view/forge_projects.rs` 2 |
| 12 | 192 | 78 | `view/inspector/files.rs` 11, `view/shell/bots.rs` 8, `view/shell/workspaces/card.rs` 8 |
| 13 | 15 | 9 | `view/shell/tabs.rs` 4, `view/inspector/source_control_refs.rs` 3, `view/forge_projects/table.rs` 2 |
| 14 | 319 | 108 | `view/terminal/toolbar.rs` 14, `view/shell/new_tab.rs` 13, `view/inspector/viewer_header.rs` 12 |
| 15 | 4 | 2 | `view/context_menu.rs` 3, `view/automations/list.rs` 1 |
| 16 | 105 | 45 | `view/settings/nav.rs` 10, `view/composer_chrome.rs` 7, `view/agents_catalog.rs` 5 |
| 18 | 6 | 4 | `view/browser/viewport.rs` 2, `view/terminal/content.rs` 2, `view/bots_templates/dialog.rs` 1 |
| 20 | 29 | 13 | `view/settings/mcp/catalog.rs` 8, `view/settings/integrations.rs` 4, `view/inbox/page.rs` 3 |
| 24 | 3 | 3 | `view/chat/rollup.rs` 1, `view/inbox/page.rs` 1, `view/shell/status.rs` 1 |
| 32 | 2 | 2 | `view/shell/new_tab.rs` 1, `view/shell/popovers/ports.rs` 1 |
| 80 | 1 | 1 | `view/chat/landing.rs` 1 |

### control/row height: 46 distinct values, 2106 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 16 | 418 | 155 | `view/inspector/search.rs` 14, `view/chat/rollup.rs` 10, `view/forge_pr_files/header.rs` 10 |
| 17 | 32 | 15 | `view/inspector/viewer_editor_lsp.rs` 14, `view/stats.rs` 4, `view/settings/accounts.rs` 2 |
| 18 | 151 | 83 | `view/bots_templates/dialog.rs` 9, `view/shell/dialogs_task.rs` 8, `view/stats.rs` 8 |
| 18.5 | 1 | 1 | `view/inspector/viewer_markdown.rs` 1 |
| 19 | 5 | 4 | `view/overlay_dialogs/details.rs` 2, `view/inspector/source_control_history.rs` 1, `view/skills/list.rs` 1 |
| 20 | 173 | 89 | `view/inspector/diff_preview.rs` 9, `view/overlay_dialogs/details.rs` 5, `view/shell/bots.rs` 5 |
| 21 | 4 | 4 | `view/chat/messages/tool_run.rs` 1, `view/settings/metrics.rs` 1, `view/settings/shortcuts.rs` 1 |
| 22 | 49 | 27 | `view/stats.rs` 5, `view/settings/surface_tiles.rs` 4, `view/shell/popovers/ports.rs` 4 |
| 23 | 2 | 1 | `view/forge_pages/conversation.rs` 2 |
| 24 | 326 | 149 | `view/inspector/search.rs` 14, `view/inspector/source_control_list.rs` 12, `view/chat/rollup.rs` 9 |
| 25 | 6 | 3 | `view/app_menu.rs` 2, `view/settings/rows.rs` 2, `view/widgets/rows.rs` 2 |
| 26 | 99 | 59 | `view/automations/list.rs` 4, `view/inspector/source_control_history.rs` 4, `view/inspector/test_explorer.rs` 4 |
| 27 | 5 | 3 | `view/overlay_dialogs/details.rs` 3, `view/settings/surface_tiles.rs` 1, `view/shell/dialogs_new.rs` 1 |
| 28 | 217 | 104 | `view/shell/dialogs_new/dialog.rs` 11, `view/composer_chrome.rs` 7, `view/automations/list.rs` 5 |
| 30 | 56 | 33 | `view/automations/sidebar.rs` 5, `view/history_cli.rs` 5, `view/plugin_page.rs` 5 |
| 32 | 169 | 80 | `view/agents_catalog.rs` 6, `view/onboarding.rs` 6, `view/plugin_page.rs` 6 |
| 33 | 1 | 1 | `view/overlay_dialogs/details.rs` 1 |
| 34 | 56 | 32 | `view/history.rs` 5, `view/bots_templates/dialog.rs` 3, `view/chat/find_bar.rs` 3 |
| 35 | 5 | 4 | `view/forge_pages/pr_page.rs` 2, `view/forge_checks.rs` 1, `view/inspector/files.rs` 1 |
| 36 | 68 | 43 | `view/browser/library.rs` 5, `view/shell/new_tab.rs` 5, `view/shell/dialogs/cleanup.rs` 3 |
| 37 | 3 | 3 | `view/bots_templates.rs` 1, `view/pickers/model_footer.rs` 1, `view/shell/dialogs_new.rs` 1 |
| 38 | 23 | 18 | `view/agents_catalog.rs` 2, `view/automations/list.rs` 2, `view/forge_pages/pr_page.rs` 2 |
| 39 | 1 | 1 | `view/settings/general_sub/open_in.rs` 1 |
| 40 | 38 | 25 | `view/overlay_dialogs/platform.rs` 3, `view/settings/accounts.rs` 3, `view/settings/mcp/catalog.rs` 3 |
| 41 | 5 | 3 | `view/tasks_page.rs` 3, `view/browser.rs` 1, `view/settings/metrics.rs` 1 |
| 42 | 6 | 5 | `view/stats.rs` 2, `view/agent_cards.rs` 1, `view/agents_catalog.rs` 1 |
| 44 | 39 | 26 | `view/forge_projects.rs` 3, `view/forge_projects/pickers.rs` 3, `view/inspector/source_control_refs.rs` 3 |
| 45 | 5 | 4 | `view/shell/quick_menu.rs` 2, `view/onboarding.rs` 1, `view/pickers/mod.rs` 1 |
| 46 | 10 | 7 | `view/shell/board.rs` 3, `view/shell/dialogs.rs` 2, `view/approval/metrics.rs` 1 |
| 48 | 16 | 13 | `view/pickers/composer_popover.rs` 2, `view/shell/board.rs` 2, `view/shell/quick_menu.rs` 2 |
| 49 | 1 | 1 | `view/theme.rs` 1 |
| 50 | 2 | 1 | `view/overlay_dialogs/details.rs` 2 |
| 51 | 5 | 3 | `view/pages.rs` 2, `view/tasks_page.rs` 2, `view/automations/editor_dialog.rs` 1 |
| 52 | 25 | 15 | `view/shell/dialogs/cleanup.rs` 4, `view/settings/nav.rs` 3, `view/shell/quick_menu.rs` 3 |
| 54 | 11 | 7 | `view/agents_catalog.rs` 2, `view/artifacts.rs` 2, `view/automations/editor_dialog.rs` 2 |
| 56 | 15 | 10 | `view/bots_templates/dialog.rs` 3, `view/agents_catalog.rs` 2, `view/inspector/source_control_refs.rs` 2 |
| 57 | 3 | 2 | `view/settings/link_row.rs` 2, `view/settings/integrations.rs` 1 |
| 58 | 8 | 6 | `view/agent_cards.rs` 2, `view/pickers/jump.rs` 2, `view/automations.rs` 1 |
| 59 | 1 | 1 | `view/settings/metrics.rs` 1 |
| 60 | 14 | 6 | `view/bots_templates/dialog.rs` 5, `view/artifacts.rs` 3, `view/history_cli.rs` 2 |
| 61 | 1 | 1 | `view/bots_templates.rs` 1 |
| 62 | 4 | 3 | `view/agents_catalog.rs` 2, `view/bots_templates/dialog.rs` 1, `view/skills.rs` 1 |
| 64 | 10 | 8 | `view/bots_templates/dialog.rs` 2, `view/forge_pr_files.rs` 2, `view/evidence.rs` 1 |
| 68 | 10 | 6 | `view/history.rs` 2, `view/inspector/viewer/banners.rs` 2, `view/pickers/row.rs` 2 |
| 70 | 5 | 2 | `view/settings/terminal_themes.rs` 4, `view/forge_pages/conversation.rs` 1 |
| 72 | 2 | 1 | `view/pickers/rows.rs` 2 |

### border width: 4 distinct values, 381 sites

| Value | Sites | Files | Most in |
| --- | --- | --- | --- |
| 1 | 367 | 186 | `view/browser/viewport.rs` 8, `view/overlay_dialogs/details.rs` 7, `view/bots_templates/dialog.rs` 6 |
| 1.5 | 6 | 5 | `view/inspector/viewer/code.rs` 2, `view/agent_cards.rs` 1, `view/onboarding.rs` 1 |
| 2 | 6 | 5 | `view/browser/viewport.rs` 2, `view/forge_projects.rs` 1, `view/shell/dock.rs` 1 |
| 3 | 2 | 2 | `view/overlay_dialogs/details.rs` 1, `view/widgets/forms.rs` 1 |
