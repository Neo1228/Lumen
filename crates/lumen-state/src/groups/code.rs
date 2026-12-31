//! The editor buffer, its preferences, LSP, DAP and diagnostics.

use lumen_editor::diagnostics::Diagnostic;

use crate::dap::DapState;
use crate::editor::EditorToolsState;
use crate::lsp::DiagState;

/// The editor buffer, its preferences, LSP, DAP and diagnostics.
pub(crate) struct CodeTools {
    pub(crate) vim_mode: bool,
    pub(crate) format_on_save: bool,
    /// The JSON and YAML language servers may download schemas.
    pub(crate) remote_schemas: bool,
    pub(crate) lsp_diagnostics: Vec<lumen_editor::editor_tools::LspDiagnostic>,
    pub(crate) editor: Option<lumen_editor::editor::EditorState>,
    pub(crate) edit_mode: bool,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) dap: DapState,
    pub(crate) diag: DiagState,
    pub(crate) tools: EditorToolsState,
    pub(crate) testing: crate::test_explorer::TestPanel,
}

impl CodeTools {
    pub(crate) fn new() -> Self {
        Self {
            vim_mode: false,
            format_on_save: false,
            remote_schemas: false,
            lsp_diagnostics: Vec::new(),
            editor: None,
            edit_mode: false,
            diagnostics: Vec::new(),
            dap: DapState::default(),
            diag: DiagState::default(),
            tools: EditorToolsState::new(),
            testing: Default::default(),
        }
    }
}
