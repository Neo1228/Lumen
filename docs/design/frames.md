# Page and dialog frames

The frames live in `apps/lumen/src/view/widgets/frame.rs`. The sweep `apps/lumen/src/view/tests/frames.rs` (12 shards in `sweeps.rs`) walks every scene and fails on a dialog or page that leaves them.

## Before

Measured on `6286f91e8` from the element trees of all 604 scenes at 1512 x 948: 45 dialog-role surfaces and 9 full pages. Logical pixels, relative to the panel.

| surface | scene | width | title x,y,h | close right,top,size | footer, left to right |
| --- | --- | --- | --- | --- | --- |
| `about.dialog` | about-dialog | 488 | 24x24x24 | - | check, settings, close |
| `accounts.panel` | accounts-popover | 296 | 16x14x16 | - | - |
| `addrepo.panel` | add-repo-clone | 512 | 40x28x16 | 11x12x28 | close, submit |
| `agent_hooks.dialog` | hook-consent | 460 | 24x24x24 | - | cancel, confirm |
| `agents.changed` | agent-changed | 600 | 20x20x20 | - | cancel, allow |
| `agents.dialog` | agents-registry | 760 | 20x12x24 | 12x20x28 | - |
| `automations.editor` | automations-editor | 1040 | 20x10x24 | 12x8x28 | cancel, save |
| `board.panel` | workspace-board | 920 | 20x20x24 | - | prompt, run, close |
| `bots.templates.dialog` | dialog-bot-templates | 1080 | 24x18x24 | 16x16x28 | support, feedback, bug-intake, issue-triage, briefing … |
| `browser.overlay.panel` | browser-bookmarks | 602 | 26x8x16 | 6x4x24 | - |
| `browser.prompt.card` | browser-prompt-auth | 380 | 12x12x20 | - | cancel, confirm |
| `cleanup.panel` | cleanup-confirm | 640 | 24x24x24 | - | back, remove |
| `confirm.dialog` | confirm-delete-workspace | 420 | 24x24x24 | - | dont_ask, cancel, accept |
| `consent.dialog` | telemetry-consent | 520 | 24x24x24 | - | preview, no, yes |
| `crash.dialog` | crash-dialog | 640 | 24x24x24 | - | delete, copy, dismiss, issue |
| `details.dialog` | edit-details-links | 640 | 24x24x24 | 12x8x28 | cancel, accept |
| `export.dialog` | export-dialog | 480 | 24x24x24 | - | cancel, share, accept |
| `floating.panel` | terminal-floating | 920 | 314x214x20 | - | - |
| `lightbox.stage` | chat-lightbox | 1416 | 12x828x16 | - | zoom_out, zoom_in, rotate, fit, close |
| `newws.panel` | new-task | 512 | 24x24x24 | 12x12x28 | create |
| `notify.dialog` | notification-setup | 500 | 24x24x24 | - | toggle, settings, close, test |
| `onboarding.dialog` | motion-onboarding-provider | 580 | 498x28x16 | - | skip, next |
| `paste.dialog` | large-paste | 520 | 24x24x24 | - | insert, save, cancel |
| `picker.panel` | chat-model-popover-fast | 440 | 42x14x20 | - | - |
| `ports.dialog` | ports-details | 340 | 24x24x24 | - | copy, close |
| `ports.panel` | dark-remote-ports | 340 | 16x14x16 | - | forward |
| `quick.delete` | quick-delete | 340 | 24x24x24 | - | cancel, confirm |
| `quick.edit` | agent-preset-editor | 400 | 24x24x24 | - | cancel, save |
| `quick.panel` | quick-commands | 512 | 24x24x24 | - | close, add |
| `remote.askpass` | remote-askpass | 440 | 24x24x24 | - | cancel, send |
| `remote.panel` | dark-remote-search-text | 640 | 24x24x20 | - | close |
| `resources.panel` | resources-popover | 320 | 16x14x16 | - | - |
| `scm.confirm.dialog` | scm-branches-confirm | 420 | 24x24x24 | - | cancel, go |
| `scm.secrets.dialog` | scm-secrets | 480 | 24x24x24 | - | cancel, go |
| `setup.panel` | setup-guide | 1080 | 24x16x24 | 12x12x28 | - |
| `sheet.dialog` | shortcuts-sheet | 424 | 24x24x24 | 22x24x28 | footer |
| `ssh.add` | ssh-add-host | 340 | 24x24x24 | - | cancel |
| `symbol.picker` | editor-symbols | 400 | 30x8x16 | - | - |
| `task.panel` | task-group | 640 | 24x24x24 | 24x24x28 | remove, refresh |
| `telemetry.dialog` | telemetry-log | 640 | 24x24x24 | - | delete, close |
| `trust.dialog` | trust-dialog | 600 | 24x24x24 | - | cancel, accept |
| `update.dialog` | update-dialog | 500 | 24x24x24 | - | check, download, close |
| `usage.panel` | usage-popover | 440 | 16x14x16 | 16x10x24 | show_limits |
| `whatsnew.dialog` | whats-new | 520 | 24x24x24 | - | guide, close |
| `worker.sheet.panel` | worker | 842 | 33x11x20 | 9x9x24 | - |

