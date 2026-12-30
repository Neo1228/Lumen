section: Changed
- The built-in agent, Anthropic and Gemini requests send earlier turns' tool calls and results as calls and results instead of a short text summary.
- Older results of a very large turn are sent as a reference the model can read back.
- Old tool results are trimmed by the input tokens the provider reports, and `/shake` cuts recorded results while keeping the calls.
