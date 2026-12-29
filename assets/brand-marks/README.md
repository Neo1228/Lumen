# Integration marks

Brand marks used in Settings > Integrations, each copied unchanged. `SOURCES.tsv` records the
source, licence, terms read, read date, hash, decision and reason for every file.

The marks are trademarks of their owners. Lumen uses them only to name the integration. No
affiliation or endorsement is implied.

`LICENSE-simple-icons`, `LICENSE-devicon` and `LICENSE-gitea` hold the file licences.

Decisions:

- `allowed`: the file comes from the owner's brand kit and the owner's published terms permit this
  use (GitHub, Linear).
- `non-official`: the owner's terms were not found or do not permit this use (GitLab, Bitbucket,
  Jira, Azure DevOps, Gitea). The project owner chose to fill the gap from another source. A file
  licence covers copyright only and gives no trademark permission. Remove the mark and restore the
  generic icon if its owner asks.

Rules:

- Prefer the owner's brand kit. Use another source only when the kit or its terms cannot serve.
- Never change a shape. Files with their own colours keep them. Simple Icons files carry no colour,
  so the row tints them.
- Read the terms again before updating a file, then update `SOURCES.tsv`.

`scripts/verify_brand_marks.sh` checks the files against `SOURCES.tsv`.

## Sources read

All pages were read on 2026-12-29.

| Service | Decision | Terms | Other sources |
| --- | --- | --- | --- |
| GitHub | allowed | <https://brand.github.com/foundations/logo> | |
| Linear | allowed | <https://linear.app/brand> | |
| GitLab | non-official | <https://handbook.gitlab.com/handbook/marketing/brand-experience/trademark-guidelines/> | <https://raw.githubusercontent.com/simple-icons/simple-icons/develop/DISCLAIMER.md> |
| Bitbucket, Jira | non-official | <https://www.atlassian.com/legal/trademark> | <https://raw.githubusercontent.com/simple-icons/simple-icons/develop/DISCLAIMER.md> |
| Azure DevOps | non-official | <https://www.microsoft.com/en-us/legal/intellectualproperty/trademarks> | <https://cdn.jsdelivr.net/npm/devicon@2.18.0/LICENSE> |
| Gitea | non-official | <https://about.gitea.com/terms-of-service> | <https://raw.githubusercontent.com/go-gitea/gitea/main/LICENSE> |
