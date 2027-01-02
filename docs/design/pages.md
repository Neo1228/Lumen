# One page for each thing

Three things had several screens: a workspace, what waits for a person, and an orchestration run. Each now has one page in the page frame ([frames.md](frames.md)). A page is a view: what is stored, the command and shortcut ids and what a phone receives are the same as before.

Sources are named by section: **UA** is the interface audit, **FR** the fine-grained review, **UX** the UX research, **SR** the surfaces research for orchestration, **DR** the design rules.

Steps are counted from the main window with the default 280 px sidebar: a click, a chord, typing one text and Enter are one step each.

## 1. Before

### Workspaces

| Screen | Ways in | Steps | Shows |
| --- | --- | ---: | --- |
| Dashboard page | palette "Open agent dashboard"; `dashboard.toggle` (no default key) | 3 | cards in four lanes: name, branch, project, agent count, age or wait, the waiting command, up to three agents |
| Workspace board dialog | grid button in the Projects header (on hover, only from a 380 px sidebar); `/worktree board`; `workspace.openBoard` (no default key) | 2 | rows: name, comment, branch, project, `●3 ↑2`, agent state, checkpoint status, pull request, CI, last commit; a prompt field |
| Review workspaces dialog | brush button in the same header (380 px too); palette "Clean up workspaces"; Settings, Workspaces; "Delete" on several selected sidebar rows | 3 | rows: name, project, branch, evidence (merged, uncommitted, unpushed, ignored files, idle), age; five filters with counts |
| Sidebar list | always there | 0 | name, age, agent marks, pull request mark, "Needs you" |
| Attention popover | status bar | 1 | workspaces and notices that wait |

Five surfaces, ten ways in. Name, branch, project, agent state, age and "uncommitted" each stand on three or more of them: 6 duplicate facts.

The copies could disagree:

- The dashboard read the sidebar's list, so a folded project, a hidden project, an archived workspace and the sidebar's search text removed cards. The board and the cleanup list read every project.
- "Idle" on the board meant no built-in agent runs; the dashboard also counted terminal agents.
- Age was the last commit on the board and in the cleanup list, and the last activity on the dashboard.
- With a search typed, the dashboard's ⋯ menu took its workspace from the unfiltered list, so "Move to" and "Open" could act on another card than the one pressed.

| Action | Where | Consequence |
| --- | --- | --- |
| Open a workspace or an agent | all | harmless |
| Search, project filter, sort, Refresh, tick rows | dashboard, cleanup | harmless |
| Move a card to another lane, Reset | dashboard: drag or ⋯ | until the app quits |
| Sleep, Wake, Restore | board: ⋯ or `s` | can be taken back |
| Open in another app | board: ⋯ | harmless |
| Approve a simple waiting command | dashboard card | runs the command |
| Stop or interrupt an agent | dashboard agent row | ends a turn |
| Run prompt | board | starts a chat and sends |
| Delete n, then Delete in the question | cleanup | cannot be taken back |

What the sources say: three designs for one list, names cut at 215 px while half the window is empty (UA 4 no. 4); merge them into a table with selection for cleanup (UA F9); a toast asks for the same approval as the card under it (UA F10); `●3 ↑2` is not readable (FR, still open); who needs me comes first and rows hold still (UX 5, principle 8); a state is an icon and a word, once (UX F9).

### Inbox

| Screen | Ways in | Steps | Shows |
| --- | --- | ---: | --- |
| Inbox page | rail bell; header chip when the rail is off; `/inbox`; a toast or banner without a target | 1 | running chats, notices in three groups, a detail card, paired phones |
| Attention popover | status bar | 1 | unread notices and waiting workspaces |
| Toasts | by themselves | 0 | the newest notices; approvals with Approve |
| Requests above the composer | in the chat | 0 | the oldest request of a bot or worker, with Allow and Deny |

Four surfaces, five ways in; title, text and state of a notice stand on three of them, paired phones also on the Mobile page and in Settings: 4 duplicate facts.

- The Inbox could not answer anything: a waiting request was a notice that led to the chat.
- **Send and the two quick replies sent nothing.** They only wrote "Reply sent" on the status line.
- With more notices than fit, the rest could not be reached: the list was clipped and did not scroll.
- Opening a notice marked it read and moved its row to another group.

| Action | Consequence |
| --- | --- |
| Open, mark read or unread, filter, search | harmless |
| Mark all read, Clear completed, clear one | notices are gone; the work is not |
| Quick reply, Send | none (see above) |

What the sources say: the one approval that blocks an agent weighs as much as six notices, and a third of the page is an empty "Select an item" (UA 4 no. 10); Claude's agent view puts "needs input" on top and lets a person peek and reply without opening (UX 1, parallel agents; SR Q1); work stalls on unseen approvals (UX 2).

### Orchestration run

