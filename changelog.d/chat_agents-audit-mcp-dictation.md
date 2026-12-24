section: Fixed

- Stop now interrupts a running MCP tool call and tells the server to cancel it.
- MCP tool calls over HTTP return as soon as the answer arrives, even when the server keeps the event stream open, and may stay silent for the whole call budget.
- Quitting during dictation stops the recorder and removes the clip instead of leaving the microphone open.
