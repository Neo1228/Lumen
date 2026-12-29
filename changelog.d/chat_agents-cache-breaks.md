section: Changed

- The evidence ledger records why a request could not reuse the provider's prompt cache (model, tools, system prompt, reasoning effort, rewritten history or expiry) and how many tokens were written to the cache.
- A subagent's cache writes are counted in its turn's usage, and so are those Claude Code reports.
- MCP lists are sorted, so a server that answers in another order no longer changes the request, and a paged list is read again when its first page goes stale or a re-read failed.
