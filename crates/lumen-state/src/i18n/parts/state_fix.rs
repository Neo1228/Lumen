//! Messages of the destination, project and cleanup fixes.

use super::PartMessage;

pub(super) static MESSAGES: &[PartMessage] = &[
    msg!("state_fix.cleanup.failed",
        en: "Failed {name}: {reason}", ko: "{name} 실패: {reason}", zh: "{name} 失败：{reason}", zh_hant: "{name} 失敗：{reason}", ja: "{name} は失敗しました: {reason}", es: "Error en {name}: {reason}", fr: "Échec pour {name} : {reason}", pt: "Falha em {name}: {reason}", ru: "Ошибка для {name}: {reason}", tr: "{name} başarısız: {reason}", de: "{name} fehlgeschlagen: {reason}"),
    msg!("state_fix.cleanup.removed",
        en: "Removed {name}", ko: "{name} 삭제함", zh: "已删除 {name}", zh_hant: "已刪除 {name}", ja: "{name} を削除しました", es: "{name} eliminado", fr: "{name} supprimé", pt: "{name} removido", ru: "Удалено: {name}", tr: "{name} kaldırıldı", de: "{name} entfernt"),
    msg!("state_fix.cleanup.starting",
        en: "Removing…", ko: "제거 중…", zh: "正在移除…", zh_hant: "正在移除…", ja: "削除中…", es: "Eliminando…", fr: "Suppression…", pt: "Removendo…", ru: "Удаление…", tr: "Kaldırılıyor…", de: "Wird entfernt…"),
    msg!("state_fix.project.home_or_root",
        en: "Choose a project folder, not your home directory or the disk root", ko: "홈 디렉터리나 디스크 루트가 아닌 프로젝트 폴더를 선택하세요", zh: "请选择项目文件夹，而不是主目录或磁盘根目录", zh_hant: "請選擇專案資料夾，而不是主目錄或磁碟根目錄", ja: "ホームディレクトリやディスクのルートではなく、プロジェクトのフォルダーを選んでください", es: "Elige una carpeta de proyecto, no tu carpeta personal ni la raíz del disco", fr: "Choisissez un dossier de projet, pas votre dossier personnel ni la racine du disque", pt: "Escolha uma pasta de projeto, não a sua pasta pessoal nem a raiz do disco", ru: "Выберите папку проекта, а не домашний каталог или корень диска", tr: "Ana dizininizi veya disk kökünü değil, bir proje klasörünü seçin", de: "Wähle einen Projektordner, nicht dein Home-Verzeichnis oder das Stammverzeichnis"),
    msg!("state_fix.skill.updated_backup",
        en: "Skill updated. Your edited copy was kept at {path}", ko: "스킬을 업데이트했습니다. 직접 수정한 사본은 {path}에 보관했습니다", zh: "技能已更新。你修改过的副本保存在 {path}", zh_hant: "已更新技能。你修改過的副本保存在 {path}", ja: "スキルを更新しました。編集したコピーは {path} に保存されています", es: "Habilidad actualizada. Tu copia editada se guardó en {path}", fr: "Compétence mise à jour. Votre copie modifiée est conservée dans {path}", pt: "Skill atualizada. Sua cópia editada foi guardada em {path}", ru: "Навык обновлён. Ваша изменённая копия сохранена в {path}", tr: "Beceri güncellendi. Düzenlediğiniz kopya {path} konumunda saklandı", de: "Skill aktualisiert. Ihre bearbeitete Kopie liegt unter {path}"),
];