### Pages

| page | content maximum | outer padding | header | title | close | scroll |
| --- | --- | --- | --- | --- | --- | --- |
| Settings panes (all, and the General sub-pages) | 720 | 16 to 64 by three steps | 48, trail and x | 24, in the body | header, right | body |
| Inbox | 780 | 16 to 64 by three steps | 48 | 18, header | header, right 24 | body |
| Automations, Orchestration, Evidence, History, Artifacts, Skills, Usage, Dashboard, Mobile | 920 | 28, 16 under 520 | 48 | 18, header | header, right 24 | body under header |
| Landing (empty chat) | chat column | - | none | none | none | none |
| Pull request, forge tasks and projects, plugin page | fill | own | tab | own | tab | body |

Scrim: one alpha (`SCRIM_ALPHA`) everywhere, once as the literal 140. Corner radius: 12, and 0 on the shortcut sheet. Escape closed every dialog except the SSH question and the changed-agent question outside the agent catalog. Enter pressed the focused element, and focus started on the first element in tree order, which could be a delete button (telemetry log). Focus returned to the opener and stayed inside the dialog (runtime layers).

## Rules

### Page

| rule | value | source |
| --- | --- | --- |
| header | 48 high: back and forward, title at 18, actions, close at 12 from the right | DESIGN-RULES T1; one close position, UI-AUDIT S4 |
| content maximum | Reading 720 (settings), Wide 920 (lists, tables, dashboards, inbox), fill (canvas: pull request, boards, device screen) | DESIGN-RULES L2 (600 to 720 for forms); Windows app settings (content about 1000 to 1100 at most); UI-AUDIT S4 |
| outer padding | 24, and 12 when the page is under 520 | Windows NavigationView content margin 24, 12 when minimal (DESIGN-RULES column proportions) |
| scroll | the body scrolls under the fixed header | UI-AUDIT S4 |

Settings pages keep their trail in the header and repeat the page name as the first line of the body, now at the title size.

### Dialog

