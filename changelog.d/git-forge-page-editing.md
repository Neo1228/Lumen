section: Added
- **Edit pull requests, merge requests and issues** — the pencils on a GitHub or GitLab page now open real editors for the title and description, labels, assignees and requested reviewers; Lumen sends only the difference through `gh` or `glab` and reloads the page. The pencils used to do nothing.
- **Draft a title and description with the agent** — the description editor of a pull or merge request has a Draft with AI button that reads the diff and asks the active agent, the same path as the commit message, then fills the editor for review.
- **Reactions** — the description, every comment and review-thread comment show their reactions on GitHub and GitLab, and a `+` picker or a chip press adds or removes your own reaction.

section: Fixed
- **GitLab page details** — merge request and issue pages now list their labels, assignees and requested reviewers (they were always empty), and comments carry a link.
- **GitHub issue pages** — issues now show their labels and assignees.
