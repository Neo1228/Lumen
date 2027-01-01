section: Changed
- SVG files and PDF pages are decoded in a separate process with a limit on memory and time. A hostile or damaged file ends that process and shows which limit it reached; Lumen keeps running.
- Zooming or scrolling a PDF quickly draws only the page and size that are still on screen.
- When Lumen closed while it was opening a document, the next start does not open that document by itself. The viewer says so and offers to open it anyway.
- What Lumen holds of an open document has a limit in bytes. Thumbnails are drawn at the size of the strip, so a file with enormous pages does not fill the memory.
- A zoom step that cannot be drawn says so under the picture that is still good.
- A PDF that changes on disk shows its new pages, and the page and zoom stay.
- A PDF is no longer read as text, and the text of SVG files that are not on screen is kept only up to 32 MB.
- A long, narrow PDF page has a thumbnail.
