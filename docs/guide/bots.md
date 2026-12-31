# Bots

A bot is a named, persistent agent teammate. It has a home folder (its soul and memory), a place to work, optional schedules, and any of the chat connectors so people can talk to it from Telegram, Slack, Discord, Lark, Feishu or iMessage. Everything runs inside Lumen: there is no hosted relay, and each connector speaks its service's own protocol.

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
| `items.json` | The bot's items board: each item's title, note, status and timestamps. |
| `mcp.json` | Optional MCP servers of this bot; selected by name on the bot's page. |
| `reports/look-around-<time>.md` | Reports written by look-around runs. |
| `avatar.png` (or `.jpg`, `.gif`, `.webp`) | Uploaded avatar, shown in the bot list, settings navigation and sidebar. |
| `tool-oauth.json` | Tool OAuth sign-ins for the bot's MCP servers (mode `0600`), when tool OAuth is used. |

The bot list is `bots.json`; connector tokens and webhook secrets are in the system's credential store, or in the data folder's `secrets.json` (mode `0600`) when there is none, and never in the bot's files, logs or events.

## The bot's page

- **Home chat**: **Open chat** (or **Continue chat**) on the bot's overview binds one Lumen chat session to the bot. The session opens in the chat view and runs with the bot's soul, instructions, memory, folder and tools; opening the bot's home chat again continues the same session.
- **Agent**: the model (or the app default), the permission mode (Plan reads only, Build edits, Full runs everything) and where it works: its home folder, a project folder, or a git worktree of a repository (`bot/<folder>`, created on first use).
- **Memory**: add, forget and undo facts; **Remove duplicates**; **Tidy with model** asks the bot's model to merge and deduplicate facts and saves the result as one undoable snapshot (Undo restores the previous file).
- **Items**: the bot's work board. **Add an item** creates an Open item; pressing the status button moves it to the next status (`Open`, `In progress`, `Waiting`, `Done`, `Dropped`); **Remove** deletes it. Items are stored in `items.json` and marked stale after the bot's `stale_after_days`.
- **Look around**: a scheduled proactive scan (`0 9 * * 1-5` by default) with its own prompt. **Look now** runs one immediately. The answer is saved as `reports/look-around-<time>.md`, logged in the home chat and announced on the bot's first allowed chat; reports are listed on the page and open in the editor.
- **Avatar**: type the path of a PNG, JPEG, GIF or WebP image up to 2 MB and press **Set avatar**; **Remove avatar** returns to the letter tile generated from the bot's name.
- **Notifications**: a mute switch plus **Needs permission**, **Task complete** and **Couldn't finish** per-bot switches. New access requests, failed events and finished schedule/item runs notify the desktop when the bot and the matching switch are on.
- **Connectors**: Telegram, Slack, Discord, Lark, Feishu and iMessage, each with a status line, token fields, allowed chats and allowed people. For Slack, paste a configuration token (`xoxe-`) and press **Create Slack app**: Lumen builds the app manifest (Socket Mode, bot scopes and events) and calls `apps.manifest.create`; open the install link, then paste the bot token (`xoxb-`) and app token (`xapp-`). For Telegram, the bot's one-time pairing code (`pair NNNNNN`) is shown on the form; the first person to send it in a private chat is added to **Allowed people**. Telegram photos, documents, voice, audio and video are downloaded (up to 20 MB) into `bots/state/media/<bot>` and their local paths are passed to the bot with the caption.
- **Messages sent while Lumen was away**: Telegram, Lark and Feishu resume from a saved position. Discord replays a short disconnect itself; after a restart or a longer one, Lumen reads each channel it has seen before and handles what was posted since, oldest first. It reads the newest messages, at most 500 per channel and nothing older than 24 hours; when earlier ones are left out, the home chat says so. A channel it cannot list is tried again after the next full reconnect or restart. This needs the **Read Message History** permission. A channel or direct chat the bot has never received a message from is not read.
- **Group rooms**: chats where the bot answers with other bots. A room records a name, the service and chat id, its member bots and the mention rule. Members automatically get the room's chat allowed on that service and answer only messages that mention them or reply to them. Rooms live in `bots/rooms.json`.
- **Tools and MCP servers**: a tool allow-list (comma-separated names, added to the system prompt; empty uses the agent's own choice) and a server selection from the bot's `mcp.json` plus the workspace files (comma-separated names; empty uses every configured server). The selected servers are passed to the provider for every run.
- **Pull request watch**: polls `owner/name` repositories against a GitHub-compatible API (default `https://api.github.com`, token saved apart from the bot's files) every five minutes and runs the bot when a pull request opens, changes, merges or closes. Only changes since the previous poll trigger a run; the bot reports back in its home chat and announces the change.
- **Webhooks**: signed deliveries from GitHub (`X-Hub-Signature-256`, HMAC-SHA256 over the raw body), Linear (`Linear-Signature`) or any other service (`Authorization: Bearer <secret>`, or `X-Hub-Signature-256`) are accepted by the companion server at `POST /api/bots/webhooks/<bot>/<hook>`, verified against the secret stored for that hook, and queued in `bots/webhook-inbox.jsonl`. The app drains the inbox and starts the bot with the event payload. Each event runs at most once: if Lumen stops while the bot is working on it, the next start does not run it again. **Activity** and the home chat list it as interrupted, so check what the bot already did. There is no button to run it again, and a redelivery with the same delivery id is ignored; to repeat the work, ask the bot in its home chat. An event Lumen had not started yet still runs. **Add a webhook** stores the signing secret shown in the field and creates the hook; **Remove** deletes both. Each hook shows its full address with **Copy**. That address is not on the public internet: for a service that sends from there, run `tailscale funnel --bg <port>` and use the https address it prints with the same path. Funnel is public; Lumen answers only signed webhook addresses over it.
- **Schedules**: five-field cron prompts the bot runs by itself; the answer goes to the first allowed chat. New schedules start off; **Run now** runs one immediately.
- **Activity**: the last events (messages, replies, declined senders, errors, look-around runs, pull request events, webhooks, cleanups, memory tidies).

## What a bot's turns leave behind

Every run of a bot is recorded like a chat turn: the [evidence ledger](evidence-and-costs.md) of
the conversation, `<data dir>/evidence/bot-<folder>-<conversation>.jsonl`, holds the prompt, tool
calls, approvals, changed files and spend. For an agent CLI, a file that changed during the turn
without the agent reporting it is marked `during_turn`, because another program may have written it.

When a run changes files, what they held before is kept under
`<data dir>/restore/bot-<folder>-<conversation>/` (the newest 20 runs). There is no screen or chat
command to restore from it yet; the copies are plain files with a `manifest.json` naming them.
They hold the bytes of your files, so only your account can read them, and they are never sent to
a phone or another computer. They are removed after 30 days, when all restore copies together pass
512 MiB (oldest first), on `/reset` of the conversation and when the bot is removed.

In a project or worktree, set `"project_instructions": true` on the bot in `bots/bots.json` (with
Lumen closed) to also send what a chat there sends: the approved instructions files (`LUMEN.md`,
`AGENTS.md`, `CLAUDE.md`) and the skills index. It is off by default, so existing bots' prompts do
not change.

## Connectors

| Service | Protocol | You need |
|---|---|---|
| Telegram | Bot API long polling (`getUpdates`, `sendMessage`, `getFile` for media) | A bot token from @BotFather |
| Slack | Socket Mode (`apps.connections.open`, events acknowledged by `envelope_id`, `chat.postMessage`) | A configuration token (`xoxe-`) to create the app from the generated manifest, or an existing app's app-level token (`xapp-`, scope `connections:write`) and bot token (`xoxb-`); subscribe to `app_mention`, `message.im` and, so that a plain yes or no can answer an approval question in a channel, `message.channels` and `message.groups` |
| Discord | Gateway (Hello, Identify, heartbeats, Resume, `MESSAGE_CREATE`) and REST | A bot token with the Message Content intent turned on |

Who may ask: a message is answered only when its chat is in **Allowed chats** or its sender is in **Allowed people**. Anyone else gets one notice per hour and shows up as an access request on the bot's page with **Deny** and **Allow** buttons. In groups the bot answers only when mentioned or replied to (Telegram `/command@bot` counts). Each sender may send 6 messages a minute by default.

Commands in every chat: `/status`, `/stop` (cancels the run and clears the queue), `/reset` (forget this conversation), `/help`. Follow-ups sent while the bot works wait in a queue of three.

A message is confirmed to Telegram, Slack, Lark or Feishu (and the iMessage position is saved) only after the bot has taken it, so a bot that stops at that moment gets it again. Messages waiting in the queue are stored in `bots/state/queue-<bot>.json` and run after a restart, unless they are more than 24 hours old or their sender is no longer allowed. A run that had already started when the bot stopped is not repeated. Discord does not send messages again after a restart, so one that arrives while the bot is stopping can be lost.

Long answers stream back in paragraph-sized blocks and are cut to each service's limit (Telegram 4096, Slack 3900, Discord 2000 characters).

Deleted finished bot workspaces: while **Delete finished bot workspaces** is on, a sweep runs every ten minutes. A bot worktree is removed when it has no uncommitted changes and either its branch is merged into the base branch or its last commit is more than seven days old; unmerged branches are kept and dirty worktrees are never touched. The sweep is reported in Activity.

## Templates

Templates come with original skills. Skills and the two preview chat lines are translated in the Korean interface, and a Korean template bot gets Korean skill files. **Inbox digest** and **Meeting prep** read exported `.eml` and `.ics` files from `mail/` and `calendar/` in the bot's home folder or workspace; they say plainly that no mail or calendar server is connected because an IMAP/CalDAV or Google connector is not built yet.

## Settings

- **Enable bots**: off stops every connector and schedule and hides the bots; files, memory and chats are kept.
- **Delete finished bot workspaces** is stored in `bots/prefs.json`. Messages that arrive while a bot works always wait their turn (up to three per conversation).

Bots run while Lumen is open.

## Hand a workspace to a bot

Right-click a workspace in the sidebar and pick a bot under **Hand to bot…**. The bot's working folder becomes that workspace, and it asks in its home chat what to do there. With no bot yet, the item opens the Bots pane.

## More than one window

Only one Lumen process per data folder runs bot connectors, bot schedules and automations, normally the window that was opened first. When it quits, another takes over.

- Live connector status, access requests (with **Deny** and **Allow**) and the Activity of incoming messages appear in the window that runs the bots. In the other windows a configured connector reads **Running in another Lumen window**.
- **Run now** and **Look now** pressed in another window run the prompt in that window. The answer is logged in the bot's home chat, but it is not sent to the chat services, because that window has no connection to them. **Run now** on an automation also runs in the window where you press it.

## Not included

These are not built and why:

- **iMessage** (macOS only): reads the owner's own "message yourself" thread from the Messages database (`~/Library/Messages/chat.db`, opened read-only, Full Disk Access) and sends through `osascript` (Automation permission). Put your own address (phone with country code, or email) under **Allowed people**; only a conversation whose single participant is that address is read, history from before the bot started is skipped, and the bot's own replies are recognised and not answered again. Verified only against a fake `chat.db` and a fake `osascript`; the real Messages app was not run.
- **Lark and Feishu**: the event-subscription long connection (`POST /callback/ws/endpoint`, protobuf `pbbp2` frames with ping/pong, fragment reassembly and acknowledgements) and the IM REST API (tenant access token with refresh, reply and send). Enter the app id and app secret; set the API base for self-hosted regions. Group messages are answered only when the bot is mentioned. Verified against a fake service speaking the same frames; no real Lark tenant was used. Webhook mode (encrypted envelope) is not built.
- **Google and Composio**: OAuth apps and hosted connectors; not hosted by Lumen. Mail and calendar templates work on exported files instead.
- **Sharing by link and mobile bot control**: later work. Package import ("From a link") only shows how to copy a package folder.
- **Tool OAuth**: the MCP authorization flow (RFC 9728 protected-resource metadata, RFC 8414/OIDC authorization-server metadata, RFC 7591 dynamic client registration, PKCE authorization code and refresh with rotated refresh tokens, stored in `tool-oauth.json`) lives in `lumen-bots::tool_oauth` and is tested against a local stub HTTP server. The bot's MCP launch still does not perform the browser sign-in or inject the resulting bearer token into MCP requests, and no settings screen drives it yet.
- **Telegram / Slack / avatar verification**: tested against local fakes only; no real Telegram bot, Slack workspace or avatar image was exercised in the app.

See also: [Deep links and sharing](deep-links-and-sharing.md).
