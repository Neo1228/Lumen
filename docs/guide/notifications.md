# Notifications and inbox

Lumen reports agent and job activity in two places: transient toast cards inside the window and a durable inbox list in the sidebar. Native desktop banners are an additional layer for when the window is not focused.

## In-app toasts

Toasts appear in the bottom-right corner, above the status bar and below any open dialog, for five events:

| Event | Kind | Behavior |
| --- | --- | --- |
| A turn finishes | `turn` | Fades after 8 seconds |
| A subagent finishes | `agent` | Fades after 8 seconds |
| A background job finishes | `job` | Fades after 8 seconds |
| An approval is needed | `approval` | Stays until dismissed or decided |
| A turn or tool reports an error | `error` | Stays until dismissed |
| The test notification button | `test` | Fades after 5 seconds |

- At most 6 cards stay in the stack; the oldest auto-dismissing card is dropped first.
- Repeated `turn`, `agent` and `job` completions from the same session collapse into one card with a count.
- Each card can carry **Open** (switch to the source session), **Approve** (when it mirrors a pending tool call) and a dismiss button.
- Hovering a card or one of its actions pauses its auto-dismiss countdown; leaving the card resumes it with the time that was left.
- Dragging a card sideways past 72 px dismisses it, the same as the close button.
- Toasts update even when desktop banners are off, muted, or blocked by do-not-disturb or quiet hours.

## Phones and clicks

Paired phones that turned notifications on receive the same notices through [Web Push](remote-companion.md#companion-pwa-lumen-companion). The desktop switches apply, except that being in front does not drop a phone notice: an approval goes at once, and anything else goes once the window has had no input for a minute. Input in Lumen before then means you saw it, and nothing is sent. Tapping a phone notification opens its session.

On macOS, clicking a banner brings Lumen forward and opens what the notice is about. **Settings → Notifications** can also show the number of unread workspaces on the Dock icon.

## Notification setup card

Pick **Notification setup** in the command palette for a single card over the workspace that shows the current notification state: on with the platform backend and permission note, off, unsupported, or paused by a block such as do-not-disturb. **Turn on** / **Turn off** flips the master switch, **Send test** runs the same path as a real completion (inbox entry, toast and, when allowed, a desktop banner), and **Open settings** closes the card on the Notifications pane. `Esc` closes it.

## Inbox

The inbox keeps up to 50 entries with read state and the source session id. Open it with the header **Inbox** button or `/inbox`.

- Filters: `All`, `Unread`, `Turns`, `Agents`, `Approvals`, `Jobs`, `Errors`. Use the filter chips or `/inbox filter <all|unread|turn|agent|approval|job|error>`.
- Row actions mark an entry read/unread and open its source session; **Clear read** removes read entries and the clear action empties the inbox.
- `/inbox <n>` opens entry `n` (1-based); `/inbox unread <n>` toggles its unread flag.
- Finished turns and agents mark an inactive session unread. The Inbox button shows the unread count. With **Settings → Notifications** set to show it, the number of unread workspaces also appears on the macOS Dock icon, or on Linux docks that support launcher badges. Windows has no taskbar badge.
- Other commands: `/inbox read`, `/inbox unread <n>`, `/inbox clear`, `/inbox clear read`.

## Native desktop banners

When the Lumen window is unfocused, delivery goes through a native backend off the UI thread:

| Platform | Backend |
| --- | --- |
| macOS | `osascript` notification |
| Linux | `notify-send` |
| Windows | PowerShell toast |

Per-event switches cover finished turns, finished agent tasks, approvals, errors, background jobs and the terminal bell. Agent tasks have their own sound (**Agent task sound**); everything else uses **Notification sound**. On macOS the selected sound is passed to the notification itself from the system sound name list (Glass, Ping, Pop, Submarine, Tink, Basso, Blow, Bottle, Frog, Funk, Hero, Morse, Purr, Sosumi or None); other backends use their own default or stay silent. Repeated identical banners within 5 seconds and bursts over 5 banners per minute are held back with a `cooldown` reason.

Banners are suppressed, in this order, when:

1. Desktop notifications are off globally (`/notify off`).
2. The event kind is turned off.
3. The workspace is muted (`/notify mute [path]`).
4. Do not disturb is on (`/notify dnd on`).
5. Local quiet hours are active (`/notify quiet on`).
6. Lumen is in the foreground.
7. No native notification tool exists on this system.
8. The same banner was shown in the last 5 seconds, or 5 banners went out in the last minute (`cooldown`).

The inbox and toasts still record every event regardless of these blocks.

## Do not disturb, quiet hours and workspace mute

```text
/notify on | off                    master switch for desktop banners
/notify dnd [on | off]              manual do-not-disturb
/notify quiet [on | off | HH:MM-HH:MM]
/notify mute [path]                 mute the active workspace, or the given path
/notify unmute [path]               undo a workspace mute
```

- Quiet hours default to 22:00 to 07:00 in local time and wrap across midnight; `start == end` disables the window. The local UTC offset is captured at launch.
- Quiet hours windows accept `HH:MM` or bare hours (`22-7`). Invalid input is rejected with a status message.
- The muted workspace list persists in `sessions.json` as `muted_workspaces` and appears in **Settings → Repository → Mute this workspace** and **Settings → Notifications → Muted workspaces**.

## Settings

**Settings → Notifications** contains:

- **Enable notifications**, the master switch.
- Per-event switches **Turn complete**, **Agent task complete**, **Agent needs input**, **Errors**, **Background jobs** and **Terminal bell**.
- **Notification sounds** switch with **Notification sound** and **Agent task sound** pickers, on systems with a sound player.
- **Do not disturb** toggle and **Quiet hours** toggle with start and end fields.
- **Send a test notification** (shows a 5-second card and exercises banner delivery off the UI thread).
- A delivery status card showing the platform backend, tool availability, sound support, desktop readiness, the current blocked reason (if any), the quiet window, muted-workspace state and the last delivery decision.

## Persistence

| Store | Keys |
| --- | --- |
| `sessions.json` | `notify` (master switch), `muted_workspaces`, `inbox` entries |
| `preferences.json` | `notify_turn`, `notify_agent`, `notify_approval`, `notify_error`, `notify_job`, `notify_sound`, `sound_turn`, `sound_agent`, `dnd`, `quiet_hours`, `quiet_start`, `quiet_end` |

See [Settings keys and panes](../reference/settings.md) for defaults and ranges.

## Related pages

- [Sessions and history](sessions.md)
- [Settings](settings.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Documentation index](../README.md)
