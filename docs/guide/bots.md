# Bots

A bot is a named, persistent agent teammate. It has a home folder (its soul and memory), a place to work, optional schedules, and any of three chat connectors so people can talk to it from Telegram, Slack or Discord. Everything runs inside Lumen: there is no hosted relay, and each connector speaks its service's own protocol.

Open **Settings → Bots**. Bots also appear under *Bots* in the sidebar once one exists.

## Create a bot

- **Templates…** opens the template dialog: search, category chips (Coding, Releases & CI, Support & triage, Planning & docs, Ops, Personal), a list and a detail pane with what the bot does first and what it comes with. **Use template…** creates the bot with its soul, skills and schedules (schedules start turned off).
- **Blank bot** creates an empty bot with a starter soul that the bot rewrites in its first chat.

Names are made unique (`New bot`, `New bot 2`…). At most 32 bots exist at once.

## The bot's home

Each bot lives in `<data dir>/bots/<folder>/`:

| File | Purpose |
|---|---|
| `SOUL.md` | Who the bot is. Edit it like any file (**Open soul file**). |
| `MEMORY.md` | Facts, one bullet each with a stable anchor. Added to every run. |
| `memory/history.jsonl` | Every memory change, so any change can be undone. |
| `AGENTS.md`, `CLAUDE.md` | Pointers so an external CLI agent launched in the folder reads the soul and memory. |
| `skills/<name>/SKILL.md` | Skills bundled with the template. |
| `chats/<conversation>.jsonl` | The last turns of each conversation. |

The bot list is `bots.json`; connector tokens are in `secrets.json` (mode `0600`) and never in the bot's files, logs or events.

## The bot's page

- **Agent**: the model (or the app default), the permission mode (Plan reads only, Build edits, Full runs everything) and where it works: its home folder, a project folder, or a git worktree of a repository (`bot/<folder>`, created on first use).
- **Memory**: add, forget and undo facts; **Remove duplicates**.
- **Connectors**: Telegram, Slack and Discord, each with a status line, token fields, allowed chats and allowed people.
- **Schedules**: five-field cron prompts the bot runs by itself; the answer goes to the first allowed chat. New schedules start off; **Run now** runs one immediately.
- **Activity**: the last events (messages, replies, declined senders, errors).

## Connectors

| Service | Protocol | You need |
|---|---|---|
| Telegram | Bot API long polling (`getUpdates`, `sendMessage`) | A bot token from @BotFather |
| Slack | Socket Mode (`apps.connections.open`, events acknowledged by `envelope_id`, `chat.postMessage`) | An app-level token (`xapp-`, scope `connections:write`) and a bot token (`xoxb-`); subscribe to `app_mention` and `message.im` |
| Discord | Gateway (Hello, Identify, heartbeats, Resume, `MESSAGE_CREATE`) and REST | A bot token with the Message Content intent turned on |

Who may ask: a message is answered only when its chat is in **Allowed chats** or its sender is in **Allowed people**. Anyone else gets one notice per hour and shows up as an access request on the bot's page with an **Allow** button. In groups the bot answers only when mentioned or replied to (Telegram `/command@bot` counts). Each sender may send 6 messages a minute by default.

Commands in every chat: `/status`, `/stop` (cancels the run and clears the queue), `/reset` (forget this conversation), `/help`. Follow-ups sent while the bot works wait in a queue of three.

Long answers stream back in paragraph-sized blocks and are cut to each service's limit (Telegram 4096, Slack 3900, Discord 2000 characters).

## Settings

- **Enable bots**: off stops every connector and schedule and hides the bots; files, memory and chats are kept.
- **Ask before switching a bot's agent**, **Queue follow-ups while a bot works** and **Delete finished bot workspaces** are stored in `bots/prefs.json`.

Bots run while Lumen is open.

## Not included

Group rooms, the items board, avatars beyond a coloured tile, sharing by link, Lark, iMessage, Google, Composio apps and webhook ingress are not part of this release. Package import ("From a link") only shows how to copy a package folder.
