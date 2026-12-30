section: Fixed
- A model stream that breaks off is no longer saved as a finished answer. A reply cut at the output limit continues once, then says so; a safety stop is shown.
- Rate limits, server errors and dropped connections are retried per model request, without running tools again.
- Stop returns at once while the model is silent.
- A tool list that changes within a turn no longer makes Claude refuse the next request.
