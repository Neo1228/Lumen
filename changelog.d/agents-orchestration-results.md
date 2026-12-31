section: Added
- A task's work is kept as one commit on its branch, and a task that depends on it starts from that commit; your own checkout is not touched.
- Dependents wait for you when a task changes or removes existing tests or check files or leaves files out, and a test gate says when the added tests also pass on the old code.
- Only one task works in a folder at a time, across runs.
