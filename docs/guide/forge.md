# Forge integrations

Lumen connects to GitHub through `gh`, GitLab through `glab`, Linear through GraphQL, and Jira through REST. Requests run locally with credentials from the process environment; nothing is sent to a hosted broker.

## GitHub and GitLab

Detect the repository remote and use `/forge` (alias `/gh`).

```text
/forge status                  detected forge, project, CLI availability
/forge prs                     list pull or merge requests
/forge pr-view [number]        open a pull request page
/forge checks [number]         open checks for a pull request
/forge issues [query]          list issues
/forge create-pr <title>       create a pull request
/forge create-issue <title>    create an issue
/forge comment <number> <text> post a comment
/forge review approve|request-changes|comment [text]
/forge merge [number]          merge a pull request
/forge tasks                   open the Tasks page
```

- GitHub requires `gh` on `PATH` and an authenticated `gh` session.
- GitLab requires `glab` on `PATH` and an authenticated `glab` session.
- Forge commands are bounded: CLI calls time out after 20 seconds and capture at most 512 KiB per stream. Availability probes time out after 5 seconds.
- Pull request pages show summary, description, author, comments, and checks. The Tasks page aggregates pull requests and issues with source, state, and kind filters.

## Hand work back to the agent

- A failed check has **Fix with agent** (on the Checks panel, the check log and the pull request page); the end of the log goes with it.
- A review thread has **Fix with agent**, and **Send all unresolved to agent** sends every open thread.
- When the pull request's branch is checked out in another worktree, Lumen switches to it first, so that workspace's agent gets the message.

The message goes to the agent CLI running in a terminal tab of the workspace when it is newer than the chat conversation, otherwise to the chat (queued behind a running turn).

## Custom domains

GitHub Enterprise and self-managed GitLab work on any domain. Lumen takes the family from a connected account with that host, `GH_HOST` or `GITLAB_HOST`, or a `gh` / `glab` session signed in to it (`gh auth login --hostname git.corp.test`). SSH config aliases are resolved with `ssh -G`.

## Linear and Jira

```text
/linear status | search | create
/jira   status | search | create
```

| Integration | Required environment |
| --- | --- |
| Linear | `LINEAR_API_KEY`, or a connected account |
| Jira | `JIRA_BASE_URL`, `JIRA_EMAIL`, and `JIRA_API_TOKEN` or `JIRA_TOKEN`, or a connected account |

Opening a Linear or Jira row on the Tasks page shows the issue inside Lumen with its description, comments and status moves. **Send to agent** passes it to the workspace's agent; **Start workspace** creates a worktree with the issue as its prompt and keeps the link.

Jira and Linear credentials come from the environment or from an account saved under Settings > Integrations, and are never logged. A non-loopback `http://` Jira base URL is refused unless `LUMEN_ALLOW_INSECURE_HTTP=1`. Linear uses `https://api.linear.app/graphql`.

## Connecting providers (Settings > Integrations)

Settings > Integrations lists **Review providers** (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea) and **Task providers** (Linear, Jira). Each row shows a status chip (Not installed, Not configured, Optional setup, Not connected, Connected, Token rejected, Can't reach host) and opens a setup form. **Save and test** checks the token against the host first and stores it only when the host does not reject it. A successful test shows the signed-in user, the token's scopes (GitHub, GitLab and Bitbucket report them), the rate-limit line (`4966/5000 left (core), resets in 12 min`) and, for Azure DevOps and Jira, the API version that answered.

| Provider | Ways to connect |
| --- | --- |
| GitHub | The signed-in `gh` CLI (no setup), **Use gh token** (copies `gh auth token` into the secret store), a personal access token, or **Sign in with device code** with your own OAuth app's client id (`POST /login/device/code`, then polling `/login/oauth/access_token`, honouring `authorization_pending`, `slow_down` and `expired_token`). A GitHub Enterprise URL is optional. |
| GitLab | The `glab` CLI, a personal access token, or device sign-in (GitLab 17.2 and later). Self-managed hosts use the URL field. |
| Bitbucket | Workspace plus an API token or app password (with the account email or username), or a bearer access token. |
| Azure DevOps | Organization, project and a personal access token. The REST `api-version` is negotiated per host (7.1, then 6.1, then 5.1, with a `-preview` retry) and remembered. |
| Gitea / Forgejo | Server URL and an access token. A remote on that host is then treated as Gitea. |
| Linear | An API key, or **Sign in with Linear** (authorization code with PKCE on a one-shot `127.0.0.1` listener) when you supply an OAuth client id. |
| Jira | Site URL, account email and API token (Cloud), or a personal access token with no email (Server and Data Center). |

Several accounts per provider are allowed: **Add another** starts a new form, **Use** switches the account requests go through, **Disconnect** removes the selected account and its token. Tokens are sent only to their own host, over `https://` (or loopback); a plain `http://` host is refused unless `LUMEN_ALLOW_INSECURE_HTTP=1`.

Bitbucket, Gitea and Azure DevOps remotes work like GitHub and GitLab for the pull request badge, `/forge pr`, `/forge checks` and `/forge pr create`: branch to pull request lookup, a checks summary (`3 passed, 1 failed, 2 pending`; a status page that could not be read counts as pending, never green), and pull request creation against the repository's default branch. They also support conversation comments (`/forge comment` and the PR page), issue list/view/comment/create (`/forge issues`, `/forge create-issue`, and the issue page), pull request merge (`/forge merge` with the host's merge strategy; Bitbucket uses `merge_commit`, `squash` or `rebase_merge`, Gitea passes `Do`, Azure DevOps completes with `mergeStrategy`), and review verdicts (`/forge review`; Azure DevOps uses reviewer votes, Gitea review events). Azure DevOps reads and writes issues as work items through WIQL and JSON Patch. All of these were tested against local fake HTTP servers speaking the documented endpoints; no real Bitbucket, Gitea or Azure DevOps account was used.

