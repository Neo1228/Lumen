# Search

Lumen has four search paths: the workspace Search panel, `/grep`, in-file `/find`, and chat or session search. Each serves a different scope.

### Search limits and backend

- Workspace search reads up to 5 MiB per file, keeps at most 2,000 matches, and clips each preview line to 500 characters.
- When `rg` (ripgrep) is on `PATH`, workspace search uses it; otherwise Lumen falls back to a built-in recursive walker (single-threaded). It leaves out what git ignores (`.gitignore`, `.git/info/exclude`, the `core.excludesFile` of your git config; one set only in a repository's own config is not read) and what `.ignore` files name.
- `/grep` is the quick in-workspace grep helper and reads files up to 512 KiB.
- Hidden/ignored files follow the search panel toggles; `.git` contents are skipped.

## Workspace Search panel

Open it with `Cmd/Ctrl+Shift+F` or the command palette. The panel runs in the right inspector.

- Query supports regex, case-sensitivity, and whole-word toggles. See [Regular expressions](#regular-expressions).
- An invalid pattern starts no search. The query field turns red and the line under it says what is wrong.
- Include and exclude glob fields narrow the scan.
- Results stream from a worker thread and group by file, with match snippets and click-to-open.
- Typing is debounced for 150 ms; a new query cancels the previous scan.
- Replace has per-match, per-file, and all actions with a preview before applying.
- Replacements run as one job with an in-memory undo checkpoint. Undo restores the original text.
- Limits: query 240 characters, glob list 400 characters, replacement 500 characters.

## Structural search

The `{}` toggle searches code by its structure. The query is a piece of code, with `$A` for one
part and `$$$ARGS` for any number of parts. `$A.unwrap()` finds every `unwrap` call, however the
line is broken, and nothing inside a string or a comment.

- Languages: Rust, TypeScript, JavaScript (with JSX), Python and Go, chosen by file extension.
  Other files are skipped.
- Open Replace to write a rewrite that uses the same names, such as `$A.is_some_and($F)`. Each
  result shows the rewritten line before you apply it.
- A rewrite that would add a syntax error to a file is refused, and so is a name the pattern does
  not capture.
- One result is applied only if the code still reads as listed. File and All run the pattern
  again on the current files. Undo works as for text replace.
- The pattern must be one complete piece of code. The arguments of a Rust macro are not parsed as
  code, so `assert!($A == $B)` finds little.

The agent's `symbol_map` tool uses the same parsers. It lists the declarations of the files under
a folder with their line numbers, leaving out ignored files, secrets and build folders. The files
that other files refer to most come first.

## Regular expressions

The Search panel, the find and replace bar, and the agent's `search_files` tool use the same
[Rust regex syntax](https://docs.rs/regex/latest/regex/#syntax). It matches in linear time, so no
pattern can freeze a search.

![Search panel with the regex toggle on, an include filter, a replacement that uses a captured group and a preview under each match](../screenshots/search.png)

- `^` and `$` match at the start and end of each line.
- A `{` that does not start a repeat count such as `{2,4}` is a plain character.
- Look-around and backreferences are not supported.
- Workspace search matches one line at a time, so `\n` is refused there. The find bar can match
  across lines.
- **Whole word** means no letter, digit or `_` touches either end of the match.

In regex mode the replacement can use captured text. In plain-text mode it is inserted as typed.

| Write | To insert |
| --- | --- |
| `$1`, `\1`, `${1}` | Group 1. Use `${1}` when a digit or letter follows |
| `$<name>`, `${name}` | The group `(?<name>...)` |
| `$0`, `$&` | The whole match |
| `$$` | A dollar sign |
| `\n`, `\t`, `\\` | A line break, a tab, a backslash |
| `\U`, `\L`, `\E` | Upper case or lower case until `\E` |
| `\u`, `\l` | Upper or lower case for the next character |

A search in a [host's files](remote-companion.md#ssh-remote-workspaces) runs on the host with the
same engine and the same three toggles. It has no replace: open a result and use the find and
replace bar. Agents in a chat on a host search there with their own `search_files`.

## Quick workspace search

`/grep <pattern>` runs a bounded search over the indexed workspace files and appends up to 200 results to the session. The pattern is a regular expression, the same as in the Search panel with its regex toggle on. `/grep -F <text>` (or `--literal`) searches the text as typed.

- Case-insensitive line matching with `path:line: snippet` output; snippets are capped at 140 characters.
- Skips `.env`, `.env.*`, binary files, and files over 512 KiB.
- Runs in the background and is cancellable.

## In-file and contextual find

| Scope | Action |
| --- | --- |
| Chat, editor, terminal | `Cmd/Ctrl+F` |
| Viewer | `/find <query>` cycles matches with highlights |
| Editor | `Mod+G` finds next, `Mod+Alt+F` opens replace |
| Terminal | `Cmd/Ctrl+F` with `Enter`, `n`, `N` navigation |

`Esc` closes the find bar.

## Session search

`/search <query>` sets the sidebar filter. Search sessions from the command palette with **Search sessions**. The sidebar search filters saved sessions by title or content and also filters the workspace list by workspace name, branch or repository; if nothing matches either list, the empty row offers **Clear search**.

## Related pages

- [Files and viewer](files.md)
- [Editor and Vim](editor-vim.md)
- [Terminal](terminal.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
