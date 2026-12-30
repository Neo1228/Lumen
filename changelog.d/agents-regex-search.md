section: Added
- The agent's file search takes regular expressions, with `literal` for plain text.
- Workspace search, find and replace, and the agent share one linear-time regex engine, so no pattern can stall a search.
- An invalid pattern is explained under the field, and searching a host's files can match whole words.
