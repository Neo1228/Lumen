//! Motion: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the Motion owner edits this file. Keep entries sorted by id and prefix every id with
//! `motion.`.

use super::PartMessage;

pub(super) static MESSAGES: &[PartMessage] = &[
    msg!("motion.feature.meta_zero",
        en: "0% used", ko: "0% 사용됨", zh: "已使用 0%", zh_hant: "已使用 0%", ja: "0% 使用済み", es: "0 % usado",
        fr: "0 % utilisé", pt: "0 % usado", ru: "Использовано 0 %", tr: "%0 kullanıldı", de: "0 % verwendet"),
    msg!("motion.onboarding.demo.agent",
        en: "Found it. The retry timer wasn't mocked.", ko: "찾았어요. 재시도 타이머가 모킹되지 않았습니다.", zh: "找到了。重试计时器没有被模拟。",
        zh_hant: "找到了。重試計時器沒有被模擬。", ja: "見つけました。リトライタイマーがモックされていませんでした。",
        es: "Lo encontré. El temporizador de reintento no estaba simulado.", fr: "Trouvé. Le minuteur de nouvelle tentative n'était pas simulé.",
        pt: "Encontrei. O temporizador de nova tentativa não estava simulado.", ru: "Нашёл. Таймер повтора не был замокан.",
        tr: "Buldum. Yeniden deneme zamanlayıcısı taklit edilmemiş.", de: "Gefunden. Der Wiederholungstimer war nicht gemockt."),
];
