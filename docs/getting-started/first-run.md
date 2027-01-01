# First run and onboarding

On first launch Lumen prepares its data directory and opens a three-step onboarding flow. Completion is recorded in `onboarding.json` inside the data directory. Language and theme follow the operating system.

## Onboarding steps

| Step | Contents |
| --- | --- |
| Provider | Claude Code, Codex CLI and providers found on this machine, to pick from |
| Folder | Project folder selection |
| Permission | What agents may do without asking: **Ask first**, **Plan only** or **Edit freely** |

The optional choices (language and theme, chat or terminal, GitHub and Linear, notifications and integrations) are steps of the **Getting started** checklist in the sidebar. These are the only two onboarding surfaces: there is no product tour.

Every row of the Provider step that cannot take a message has a button for what it needs: **Install** shows the CLI's install command and runs it in a terminal once you confirm, **Sign in** runs the CLI's own login command in a terminal, and **Add key** opens Settings → AI Accounts with the key field focused. While the terminal or the form is in front the card steps aside; **Back to setup** returns to it and looks again. The same buttons appear on unusable rows of the model picker.

The progress bars above the card are buttons: pick any bar to jump straight to that step, and **Back** returns to the previous one. The primary action shows an `↵` key hint because `Enter` advances from any step (and opens the folder on the folder step). Reopen onboarding later from the command palette (`Cmd/Ctrl+K`) with **Show onboarding**.

## Connect a provider

An app started from the Dock, Finder or a Linux launcher does not get your shell's environment. Lumen asks your login shell for it once at startup, so CLIs on your `PATH` (and `gh`, `glab`, `node`) are found and exported provider keys are used, as in a terminal. The window opens without waiting for the answer: agents, terminals and other programs Lumen starts wait for it, and the provider list is read again when it arrives. A shell that has not answered after 10 seconds (two tries of 5 seconds) is given up on, and the status bar says so; check its startup files (`.zprofile`, `.zshrc`, `.bash_profile`) for a command that waits.

No model is preset. Lumen lists the Claude Code and Codex CLIs on `PATH` (and whether each is signed in), providers with an API key, and a running Ollama server. A saved choice is kept; without one, the first usable entry is used (Claude Code, then Codex, then the rest). With nothing connected, the composer and the model picker offer **Connect a provider**.

To use an API key, save it in **Settings → AI Accounts** (pick the provider: OpenGateway, OpenAI-compatible, Anthropic, Gemini, or an Ollama server address), or export it, for example for OpenGateway:

```sh
export OPENGATEWAY_API_KEY="..."
lumen
```

You can also use a JSON provider configuration.

```json
{
  "opengateway": {
    "base_url": "https://apis.opengateway.ai/v1",
    "api_keys": ["key-one", "key-two"],
    "models": [
      { "id": "deepseek/deepseek-v4.1-flash-eco", "name": "DeepSeek V4.1 Flash Eco" },
      { "id": "amazon/ergo-1.0-ultrafast", "name": "Amazon Ergo 1.0 Ultrafast" }
    ]
  }
}
```

```sh
export LUMEN_PROVIDER_CONFIG="$HOME/.config/lumen/provider.json"
```

With nothing connected, the step says so. You can still finish onboarding and change providers later in Settings or with `/provider` and `/model`. The two built-in fallback models stay available when `models.yml` and the provider configuration define no models. For discovery order and variables, see [Environment variables](../reference/environment.md) and [File formats](../reference/file-formats.md).

## Permission

One setting says what agents may do without asking.

| Value | What happens |
| --- | --- |
| **Plan only** (`plan`) | Reads and makes a plan. Nothing changes unless you allow it. An ACP agent without a plan mode is not held to this: it runs what it does not ask about |
| **Ask first** (`ask`, default) | Asks before edits and commands |
| **Edit freely** (`edit`) | Edits project files without asking. Commands, deletions and secret files still ask |
| **Run without asking** (`auto`) | Edits and commands run without asking. Rules, secrets and leaving the sandbox still ask |
| **Full access** (`full`) | Edits and commands run without asking, also outside the project. Rules, secrets and leaving the sandbox still ask, and so does an ACP agent without such a mode |

Change it with the control beside the message box, `/permission <plan|ask|edit|auto|full>`, **Settings → Agents → Permission**, or `Tab`, which steps through the first three values only. 

Earlier releases had two settings, a mode and an approval policy. A stored pair becomes the one value that allows no more than the pair did. A pair that refused everything ("Block"), in Plan mode too, becomes **Refuse without asking** (`/permission refuse` in Plan mode, `/permission block` outside it), which is shown only while it is in force. `/mode` and `/approvals <auto|ask|deny>` still work and say what replaces them.

## Select a workspace

The Folder step sets the session working directory (`cwd`) and adds the folder as a project, with or without git. Starting Lumen inside a folder (other than your home directory or a file-system root, or a subfolder of a repository) lists that folder as a project; removing it keeps it removed. On a home screen without projects, **Open “name” as project** does the same for the launch folder. Change it later with `/workspace <path>` (alias `/cd`), the Jump palette (`Cmd/Ctrl+J`), or the recent workspaces list.

## Send the first prompt

1. Type a request in the composer.
2. Send it with `Enter` or `Cmd/Ctrl+Enter`.
3. When a tool call requests approval, choose **Deny** or **Allow** in the approval card.
4. Stop the turn with `Cmd/Ctrl+.` or `/stop`.

## Next steps

- [Agent chat](../guide/agent-chat.md)
- [Configuration and data directories](configuration.md)
- [Settings keys](../reference/settings.md)
- [Documentation index](../README.md)
