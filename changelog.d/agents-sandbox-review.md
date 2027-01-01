section: Fixed
- Opening the Source Control panel, a file or a commit could run a program that a sandboxed command had put into a nested repository. Lumen's git commands no longer start anything such a repository names.
- Language servers, formatters, debug adapters and a notebook's Python that lie in the project start only after you allow them, and ask again when they change. With the command sandbox on, language servers, formatters and the compiler check run in it.
- Continue and Skip refuse a rebase that would run commands Lumen did not write, and show them.
- The approval card, the phone and a remote host always say when a command leaves the sandbox, also when there is another reason to ask.
- On macOS nothing a sandboxed command started runs on after it, also when it left its process group.
- Project variables no longer reach the sandbox helper, and `LD_*` and `DYLD_*` cannot be project variables.
- Formatting a JSON file no longer loads Python modules from the folder of the file.
