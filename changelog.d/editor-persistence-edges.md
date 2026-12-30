section: Fixed

- A file with a name such as `let  변수` no longer crashes the editor, and bracket matching no longer crashes in large non-English files.
- A save that fails no longer lets the next one write an idle chat's transcript as empty.
- A deleted chat's text leaves the session journal and the recovery copies of the store once the delete can no longer be undone.
- With two windows on one data folder, neither hides the other's sessions, folders or running turn on a paired phone.
- A phone state too large to read is trimmed instead of showing an empty computer.
- A large history no longer stays in memory a second time after it is saved.
- Folders that are removed or renamed by case only, and files missed by one check, are followed correctly.
- A change inside a collapsed folder marks the folder, and reopening a file shows folds and symbols of its current text.
- Korean, Japanese and Chinese start-up no longer builds the font system twice.
