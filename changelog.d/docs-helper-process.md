section: Changed
- SVG files and PDF pages are decoded in a separate process with a limit on memory and time. A hostile or damaged file ends that process and shows which limit it reached; Lumen keeps running.
- Zooming or scrolling a PDF quickly draws only the page and size that are still on screen.
- When Lumen closed while it was opening a document, the next start does not open that document by itself. The viewer says so and offers to open it anyway.
