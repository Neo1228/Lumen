section: Fixed
- **Browser pages no longer hang on dialogs** — `alert`/`confirm`/`prompt`/`beforeunload` dialogs, HTTP
  sign-in challenges and file inputs now show a prompt over the page and answer the page when you decide;
  before, the page stayed blocked with no way to respond.
- **Failed page loads explain themselves** — a refused connection, unknown host, timeout, offline state or
  certificate problem shows a clear page with Retry and Open Externally instead of Chrome's raw error page.
