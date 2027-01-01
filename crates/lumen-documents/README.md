# lumen-documents

SVG files and PDF pages, drawn with `resvg` and `hayro` in a helper process. Documents are untrusted: every decode runs in a process of its own under limits that the system enforces, and nothing outside the file is read. See [security](../../docs/architecture/security.md#documents-drawn-outside-the-app) and [the files guide](../../docs/guide/files.md).
