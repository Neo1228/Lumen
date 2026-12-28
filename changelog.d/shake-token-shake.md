section: Added

- `/shake` leaves old tool logs, images and large pasted blocks out of later requests; the chat keeps them, the model can read the text back, and `/shake undo` restores everything. The built-in agent and the direct Anthropic and Gemini providers also do this on their own when it pays (`LUMEN_SHAKE=auto|manual|off`).
