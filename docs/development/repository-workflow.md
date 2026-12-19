# Repository workflow

How changes move from a branch to `main`.

## Branches

| Branch | Purpose |
| --- | --- |
| `main` | Always releasable. Protected by a ruleset; changes arrive through pull requests only. |
| `type/topic` | Short-lived working branches (`feat/`, `fix/`, `docs/`, `refactor/`, `perf/`, `test/`, `build/`, `ci/`, `chore/`). |
| `archive/*` | Frozen history of earlier work. Never merge into `main`. |

## Commits

- Conventional subjects: `type(scope): summary`, imperative, at most 72 characters.
- One logical step per commit. Prefer many small commits to few large ones: one module, one test file, one documentation page.
- The body lists the files and why the change exists when it is not obvious.
- Never commit secrets, generated build output, or editor state.

## Pull requests

1. Open the PR from a topic branch with the pull request template filled in.
2. CI runs `fmt`, `clippy`, `nextest`, `doc`, `docs-links`, `deny`, and `machete`. All must pass. `pixel-gate` compares normalised tree hashes for every scene on macOS and uploads mismatch trees when it fails; it is not a required check yet.
3. Resolve review threads before merging.
4. Merge with **Rebase and merge** (linear history, small commits preserved) or **Create a merge commit** for multi-author branches. Squash only for throwaway branches.
5. GitHub refuses **Rebase and merge** for pull requests with more than about 100 commits. Use **Create a merge commit** for those branches; do not squash a long multi-commit branch just to fit the rebase limit.
6. The topic branch is deleted automatically after the merge.

## Repository settings

- Default branch: `main`.
- Ruleset on `main`: pull request required, review threads resolved, no force pushes, no deletion, required status checks.
- Auto-merge and automatic branch deletion are enabled.
- Wiki and projects are disabled; use Discussions for questions and `docs/` for documentation.
- Dependabot opens weekly update pull requests for Cargo and GitHub Actions.
- Vulnerabilities are reported privately through GitHub Security Advisories; see [SECURITY.md](../../SECURITY.md).
