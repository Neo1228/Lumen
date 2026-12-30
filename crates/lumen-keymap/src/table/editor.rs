//! Editor, viewer and file-explorer rows.

use super::Category::{Editor, Explorer};
use super::{ActionDef, Scope, bindable, fixed};

pub(super) static CORE: &[ActionDef] = &[
    // Editor (owned by the editor; listed so `/keys` and the pane are complete)
    fixed(
        "editor.save",
        "Save file",
        Editor,
        Scope::Editor,
        &["Mod+S"],
    ),
    fixed(
        "editor.findNext",
        "Find next",
        Editor,
        Scope::Editor,
        &["Mod+G"],
    ),
    fixed(
        "editor.replace",
        "Replace in file",
        Editor,
        Scope::Editor,
        &["Mod+Alt+F"],
    ),
    fixed(
        "editor.gotoLine",
        "Go to line",
        Editor,
        Scope::Editor,
        &["Mod+L"],
    ),
    fixed(
        "editor.comment",
        "Toggle line comment",
        Editor,
        Scope::Editor,
        &["Mod+/"],
    ),
    fixed(
        "editor.definition",
        "Go to definition",
        Editor,
        Scope::Editor,
        &["Mod+Alt+D"],
    ),
    fixed(
        "editor.hover",
        "Show hover",
        Editor,
        Scope::Editor,
        &["Mod+Alt+I"],
    ),
    fixed(
        "editor.rename",
        "Rename symbol",
        Editor,
        Scope::Editor,
        &["Mod+Alt+N"],
    ),
    fixed(
        "editor.complete",
        "Complete",
        Editor,
        Scope::Editor,
        &["Mod+Alt+K"],
    ),
    fixed(
        "editor.problems",
        "Toggle problems",
        Editor,
        Scope::Editor,
        &["Mod+Alt+P"],
    ),
    fixed(
        "editor.breakpoint",
        "Toggle breakpoint",
        Editor,
        Scope::Editor,
        &["Mod+Alt+B"],
    ),
    fixed(
        "editor.gotoSymbol",
        "Go to symbol in file",
        Editor,
        Scope::Editor,
        &["Mod+Shift+O"],
    ),
    fixed(
        "editor.split",
        "Split editor",
        Editor,
        Scope::Editor,
        &["Mod+\\"],
    ),
];

pub(super) static PREVIEW: &[ActionDef] = &[
    // Editor additions (SetPanesC43): listed for reference, scoped to the viewer.
    bindable(
        "editor.markdownPreview",
        "Show Markdown Preview",
        Editor,
        &["Mod+Shift+V"],
        &["Mod+Shift+V"],
    )
    .scope(Scope::Editor),
];

pub(super) static FILES: &[ActionDef] = &[
    bindable(
        "fileExplorer.copyPath",
        "Copy file path",
        Explorer,
        &["Mod+Alt+C"],
        &["Mod+Alt+C"],
    )
    .scope(Scope::Explorer)
    .after_target(),
    bindable(
        "fileExplorer.copyRelativePath",
        "Copy relative file path",
        Explorer,
        &["Mod+Alt+Shift+C"],
        &["Mod+Alt+Shift+C"],
    )
    .scope(Scope::Explorer)
    .after_target(),
    bindable(
        "editor.toggleWordWrap",
        "Toggle Word Wrap",
        Editor,
        // Reference default Alt+Z: a letter needs Mod in this chord model.
        &[],
        &[],
    )
    .scope(Scope::Editor),
];

pub(super) static CHANGES: &[ActionDef] = &[
    bindable(
        "editor.copyContext",
        "Copy context",
        Editor,
        &["Mod+Alt+C"],
        &["Mod+Alt+C"],
    )
    .scope(Scope::Editor)
    .after_target(),
    bindable(
        "editor.nextChange",
        "Go to next change",
        Editor,
        &["F7"],
        &["F7"],
    )
    .scope(Scope::Diff),
    bindable(
        "editor.previousChange",
        "Go to previous change",
        Editor,
        &["Shift+F7"],
        &["Shift+F7"],
    )
    .scope(Scope::Diff),
    bindable(
        "editor.addReviewNote",
        "Add review note",
        Editor,
        &["Mod+Shift+A"],
        &["Mod+Shift+A"],
    )
    .scope(Scope::Diff),
    bindable(
        "editor.toggleChangesView",
        "Toggle changes view",
        Editor,
        &[],
        &[],
    )
    .scope(Scope::Editor),
    bindable("editor.navigateBack", "Navigate back", Editor, &[], &[]).scope(Scope::Editor),
    bindable(
        "editor.navigateForward",
        "Navigate forward",
        Editor,
        &[],
        &[],
    )
    .scope(Scope::Editor),
    bindable(
        "editor.goToSymbolInWorkspace",
        "Go to symbol in workspace",
        Editor,
        &["Mod+Shift+S"],
        &["Mod+Shift+S"],
    )
    .scope(Scope::Editor),
    bindable(
        "fileExplorer.undo",
        "Undo file operation",
        Explorer,
        &["Mod+Z"],
        &["Mod+Z"],
    )
    .scope(Scope::Explorer),
    bindable(
        "fileExplorer.redo",
        "Redo file operation",
        Explorer,
        &["Mod+Shift+Z"],
        &["Mod+Shift+Z", "Mod+Y"],
    )
    .scope(Scope::Explorer),
    bindable(
        "fileExplorer.delete",
        "Delete file",
        Explorer,
        &["Mod+Backspace"],
        &["Mod+Backspace"],
    )
    .scope(Scope::Explorer),
    bindable(
        "fileExplorer.toggleDotfiles",
        "Toggle dotfiles",
        Explorer,
        &["Mod+Shift+."],
        &["Mod+Shift+."],
    )
    .scope(Scope::Explorer),
];
