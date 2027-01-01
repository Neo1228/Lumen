# Notebooks and the emulator screen

## Notebooks

A `.ipynb` file opens as a page of cells with Markdown, code, text and error outputs and PNG or JPEG pictures.

- **Edit** opens the editor on the cells as text: `# %%` starts a code cell, `# %% [markdown]` a Markdown cell. A save writes a notebook again and keeps metadata, cell ids and outputs.
- **Run**, **Run all** and **Shift+Enter** (in the editor) run code cells on a Jupyter kernel that stays alive until **Stop kernel**. Lumen uses `LUMEN_NOTEBOOK_PYTHON`, else the workspace's `.venv`, else `python3` or `python` on `PATH`. The interpreter needs `jupyter_client` and `ipykernel`. Lumen asks once before it starts the Python of a `.venv`, and again when that changes.
- While the editor is open, new outputs are unsaved changes. From the page view they are written to the file.

## Emulator screen

**Mobile -> Emulator screen** lists simulators and AVDs. **Show** starts the device if needed and refreshes its screen about twice a second.

- Android: click to tap, type to send US ASCII text, and use Back, Home and Recents.
- iOS Simulator: view only; `simctl` offers no touch or keyboard input.

The stream stops when you leave the page. The device keeps running.
