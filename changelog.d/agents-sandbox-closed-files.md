section: Changed
- With the command sandbox on, commands can no longer write the folder `core.hooksPath` names, files and programs the git configuration includes, or the state of a stopped rebase. `.cargo`, `.npmrc`, `.idea`, `.devcontainer`, `.githooks`, `rust-toolchain` and other files that tools run by themselves are closed in every mode, not only in "Ask to leave".
- Hosts on the sandbox's list are open on ports 80 and 443; write `host:8443` for another port. An entry for another port that had none must be changed.
- Sandboxed commands cannot read the profiles of Brave, Edge, Vivaldi, Opera, Arc, LibreWolf and Zen, nor browsers from Snap and Flatpak. On Linux they make no namespaces of their own.
