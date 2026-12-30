section: Changed
- Agents of a run write only to the coordinator and their neighbours in the task graph, within size and count limits, and what one wrote is marked as information when another reads it.
- The coordinator prompt now reaches only the coordinator. If you wrote yours for workers or reviewers too, put it in their new prompts (`config --worker-prompt`, `--reviewer-prompt`); until then they get no extra instructions.
- Workers and reviewers have prompts of their own, and a coordinator plan that cannot be used is asked for once more.
- A retried or answered task goes on in its agent's earlier session, and Claude Code is handed its share of the budget as a cap.
