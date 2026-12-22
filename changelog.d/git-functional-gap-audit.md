section: Added
- **Pull request and issue lifecycle** — GitHub and GitLab pages can close and reopen a request or issue, mark a draft ready for review, update a behind branch from its base, and re-run only the failed checks (the Rerun button used to just reload).
- **Linear and Jira issue pages** — a Linear or Jira row in Tasks opens its own page with description and comments, posts comments, and moves the issue to another workflow status; before, it was sent to the code host and failed.
- **Delete/modify conflicts** — a file one side deleted shows Keep file and Keep deletion in the conflict view and the row menu, and plain conflict rows get Mark Resolved.
- **History commit menu** — right-click a commit to open it on its remote, copy its hash or message, or ask the agent to explain it.
- **Add to .gitignore** — untracked file and folder rows can add themselves to the repository's `.gitignore`.

section: Fixed
- **Rebase with local changes** — Rebase onto base now stashes tracked changes around the rebase instead of failing on a dirty tree.
- **GitLab subgroups** — remotes such as `group/sub/repo` keep the whole namespace as the owner.
