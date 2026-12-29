section: Fixed
- GPT-5.4 and later (including the GPT-6 models) now work with tools: on api.openai.com and OpenGateway their requests go to the Responses API, with nothing stored on the server and the model's reasoning carried through the tool calls. Custom OpenAI-compatible servers keep chat completions.
- Edits written as `@@` patch hunks, as GPT and Codex models write them, are applied instead of refused.
- `*** Move to:` in a patch renames the file, and a unified diff that renames a file now works.
