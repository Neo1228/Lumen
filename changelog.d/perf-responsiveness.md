section: Changed

- Typing in large files stays fast: folding and the breadcrumb outline rescan only the edited lines.
- Source Control reads the repository when files change, when the window regains focus and after its own commands, not every three seconds, and not at all while the window is unfocused.
- Changes made outside Lumen show sooner in the tree for visible files and open editors, and a commit made in a terminal updates the marks.
- A busy agent no longer keeps `git status` running back to back.
- Saving a large history holds the interface for a fraction of the time, and a large journal no longer keeps a third copy on disk.
- Background reads no longer wake the window at frame rate.
- Start-up is faster on systems whose language is not US English: the font system was built three times.