| rule | value | source |
| --- | --- | --- |
| widths | Confirm 420, Form 520, Detail 640; Workbench 920 for editors and boards with two or more columns. All shrink to the window less 24 a side | UI-AUDIT S5 (420, 520, 640, 920); inside Primer's 296 to 640 range ([Primer Dialog](https://primer.style/product/components/dialog)) |
| title | 18, at 24 from the left and top; a trail (back) may stand above it | DESIGN-RULES T1, S1 |
| close button | where there is one: 28, 12 from the right, centred on the title line | one position, UI-AUDIT S4; hit target at least 24 (WCAG 2.5.8) |
| padding, radius, scrim | 24, 12, `SCRIM_ALPHA` | DESIGN-RULES S1, D1 |
| footer | right-aligned, 24 from the panel's outer edge; the way out before the main action; other or destructive choices may stand at the left. One exception: the update dialog keeps Close last, so Download or Install never stands where Close was | [Apple HIG, Alerts](https://developer.apple.com/design/human-interface-guidelines/alerts); see Button order |
| destructive | danger style, never the focus start, so Enter never takes it by itself | Apple HIG, Alerts; [ARIA APG dialog pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal): focus the least destructive action |
| Escape | cancels | ARIA APG; Apple HIG |
| Enter | presses the focused control | ARIA APG |
| focus | opens on the first text field, else a control marked `safe_start`, else the first way out; never on an action. The key that acts is the one shown: arrows and Tab move the same focus Enter presses. Stays inside; returns to the opener | ARIA APG |

A footer row carries the key `frame.footer`, a title `frame.title`; the sweep finds both by key. A header with a subtitle is 80 high.

A composer row is not an answer footer. The workspace board's prompt row keeps `field, Run prompt, Close` (key `board.composer`): it writes a message, so Run stands beside the field, and moving Close there would have sent a prompt on a practised Close click.

### Button order on each platform

Lumen uses one order on macOS, Windows and Linux: way out first, main action last, at the right.

| platform | convention | source |
| --- | --- | --- |
| macOS | Cancel leading, default button trailing | [Apple HIG, Alerts](https://developer.apple.com/design/human-interface-guidelines/alerts) |
| GNOME (Linux) | Cancel before the affirmative button | [GNOME HIG, Dialogs](https://developer.gnome.org/hig/patterns/feedback/dialogs.html) |
| Windows | action buttons leftmost, the safe button rightmost | [Microsoft, Dialog controls](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/dialogs-and-flyouts/dialogs) |

Windows differs, and Lumen does not follow it per platform. The app draws its own controls and has one layout on all three; a second order would move Delete and Run between the systems a person uses, and double every dialog picture and test. The keys follow all three: Escape takes the way out, Enter never takes a destructive action by itself.

### Popovers, menus and sheets

* Popovers (accounts, ports, resources, usage) share the radius and Escape, and are 320 wide; usage is 440 because two columns of limits do not fit 320. They keep a compact title at 16 and take no footer rule and no focus start.
* The shortcut sheet shares the title position, close position, footer and Escape. It docks to the right edge at 420 with no radius.
* Menus are outside these frames.

## Counts after

"Framed" leaves out the exceptions and popovers below.

| measure | before, framed | after, framed |
| --- | --- | --- |
| dialog widths | 16 | 4 (420, 520, 640, 920) |
| title positions | 9 | 2 (the add-project field page has a back trail above) |
| close positions | 6 | 1 |
| footer right insets | 7 | 1 (24) |

## Exceptions

| surface | why it takes no dialog frame |
| --- | --- |
| `page.surface.*`, `settings.surface` | full pages; the page frame applies |
| `lightbox.stage` | full-window picture viewer |
| `floating.panel`, `worker.sheet.panel` | movable or docked work surfaces with their own header bar |
| `picker.panel`, `symbol.picker` | pickers anchored to the composer or the editor |
| `browser.overlay.panel`, `browser.prompt.card` | drawn inside the browser pane, sized by the page |
| `sheet.dialog` | right-docked sheet |
| `onboarding.dialog` | not migrated. Only its width changed (640). It keeps its step header and its own Skip, Back, Next row and keys, which first run (UI program step 8) redesigns |

## Not covered

* The sweep asserts the set of modal surfaces the scenes open and the number of places in the view code that raise one (63). It checks the framed ones; popovers get width only, exceptions nothing.
* Variants of a dialog with no scene: the skills import preview, the other browser settings questions, an agent update.
* Arrow keys move focus only where the dialog keeps its own choice (paste, confirmations, folder trust). Elsewhere Tab does.