| Screen | Ways in | Steps | Shows |
| --- | --- | ---: | --- |
| Orchestration page | palette "Open orchestration"; Settings, Orchestration; a notice of a waiting run | 3 | run, what waits, tasks, history, messages, how agents run |
| Start form on that page | "New run"; palette "Start an orchestration run" | 3 | goal, base, agent kind, budget, plan |
| Results: cards on that page, the diff viewer, the evidence ledger | buttons on the page | 4 | files, doubts, combined changes |
| Requests above the composer | in the chat | 0 | one worker request |

Four surfaces, six ways in. A task in review stood three times in a row: the question, the row and the open card, each with its state; "cost not known" up to four times; how agents run on the page and in the form: 5 duplicate facts.

| Action | Consequence |
| --- | --- |
| Open a task, view changes, evidence, older and newer run, copy the command | harmless |
| Allow, Deny, Approve, Reject, Accept, Add budget, allow or remove commands | the run goes on or a task ends |
| Go, Resume, Retry, Let the agent resolve | starts agents, costs money |
| Cancel run, Cancel waiting tasks (two presses each) | ends agents |
| Apply to my files, Undo | changes files; Undo takes it back |

What the sources say: one row per task that opens in place and carries Approve and Reject (UA F7); leave out an unknown cost and the run id, move "How agents run" to the form and settings, name the choice by its effect (UA F8); groups in the order needs you, problem, working, waiting, done (SR Q1); colour edges repeat the state (UX F9).

## 2. Design

### Workspaces page

What a person does here first: see who waits, then what runs, then tidy. The tools that show the same thing (UX 1, SR Q1): Claude agent view (rows by state, "needs input" on top), VS Code Agents window (list with state and change counts), Conductor (clean-up at archive). None uses columns; a table row at 920 px holds a name that a lane of 215 px cuts.

1. **Header:** title, New workspace (UA S4: one main action at the right of the title).
2. **Toolbar:** search, project, sort, Refresh. Below it the filters All, Merged, Idle 30d+, No changes, Has changes, with counts.
3. **Selection line:** Select all, the count, and with a tick Clear selection and Delete n.
4. **Groups:** Needs you, Working, Done, Idle. An empty group is not drawn, except as a place to drop a dragged row. Inside Needs you the longest wait is first; elsewhere the chosen order, by name at first, so a row never moves because of output.
5. **Row:** tick box, name and comment, then project, branch and evidence in words with what would be lost first; pull request and checks; age; ⋯. Agents of the workspace stand under it, one line each, with Stop. A waiting command stands under it in full with Approve, or Review when it needs a closer look.
6. **Prompt:** opens under its own row, so the target cannot be mistaken: field, Run prompt, Cancel.

| State | What shows |
| --- | --- |
| First scan | spinner and placeholder rows |
| No project | the sentence and "Add project" or "New workspace" |
| Nothing matches | the sentence and "Clear filters" |
| A folder is gone | "Folder missing" on its row |
| Some deletions failed | the result list names each; the rows stay |
| Prompt cannot run | the reason under the field, the text stays |

Narrow window: the age joins the second line, the project and sort buttons go under the search field.

Deleting keeps its question in a dialog, which the audit calls good (UA 7): it lists what goes, ignored files included, and starts on Back.

### Inbox

First: answer what blocks an agent; then read what finished.

1. **Toolbar:** filters, search, Mark all read, Clear completed.
2. **Needs you:** each waiting request as a card with who asks, the whole request, Allow and Deny. Allow stays off until the whole request was on screen and for a moment after another request took its place, as in the chat. A request with a diff, a question or a risk has Open in place of Allow. Errors that were not read follow.
3. **Working:** chats that run now, one line each.
4. **Unread,** then **Earlier.**

A row opens in place: full text, Open, and for a chat a reply field that sends to that chat. The open row stays where it is until it is closed.

| State | What shows |
| --- | --- |
| Nothing | "You're all caught up" |
| Nothing matches | the sentence and "Show all" |
| The source is gone | no reply field; Open says so |
| The reply cannot be queued | the reason on the status line, the text stays |

There is no loading state: the list is in memory. Narrow window: one column as before, the filters wrap.

### Orchestration run

First: decide what waits; then see what broke; then use the result.

1. **Header:** goal, New run, Cancel run; state, passed of total, cost when something was measured.
2. **Stopped run:** Resume.
3. **Results of this run:** while they are put together, a spinner; then View all changes and Apply, or what is in the way.
4. **Needs you:** budget and commands for the run, then one card per task with everything that waits on it: requests, review, a held result, a conflict.
5. **Problems, Working, Waiting, Done:** one line per task, state once, opens in place.
6. **Checks running, answered requests, messages, run id, evidence.**

How agents run is asked in the start form for that run and kept in Settings, Orchestration for the default, as "Ask me before tool calls" and "Run without asking".

Allow and Approve keep their places to the left of Deny and Reject. The frame rule wants the main action last, but then Approve would stand where Reject was.

| State | What shows |
| --- | --- |
| No run | the sentence, New run, Copy command, Open terminal |
| Planning, starting | the line in the form, Cancel |
| Plan failed | the reason in the form, the goal stays |
| Some tasks failed | Problems with Retry; results of the others can be applied |
| Results conflict | task and files, no Apply |

