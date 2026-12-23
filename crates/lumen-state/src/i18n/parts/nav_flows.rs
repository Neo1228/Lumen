//! NavAndFlows: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the NavAndFlows owner edits this file. Keep entries sorted by id and prefix every id with
//! `nav_flows.`.

use super::PartMessage;

pub(super) static MESSAGES: &[PartMessage] = &[
    msg!("nav_flows.addrepo.browse",
        en: "Browse…", ko: "찾아보기…", zh: "浏览…", zh_hant: "瀏覽…", ja: "参照…", es: "Examinar…", fr: "Parcourir…", pt: "Procurar…", ru: "Обзор…", tr: "Gözat…", de: "Durchsuchen…"),
    msg!("nav_flows.addrepo.drop_hint",
        en: "Or drop a folder on the sidebar.", ko: "또는 폴더를 사이드바에 끌어다 놓으세요.", zh: "也可以将文件夹拖到侧栏。", zh_hant: "也可以將資料夾拖到側欄。", ja: "フォルダーをサイドバーにドロップすることもできます。", es: "O suelta una carpeta en la barra lateral.", fr: "Ou déposez un dossier sur la barre latérale.", pt: "Ou solte uma pasta na barra lateral.", ru: "Или перетащите папку на боковую панель.", tr: "Ya da bir klasörü kenar çubuğuna bırakın.", de: "Oder ziehen Sie einen Ordner auf die Seitenleiste."),
    msg!("nav_flows.agents.interrupt",
        en: "Interrupt", ko: "중단", zh: "中断", zh_hant: "中斷", ja: "中断", es: "Interrumpir", fr: "Interrompre", pt: "Interromper", ru: "Прервать", tr: "Kes", de: "Unterbrechen"),
    msg!("nav_flows.approval.approve",
        en: "Approve pending tool call", ko: "대기 중인 도구 호출 승인", zh: "批准待处理的工具调用", zh_hant: "核准待處理的工具呼叫", ja: "保留中のツール呼び出しを承認", es: "Aprobar la llamada de herramienta pendiente", fr: "Approuver l’appel d’outil en attente", pt: "Aprovar a chamada de ferramenta pendente", ru: "Разрешить ожидающий вызов инструмента", tr: "Bekleyen araç çağrısını onayla", de: "Ausstehenden Werkzeugaufruf genehmigen"),
    msg!("nav_flows.approval.deny",
        en: "Deny pending tool call", ko: "대기 중인 도구 호출 거부", zh: "拒绝待处理的工具调用", zh_hant: "拒絕待處理的工具呼叫", ja: "保留中のツール呼び出しを拒否", es: "Denegar la llamada de herramienta pendiente", fr: "Refuser l’appel d’outil en attente", pt: "Negar a chamada de ferramenta pendente", ru: "Отклонить ожидающий вызов инструмента", tr: "Bekleyen araç çağrısını reddet", de: "Ausstehenden Werkzeugaufruf ablehnen"),
    msg!("nav_flows.open_pane",
        en: "Open {name}", ko: "{name} 열기", zh: "打开{name}", zh_hant: "開啟{name}", ja: "{name}を開く", es: "Abrir {name}", fr: "Ouvrir {name}", pt: "Abrir {name}", ru: "Открыть «{name}»", tr: "{name} bölümünü aç", de: "{name} öffnen"),
    msg!("nav_flows.pr.base_choose",
        en: "Choose base branch", ko: "기준 브랜치 선택", zh: "选择基础分支", zh_hant: "選擇基礎分支", ja: "ベースブランチを選択", es: "Elegir la rama base", fr: "Choisir la branche de base", pt: "Escolher o branch base", ru: "Выбрать базовую ветку", tr: "Temel dalı seç", de: "Basisbranch wählen"),
    msg!("nav_flows.pr.open",
        en: "Open", ko: "열기", zh: "打开", zh_hant: "開啟", ja: "開く", es: "Abrir", fr: "Ouvrir", pt: "Abrir", ru: "Открыть", tr: "Aç", de: "Öffnen"),
    msg!("nav_flows.provider.setup",
        en: "Set up provider", ko: "제공자 설정", zh: "设置提供商", zh_hant: "設定供應商", ja: "プロバイダーを設定", es: "Configurar proveedor", fr: "Configurer le fournisseur", pt: "Configurar provedor", ru: "Настроить провайдера", tr: "Sağlayıcıyı ayarla", de: "Anbieter einrichten"),
    msg!("nav_flows.provider.switch",
        en: "Switch model", ko: "모델 바꾸기", zh: "切换模型", zh_hant: "切換模型", ja: "モデルを切り替え", es: "Cambiar de modelo", fr: "Changer de modèle", pt: "Trocar de modelo", ru: "Сменить модель", tr: "Model değiştir", de: "Modell wechseln"),
    msg!("nav_flows.voice.needs_whisper",
        en: "Needs whisper-cli. Install it with: brew install whisper-cpp", ko: "whisper-cli가 필요합니다. 설치: brew install whisper-cpp", zh: "需要 whisper-cli。安装命令：brew install whisper-cpp", zh_hant: "需要 whisper-cli。安裝指令：brew install whisper-cpp", ja: "whisper-cli が必要です。インストール: brew install whisper-cpp", es: "Requiere whisper-cli. Instálalo con: brew install whisper-cpp", fr: "Nécessite whisper-cli. Installation : brew install whisper-cpp", pt: "Requer o whisper-cli. Instale com: brew install whisper-cpp", ru: "Нужен whisper-cli. Установка: brew install whisper-cpp", tr: "whisper-cli gerekli. Kurulum: brew install whisper-cpp", de: "Benötigt whisper-cli. Installation: brew install whisper-cpp"),
    msg!("nav_flows.voice.needs_whisper_windows",
        en: "Needs whisper-cli. Download it from https://github.com/ggml-org/whisper.cpp/releases and add it to PATH", ko: "whisper-cli가 필요합니다. https://github.com/ggml-org/whisper.cpp/releases에서 내려받아 PATH에 추가하세요", zh: "需要 whisper-cli。请从 https://github.com/ggml-org/whisper.cpp/releases 下载并将其添加到 PATH", zh_hant: "需要 whisper-cli。請從 https://github.com/ggml-org/whisper.cpp/releases 下載並將其加入 PATH", ja: "whisper-cli が必要です。https://github.com/ggml-org/whisper.cpp/releases からダウンロードして PATH に追加してください", es: "Requiere whisper-cli. Descárgalo desde https://github.com/ggml-org/whisper.cpp/releases y añádelo al PATH", fr: "Nécessite whisper-cli. Téléchargez-le depuis https://github.com/ggml-org/whisper.cpp/releases et ajoutez-le au PATH", pt: "Requer o whisper-cli. Baixe-o de https://github.com/ggml-org/whisper.cpp/releases e adicione-o ao PATH", ru: "Нужен whisper-cli. Скачайте его с https://github.com/ggml-org/whisper.cpp/releases и добавьте в PATH", tr: "whisper-cli gerekli. https://github.com/ggml-org/whisper.cpp/releases adresinden indirip PATH'e ekleyin", de: "Benötigt whisper-cli. Von https://github.com/ggml-org/whisper.cpp/releases herunterladen und zum PATH hinzufügen"),
];
