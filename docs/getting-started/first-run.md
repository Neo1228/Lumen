# First run and onboarding

On first launch Lumen prepares its data directory and opens a four-step onboarding flow. Completion is recorded in `onboarding.json` inside the data directory.

![Onboarding](../screenshots/lumen-onboarding.png)

## Onboarding steps

| Step | Contents |
| --- | --- |
| Welcome | Introduction and workspace tour; the interface language follows Settings → General → Language |
| Provider | Selected provider and model, plus readiness check |
| Approval | Tool approval policy: `ask`, `auto`, or `deny` |
| Folder | Workspace folder selection |

The progress bars above the card are buttons: pick any bar to jump straight to that step, and **Back** returns to the previous one. The primary action shows an `↵` key hint because `Enter` advances from any step (and opens the folder on the last step). Reopen onboarding later from the command palette (`Cmd/Ctrl+K`) with **Show onboarding**. After setup, the five-step product tour (`Show product tour`, or the **Open tour** button under **Settings → General → Show tour again**) introduces workspaces, agents, approvals, the terminal and the browser. Finishing or skipping the tour writes `tour_seen` in `preferences.json`; **Show tour again** clears it and replays the tour.

## Provider readiness

The Provider step checks these environment variables in order:

1. `OPENGATEWAY_API_KEY`
2. `OPENGATEWAY_API_KEYS`
3. `OPENAI_API_KEY`
4. `ANTHROPIC_API_KEY`
5. `GEMINI_API_KEY`

The shortest setup exports one OpenGateway key.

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

Without a key, the step reports that the provider is not ready. You can still finish onboarding and change providers later in Settings or with `/provider` and `/model`. The two built-in fallback models stay available when `models.yml` and the provider configuration define no models. For discovery order and variables, see [Environment variables](../reference/environment.md) and [File formats](../reference/file-formats.md).

## Approval policy

| Policy | Behavior |
| --- | --- |
| `ask` (default) | Build-mode mutating tools (`write_file`, `replace_in_file`, `run_command`) wait for a decision in an approval card |
| `auto` | Mutating tools run without asking |
| `deny` | Mutating tool calls are refused |

Harness mode and approval policy are separate settings.

| Mode | Scope |
| --- | --- |
| Plan | Read and search tools only |
| Build | Workspace tools; mutating tools follow the approval policy |
| Full | Unrestricted tools |

Switch modes with `Tab` or `/mode <plan|build|full>`. Switch approval policy with `/approvals <auto|ask|deny>`.

## Select a workspace

The Folder step sets the session working directory (`cwd`). Change it later with `/workspace <path>` (alias `/cd`), the Jump palette (`Cmd/Ctrl+J`), or the recent workspaces list.

## Send the first prompt

1. Type a request in the composer.
2. Send it with `Enter` or `Cmd/Ctrl+Enter`.
3. When a tool call requests approval, choose **Deny** or **Approve** in the approval card.
4. Stop the turn with `Cmd/Ctrl+.` or `/stop`.

## Next steps

- [Agent chat](../guide/agent-chat.md)
- [Configuration and data directories](configuration.md)
- [Settings keys](../reference/settings.md)
- [Documentation index](../README.md)
