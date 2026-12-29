//! Perf: new localised messages for the performance work. See [`super`] for the entry format
//! and the rules.
//!
//! Only the Perf owner edits this file. Keep entries sorted by id and prefix every id with
//! `perf.`.

use super::PartMessage;

pub(super) static MESSAGES: &[PartMessage] = &[msg!("perf.login_env.timed_out",
        en: "Your login shell did not answer within 10 seconds, so tools and keys it sets may be missing. Check its startup files, then restart Lumen.",
        ko: "로그인 셸이 10초 안에 응답하지 않아 셸이 설정하는 도구와 키가 빠졌을 수 있습니다. 셸 시작 파일을 확인한 뒤 Lumen을 다시 시작하세요.",
        zh: "登录 shell 未在 10 秒内响应，它设置的工具和密钥可能缺失。请检查其启动文件，然后重启 Lumen。",
        zh_hant: "登入 shell 未在 10 秒內回應，它設定的工具和金鑰可能缺少。請檢查其啟動檔案，然後重新啟動 Lumen。",
        ja: "ログインシェルが 10 秒以内に応答しなかったため、シェルが設定するツールやキーが欠けている可能性があります。起動ファイルを確認してから Lumen を再起動してください。",
        es: "Tu shell de inicio de sesión no respondió en 10 segundos, así que pueden faltar herramientas y claves que define. Revisa sus archivos de inicio y reinicia Lumen.",
        fr: "Votre shell de connexion n'a pas répondu en 10 secondes : des outils et des clés qu'il définit peuvent manquer. Vérifiez ses fichiers de démarrage, puis redémarrez Lumen.",
        pt: "O shell de login não respondeu em 10 segundos, então ferramentas e chaves que ele define podem estar faltando. Verifique os arquivos de inicialização e reinicie o Lumen.",
        ru: "Оболочка входа не ответила за 10 секунд, поэтому заданные ею инструменты и ключи могут отсутствовать. Проверьте её файлы запуска и перезапустите Lumen.",
        tr: "Oturum açma kabuğunuz 10 saniye içinde yanıt vermedi; ayarladığı araçlar ve anahtarlar eksik olabilir. Başlangıç dosyalarını kontrol edip Lumen'i yeniden başlatın.",
        de: "Ihre Login-Shell hat nicht innerhalb von 10 Sekunden geantwortet, daher fehlen eventuell Werkzeuge und Schlüssel, die sie setzt. Prüfen Sie ihre Startdateien und starten Sie Lumen neu.")];
