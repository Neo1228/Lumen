# lumen-documents

SVG files and PDF pages, drawn with `resvg` and `hayro` in a helper process. Documents are untrusted: every decode runs in a process of its own under limits that the system enforces, and nothing outside the file is read. On Windows that process is not kept from files and the network, and the app watches its memory instead of the system limiting it. See [security](../../docs/architecture/security.md#documents-drawn-outside-the-app) and [the files guide](../../docs/guide/files.md).
