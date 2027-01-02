# Tutorial: your first agent task

In this tutorial you give an agent a small task, approve the change it asks to make, add a second change and undo it. It takes about ten minutes and happens in a new, empty folder, so nothing of yours is at risk.

## Before you start

- You have [built and started Lumen](../getting-started/install.md).
- You have a signed-in Claude Code or Codex CLI, an API key from a model provider, or a running Ollama server.

## 1. Make a practice folder

In a terminal, run:

```sh
mkdir ~/lumen-tutorial
```

## 2. Start Lumen

Start Lumen. On the first start the **Welcome to Lumen** card appears, with three steps.

1. **Connect a provider.** Pick your CLI or API-key provider. If its row has a button such as **Install**, **Sign in** or **Add key**, press it and finish that first. Then press **Next**.
2. **Open a folder.** Type `~/lumen-tutorial` in **Folder path**, then press **Open folder**.
3. **When should an agent ask you?** Keep **Ask first** and press **Finish**.

If you have used Lumen before, there is no welcome card. Type `/workspace ~/lumen-tutorial` in the message box and press `Enter`, then type `/permission ask` and press `Enter`.

<!-- picture: welcome card, scene onboarding -->

## 3. Give the agent a task

Click the message box. It reads *Ask anything, @ to mention files, / for commands*. Type this and press `Enter`:

```text
Create a file named todo.md with three short tasks for tidying a desk.
```

The agent starts to work. Before it writes the file, it stops and shows a card that asks for permission, with the lines it wants to add. Nothing has been written yet.

<!-- picture: permission card, scene approval-diff -->

1. Read the lines.
2. Press **Allow**. To refuse, you would press **Deny**.

If Lumen or your agent first asks whether you trust the folder, say yes: it is the empty folder you just made.

## 4. See what changed

When the reply is finished, a card under it reads **1 changed file** and names `todo.md`. Press the arrow at the end of that row to unfold the lines that changed.

<!-- picture: changed-files card, scene chat turn diff -->

## 5. Make a second change

Type this and press `Enter`:

```text
Add a fourth task to todo.md: water the plant.
```

Press **Allow** on the permission card. A second **1 changed file** card appears under the new reply, and `todo.md` now has four tasks.

## 6. Undo it

On the card under the **second** reply, press **Undo changes**. This puts your files back to how they were before that reply.

The card lists what each file gets and asks **Undo this turn's changes?** Press **Confirm undo**.

Press `todo.md` on the card to open it. It has three tasks: the fourth is gone. The conversation is still there, so you can ask again.

## What you did

You gave an agent a task, decided on each change before it happened, reviewed it and took one back.

## Where to go next

- [Agent chat](agent-chat.md): permissions, the command sandbox, approvals, plans and undo.
- [Workspaces and worktrees](workspaces-worktrees.md): `/worktree new <name>` gives a task its own copy of a Git project.
- [First run and onboarding](../getting-started/first-run.md): every choice on the welcome card.
- [Sessions and history](sessions.md): `/undo` and `/rewind`, which also take back the messages.
- [Git and source control](git-source-control.md): commit the changes you keep.