Jira descriptions and comments are read from Atlassian Document Format and shown as Markdown (headings, lists, task lists, code, quotes, panels, tables, mentions, links); text you write is converted back to ADF. Linear issues carry priority, estimate, due date, project, cycle, parent, labels and comments, and can be updated (state, assignee, priority, labels, project, due date, estimate) and commented on.

## Tasks page

`/tasks [refresh]` opens or refreshes the Tasks page. The page is a table under a header band (title, source switch, refresh) and tabs (**All**, **PRs**, **Issues**) with the state filter on the right; columns are ID, title with labels, assignee, state and source. The page lists pull requests and issues from the detected forge with filter controls and click-through to pull request detail. Issue rows report their identifier, title, and URL. Each row shows a state-coloured icon (green open, blue merged, red closed), a bordered kind badge and the full title on hover. The pull request page shows the title, a state badge, wrapped meta text, and checks with a status icon and a plain label (Passed, Failed, Running, Queued, Cancelled, Skipped); the Checks panel uses the same labels.

## Bitbucket, Gitea and Azure DevOps actions

The pull request dialog creates the request through the host's REST API and honours **Draft**. Gitea also takes reviewers; Bitbucket and Azure DevOps refuse them, so clear the field and add reviewers on the web. A button shows only when the host has the action.

| Action | Bitbucket | Gitea / Forgejo | Azure DevOps |
| --- | --- | --- | --- |
| Close / reopen | Decline only | Both | Abandon / reactivate |
| Draft / ready | Yes | Yes (`WIP:` title) | Yes |
| Update branch, re-run failed checks | No | Yes | No |
| Review threads: reply, resolve | Yes | Yes | Yes |
| Edit | Title, description | Title, description, labels, people | Title, description, labels |
| CI log | Pipeline step | Actions job | Build timeline |

Issue pages on these hosts have no close, reopen or edit controls, and reactions are GitHub and GitLab only.

## CI logs

In the Checks panel, press a check to read the last 400 lines of its log. The arrows page through it; the back arrow returns to the list. On GitHub this uses `gh run view --log`, on GitLab the job trace.

## Editing a pull request or issue

On a GitHub or GitLab pull request, merge request or issue page (and, with the limits above, a Bitbucket, Gitea or Azure DevOps pull request page), the pencils next to the description, **Labels**, **Assignees** and **Reviewers** (pull and merge requests only) open an editor in place. Linear and Jira pages have no editor.

- **Description**: edits the title and the text (Tab switches field; Enter adds a line in the text). `gh pr edit` / `gh issue edit` and `glab mr update` / `glab issue update` apply the change; only the parts you changed are sent.
- **Labels, Assignees, Reviewers**: a comma-separated list of what the item should have. Lumen compares it with the page and adds and removes the difference (`--add-label`, `--remove-assignee`, `--add-reviewer`, ... on GitHub; `--label`, `--unlabel`, `--assignee=+user`, `--reviewer=-user` on GitLab). Reviewers who already reviewed cannot be un-requested, so only requested reviewers are listed.
- **Draft with AI** (pull and merge requests): reads the request's diff, asks the active agent (the same path as the commit message, honouring the Conventional Commits and instruction settings) for a title and description, and fills the editor so you can review it before saving. It needs an idle agent turn.
- **Reactions**: the description and every comment show their reactions and a `+` button that opens the picker (`+1`, `-1`, `laugh`, `hooray`, `confused`, `heart`, `rocket`, `eyes`). A press on a chip or a picker entry toggles your own reaction (GitHub GraphQL `addReaction` / `removeReaction`; GitLab award emoji).
- Enter saves in single-line fields, Esc cancels, and the page reloads after a successful save. A host error stays on the page with the editor open so the text is not lost.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Forge shows CLI unavailable | Install `gh` or `glab` and ensure it is on `PATH` |
| Authentication error | Run the CLI login flow, or check environment tokens for Linear/Jira |
| Wrong forge detected | Check `git remote -v`; the remote host determines the backend |
| Edit or reaction fails | The CLI error is shown on the page; check `gh auth status` / `glab auth status` and that the account may edit the item |
| Jira configuration error | Set all required variables and use HTTPS unless explicitly allowing insecure HTTP |

## Related pages

- [Git and source control](git-source-control.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Environment variables](../reference/environment.md)
- [Documentation index](../README.md)
