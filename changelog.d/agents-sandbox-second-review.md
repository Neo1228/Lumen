section: Fixed
- Source Control goes on with a merge, rebase, cherry-pick or revert only when it was started in Lumen or you say that you started it, and never with one that would make git start a program. It now shows a bisect as well.
- A file whose filter only the repository defines is marked "filter not applied". Its hunks can no longer be staged or discarded one by one, which could bring what the filter removes into a commit.
- Creating a pull request with `/forge` and other uses of `gh` and `glab` no longer run a program that a command put into a nested repository.
- With the command sandbox on, language servers and formatters only read the project and write its build folders. When a server needs another file, the editor asks once. They leave no empty folders in the project.
- A pipe in the place of a git file no longer stops the Source Control panel: the message names the file, and the panel reads again when it is gone.
- The question about a program of the project says what access it gets, and a changed `.pth` file or `sitecustomize` of a Python environment asks again.
