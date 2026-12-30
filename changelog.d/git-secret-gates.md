section: Added
- Commit, push and pull requests are scanned for secrets first. A key, private key or webhook address stops the action and shows file, line and rule, with one way on; `name = value` guesses only warn.
- Bot replies and the diff sent for an AI commit message have keys removed, and an ACP agent is asked about before it reads a secret file.
