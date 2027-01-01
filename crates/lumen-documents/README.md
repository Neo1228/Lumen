# lumen-documents

SVG files and PDF pages drawn in process, with `resvg` and `hayro`. Documents are untrusted: every decode runs on its own thread under limits on time, input and pixels, and nothing outside the file is read. See [the files guide](../../docs/guide/files.md).
