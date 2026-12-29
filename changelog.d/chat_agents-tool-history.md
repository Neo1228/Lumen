section: Changed
- The built-in agent, Anthropic and Gemini now get earlier turns' tool calls and results as real calls and results, not a short text summary. The model no longer re-reads what it already read, and the provider's prompt cache holds across turns.
- Old tool results are trimmed by the input tokens the provider reports, and `/shake` cuts recorded results while keeping the calls.
