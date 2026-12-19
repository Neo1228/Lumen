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
/forge merge [number]          merge a pull request
/forge tasks                   open the Tasks page
```

- GitHub requires `gh` on `PATH` and an authenticated `gh` session.
- GitLab requires `glab` on `PATH` and an authenticated `glab` session.
- Forge commands are bounded: CLI calls time out after 20 seconds and capture at most 512 KiB per stream. Availability probes time out after 5 seconds.
- Pull request pages show summary, description, author, comments, and checks. The Tasks page aggregates pull requests and issues with source, state, and kind filters.

## Linear and Jira

```text
/linear status | search | create
/jira   status | search | create
```

| Integration | Required environment |
| --- | --- |
| Linear | `LINEAR_API_KEY` |
| Jira | `JIRA_BASE_URL`, `JIRA_EMAIL`, and `JIRA_API_TOKEN` or `JIRA_TOKEN` |

Jira and Linear credentials are read from the environment and never logged. A non-loopback `http://` Jira base URL is refused unless `LUMEN_ALLOW_INSECURE_HTTP=1`. Linear uses `https://api.linear.app/graphql`.

## Tasks page

`/tasks [refresh]` opens or refreshes the Tasks page. The page is a table under a header band (title, source switch, refresh) and tabs (**All**, **PRs**, **Issues**) with the state filter on the right; columns are ID, title with labels, assignee, state and source. The page lists pull requests and issues from the detected forge with filter controls and click-through to pull request detail. Issue rows report their identifier, title, and URL. Each row shows a state-coloured icon (green open, blue merged, red closed), a bordered kind badge and the full title on hover. The pull request page shows the title, a state badge, wrapped meta text, and checks with a status icon and a plain label (Passed, Failed, Running, Queued, Cancelled, Skipped); the Checks panel uses the same labels.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Forge shows CLI unavailable | Install `gh` or `glab` and ensure it is on `PATH` |
| Authentication error | Run the CLI login flow, or check environment tokens for Linear/Jira |
| Wrong forge detected | Check `git remote -v`; the remote host determines the backend |
| Jira configuration error | Set all required variables and use HTTPS unless explicitly allowing insecure HTTP |

## Related pages

- [Git and source control](git-source-control.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Environment variables](../reference/environment.md)
- [Documentation index](../README.md)
