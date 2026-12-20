//! EditorFiles: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the EditorFiles owner edits this file. Keep entries sorted by id and prefix every id with
//! `editor_files.`.

#[allow(
    unused_imports,
    reason = "`msg` is unused while the owner has not added a message yet"
)]
use super::{PartMessage, msg};

pub(super) static MESSAGES: &[PartMessage] = &[msg!("editor_files.table.truncated_readonly",
        en: "This table is too large to edit as a table: editing would drop rows. Edit it as text instead.",
        ko: "표가 너무 커서 표로 편집할 수 없습니다. 편집하면 행이 사라집니다. 텍스트로 편집하세요.",
        zh: "此表格过大，无法作为表格编辑：编辑会丢失行。请改为文本编辑。",
        zh_hant: "此表格過大，無法作為表格編輯：編輯會遺失列。請改為文字編輯。",
        ja: "表が大きすぎて表として編集できません。編集すると行が失われます。テキストとして編集してください。",
        es: "La tabla es demasiado grande para editarla como tabla: se perderían filas. Edítala como texto.",
        fr: "Ce tableau est trop grand pour être édité en tableau : des lignes seraient perdues. Éditez-le comme texte.",
        pt: "A tabela é grande demais para editar como tabela: linhas seriam perdidas. Edite como texto.",
        ru: "Таблица слишком велика для редактирования как таблицы: строки будут потеряны. Редактируйте как текст.",
        tr: "Tablo, tablo olarak düzenlenemeyecek kadar büyük: satırlar kaybolur. Metin olarak düzenleyin.",
        de: "Die Tabelle ist zu groß für die Tabellenbearbeitung: Zeilen gingen verloren. Bearbeiten Sie sie als Text.")];
