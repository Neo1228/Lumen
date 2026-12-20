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

## Parallel branches

When several branches are developed at once, each branch belongs to one owner and touches only that owner's files; `scripts/ownership_check.sh <Owner>` checks it, changelog entries are fragments in `changelog.d/`, and shared files are changed only by the Fixup owner. See [parallel-work.md](parallel-work.md).

## Pull requests

1. Open the PR from a topic branch with the pull request template filled in.
2. The required checks are `fmt`, `clippy`, `deps`, and `nextest`. `clippy` also runs rustdoc with warnings denied and `scripts/check_docs.sh`; `deps` runs `cargo machete` and `cargo deny check`; `nextest` runs the workspace suite and doctests on Linux. Documentation-only PRs run `fmt` and the documentation link check and skip the Rust compile steps. All four must pass.
3. Slow and platform-specific checks run outside the PR path in `.github/workflows/extended.yml`: macOS nextest and macOS/Windows smoke on `main` pushes, `flaky-hunt` nightly, and `real-tools` on manual dispatch. Pixel/structure and runtime end-to-end checks run locally (`scripts/regression_gate.sh`, `scripts/e2e/`).
4. Resolve review threads before merging.
5. Merge with **Rebase and merge** (linear history, small commits preserved) or **Create a merge commit** for multi-author branches. Squash only for throwaway branches.
6. GitHub refuses **Rebase and merge** for pull requests with more than about 100 commits. Use **Create a merge commit** for those branches; do not squash a long multi-commit branch just to fit the rebase limit.
7. The topic branch is deleted automatically after the merge.

## Repository settings

- Default branch: `main`.
- Ruleset on `main`: pull request required, review threads resolved, no force pushes, no deletion, required status checks `fmt`, `clippy`, `deps`, `nextest`. Update the ruleset when job ids change; a missing required check blocks every PR.
- Auto-merge and automatic branch deletion are enabled.
- Wiki and projects are disabled; use Discussions for questions and `docs/` for documentation.
- Dependabot opens weekly update pull requests for Cargo and GitHub Actions.
- Vulnerabilities are reported privately through GitHub Security Advisories; see [SECURITY.md](../../SECURITY.md).
