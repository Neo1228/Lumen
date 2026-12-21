//! PlatformCli: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the PlatformCli owner edits this file. Keep entries sorted by id and prefix every id with
//! `platform_cli.`.

use super::PartMessage;

pub(super) static MESSAGES: &[PartMessage] = &[msg!("platform_cli.update.other_windows",
        en: "Close the other Lumen windows before installing this update.",
        ko: "이 업데이트를 설치하기 전에 다른 Lumen 창을 닫으세요.",
        zh: "安装此更新前请关闭其他 Lumen 窗口。",
        zh_hant: "安裝此更新前請關閉其他 Lumen 視窗。",
        ja: "この更新をインストールする前に、他の Lumen ウィンドウを閉じてください。",
        es: "Cierra las otras ventanas de Lumen antes de instalar esta actualización.",
        fr: "Fermez les autres fenêtres Lumen avant d'installer cette mise à jour.",
        pt: "Feche as outras janelas do Lumen antes de instalar esta atualização.",
        ru: "Закройте другие окна Lumen перед установкой этого обновления.",
        tr: "Bu güncellemeyi yüklemeden önce diğer Lumen pencerelerini kapatın.",
        de: "Schließe die anderen Lumen-Fenster, bevor du dieses Update installierst.")];
