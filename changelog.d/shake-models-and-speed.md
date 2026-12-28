section: Fixed

- Direct Anthropic sends each model family the thinking and effort settings it accepts, so newer models no longer refuse the request.
- The direct Anthropic and Gemini providers no longer default to retired or deprecated models, their prices are current, and a retired or unknown model says what to choose instead.
- OpenAI cache writes are priced on direct turns.
- Typing in a long chat stays quick: unchanged messages are not read again, and Anthropic and Gemini prompts are counted when typing pauses instead of on every key.
- An imported external agent session is no longer restarted by a note added before its first turn.