Narrow window: a task takes two lines, buttons wrap under the text.

### Phone

Nothing changes. A phone shows chats and waiting requests from its own snapshot (`companion_json`, the attention list), not these pages. An answer given on the phone closes the same request on the page.

## 3. Was, is now

### Workspaces

| Was | Is now |
| --- | --- |
| Dashboard: palette, `dashboard.toggle` | same command and id, opens the page; the toggle closes it |
| Board: grid button, `/worktree board`, `/worktree dashboard`, `workspace.openBoard` | same; opens the page with the prompt under the open workspace. The grid button shows from the default sidebar width |
| Cleanup: brush button, palette, Settings | same; opens the page, oldest first |
| Cleanup from several selected sidebar rows | the page with these rows ticked |
| Dashboard search, project button (stepped through projects), Clear | search, a project list, Clear filters |
| Cleanup search, `/` | the same search field; `/` on a row |
| Cleanup filters with counts, Tab stepped through them | the same filters; Tab moves the focus, as everywhere |
| Cleanup sort: oldest, newest | sort list: name, oldest, newest |
| Cleanup Refresh, "Scanned n s ago", "n shown" | toolbar, selection line |
| Select all, tick, Space, `a` for the safe ones | selection line, tick box, Space and `a` on a row |
| Delete n (Enter), question, progress, results | Delete n; the same question and results. Enter on a row opens it |
| Close, × of the dialogs | × of the page, Escape |
| Card: lanes with counts | groups with counts |
| Card: name, branch, project, unread dot, wait, moved, asleep, archived | row |
| Card: number of agents | the agent lines |
| Card: waiting command, Approve, Review | under the row |
| Card: agents, open, Stop, interrupt, "+n more" | under the row |
| Drag to a lane, "Move to", Reset | drag to a group, ⋯ |
| Board: comment, checkpoint status, pull request, checks, age | row |
| Board: `●3 ↑2 ↓1` | "3 uncommitted · 2 unpushed · 1 behind" |
| Board: "current", "main", "detached HEAD" | row |
| Board: agent state column | group and agent lines |
| Board ⋯: Open, Open in, Sleep, Wake, Restore; `s` | ⋯, `s` on a row |
| Board ⋯: Run prompt | ⋯ Write a prompt, then Run prompt or Enter; `r` on a row |
| Board prompt field for the row under the cursor | field under its row |
| Empty dashboard: New workspace | header, and the empty page |

Removed: the last-commit age where the last activity is newer (one age, the newest); "Scanning" in three wordings.

### Inbox

| Was | Is now |
| --- | --- |
| Bell, chip, `/inbox`, toasts, banners | same |
| Seven filters, search | one toolbar line, two when narrow |
| Mark all read, Clear completed | toolbar |
| Needs attention, Unread, Earlier, running chats | same groups, Needs you first |
| Row: open source, read toggle, clear on hover; menu | same |
| Detail card: text, Open | in the row |
| Send | in the row; it now sends to the chat |
| A waiting request: Open only | Allow and Deny, or Open |

Removed:

- Quick replies "Looks good" and "Need more info": they sent nothing. A one-press button that starts a paid turn was never there.
- Status, assignee and "Bot item" in the detail card: the group, the title and the icon say it.
- Paired phones: they are not news. They stay on the Mobile page (rail) and in Settings, Mobile.
- "Select an item to see its details".

### Orchestration run

| Was | Is now |
| --- | --- |
| Palette, Settings, notices; older and newer run | same |
| New run, Cancel run, Resume, Add budget, commands | same places |
| Allow, Deny, Approve, Reject, Accept, Cancel waiting tasks, View changes, Let the agent resolve | on the one card of the task |
| Task row, open card, criteria, files and doubts | the row opens in place |
| Retry | on the row |
| Apply, Undo, View all changes | same place |
| View evidence | with the run id at the end |
| Run id in the summary | at the end |
| Checks running, answered requests, messages | same, after the tasks |
| How agents run, worker and reviewer | Settings, Orchestration, Default agents; for one run in the start form |
| Copy command, Open terminal | empty page |

Removed: "cost not known" (a cost shows when something was measured); the second and third copy of a task in review.

## 4. Positions

Actions that run, send, delete, merge or stop, and what stood there before (1512 x 948):

| Action | Now | On main at that place |
| --- | --- | --- |
| Approve (workspaces) | left, under its row | the same place on the card |
| Delete n | right end of the selection line; only asks | nothing |
| Delete in the question | dialog, right | the same button |
| Run prompt | before Cancel | Run prompt stood before Close too |
| Stop an agent | right end of its line | Stop on the card |
| Allow, Deny (inbox) | right end of the card, Allow first | the empty detail card |
| Send (inbox) | right of the reply field in the row | the empty detail card |
| Allow, Deny, Approve, Reject (run) | right end, same order | the same buttons |
| Apply, Resume, Cancel run | unchanged | the same buttons |

Focus: the workspaces page starts on search, or on the prompt field when the board's command opened it; Enter with an empty field only says so. The other two pages start with no focus, as before.
