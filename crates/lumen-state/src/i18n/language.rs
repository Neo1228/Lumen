//! Data-driven interface languages: code, native name, CLDR plural rule, date and number
//! formats, text direction, locale detection and a sparse translation overlay per language.
//!
//! English is the source language and lives in [`super::catalog::catalog`]; every other language
//! has its own module `lang_<code>.rs` with a sorted `(id, template)` slice. A message missing
//! from an overlay falls back to the English source at runtime, so a locale can ship
//! incrementally. The coverage gate in the tests prints the percentage for every language and
//! fails only for languages marked `shipped` below the threshold.

use std::cell::Cell;

use super::plural::PluralRule;
use crate::Lang;

const LANG_KO: &[(&str, &str)] = super::lang_ko::OVERLAY;
const LANG_ZH: &[(&str, &str)] = super::lang_zh::OVERLAY;
const LANG_ZH_HANT: &[(&str, &str)] = super::lang_zh_hant::OVERLAY;
const LANG_JA: &[(&str, &str)] = super::lang_ja::OVERLAY;
const LANG_ES: &[(&str, &str)] = super::lang_es::OVERLAY;
const LANG_FR: &[(&str, &str)] = super::lang_fr::OVERLAY;
const LANG_PT: &[(&str, &str)] = super::lang_pt::OVERLAY;
const LANG_RU: &[(&str, &str)] = super::lang_ru::OVERLAY;
const LANG_TR: &[(&str, &str)] = super::lang_tr::OVERLAY;
const LANG_DE: &[(&str, &str)] = super::lang_de::OVERLAY;

/// The minimum coverage percentage a language marked `shipped` must keep. Sparse overlays fall
/// back to English for missing ids, so this is the floor for a language offered as shipped, not
/// a claim of complete translation.
pub const SHIPPED_MIN_PERCENT: u32 = 25;

/// Writing direction of a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left (mirrored shell layout and end-aligned starts).
    Rtl,
}

impl Direction {
    /// True when the layout should be mirrored horizontally.
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Rtl)
    }

    /// The reading-start edge of a line: left for LTR, right for RTL.
    pub const fn starts_at_end(self) -> bool {
        self.is_rtl()
    }
}

/// How a language writes clock times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClockStyle {
    /// 12-hour clock with the AM/PM label after the time (`3:42 PM`).
    TwelveHourSuffix,
    /// 12-hour clock with the 오전/오후 label before the time (`오후 3:42`).
    TwelveHourPrefix,
    /// 24-hour clock (`15:42`).
    TwentyFourHour,
}

/// Static facts about one interface language.
#[derive(Clone, Copy, Debug)]
pub struct LanguageSpec {
    /// BCP 47 tag (`zh-Hant` uses a script subtag).
    pub code: &'static str,
    /// The language written in itself, shown in the language selector.
    pub native_name: &'static str,
    /// CLDR cardinal plural rule.
    pub plural: PluralRule,
    /// Date pattern with `{y}` year, `{m}` month number, `{d}` day and `{M}` shortened month name.
    pub date_pattern: &'static str,
    /// Month-and-day pattern for timestamps inside the current year.
    pub month_day_pattern: &'static str,
    /// Short month names, January to December.
    pub months: [&'static str; 12],
    /// Clock convention.
    pub clock: ClockStyle,
    /// Morning label for 12-hour clocks (`AM`, `오전`).
    pub am: &'static str,
    /// Afternoon label for 12-hour clocks (`PM`, `오후`).
    pub pm: &'static str,
    /// Separator between a date and a clock time in [`super::numbers::format_datetime`].
    pub datetime_separator: &'static str,
    /// Thousands separator.
    pub number_group: &'static str,
    /// Decimal separator.
    pub number_decimal: &'static str,
    /// Writing direction.
    pub direction: Direction,
    /// Whether the language is offered as shipped (enforced by the coverage gate).
    pub shipped: bool,
    /// Sparse `(id, template)` overlay sorted by id; missing ids fall back to English.
    pub overlay: &'static [(&'static str, &'static str)],
}

static EN: LanguageSpec = LanguageSpec {
    code: "en",
    native_name: "English",
    plural: PluralRule::OneOther,
    date_pattern: "{M} {d}, {y}",
    month_day_pattern: "{M} {d}",
    months: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    clock: ClockStyle::TwelveHourSuffix,
    am: "AM",
    pm: "PM",
    datetime_separator: " · ",
    number_group: ",",
    number_decimal: ".",
    direction: Direction::Ltr,
    shipped: true,
    overlay: &[],
};

static KO: LanguageSpec = LanguageSpec {
    code: "ko",
    native_name: "한국어",
    plural: PluralRule::OtherOnly,
    date_pattern: "{y}년 {m}월 {d}일",
    month_day_pattern: "{m}월 {d}일",
    months: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    clock: ClockStyle::TwelveHourPrefix,
    am: "오전",
    pm: "오후",
    datetime_separator: " ",
    number_group: ",",
    number_decimal: ".",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_KO,
};

static ZH: LanguageSpec = LanguageSpec {
    code: "zh",
    native_name: "中文（简体）",
    plural: PluralRule::OtherOnly,
    date_pattern: "{y}年{m}月{d}日",
    month_day_pattern: "{m}月{d}日",
    months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " ",
    number_group: ",",
    number_decimal: ".",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_ZH,
};

static ZH_HANT: LanguageSpec = LanguageSpec {
    code: "zh-Hant",
    native_name: "繁體中文",
    plural: PluralRule::OtherOnly,
    date_pattern: "{y}年{m}月{d}日",
    month_day_pattern: "{m}月{d}日",
    months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " ",
    number_group: ",",
    number_decimal: ".",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_ZH_HANT,
};

static JA: LanguageSpec = LanguageSpec {
    code: "ja",
    native_name: "日本語",
    plural: PluralRule::OtherOnly,
    date_pattern: "{y}年{m}月{d}日",
    month_day_pattern: "{m}月{d}日",
    months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " ",
    number_group: ",",
    number_decimal: ".",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_JA,
};

static ES: LanguageSpec = LanguageSpec {
    code: "es",
    native_name: "Español",
    plural: PluralRule::OneOther,
    date_pattern: "{d} {M} {y}",
    month_day_pattern: "{d} {M}",
    months: [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: ".",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_ES,
};

static FR: LanguageSpec = LanguageSpec {
    code: "fr",
    native_name: "Français",
    plural: PluralRule::French,
    date_pattern: "{d} {M} {y}",
    month_day_pattern: "{d} {M}",
    months: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: "\u{202f}",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_FR,
};

static PT: LanguageSpec = LanguageSpec {
    code: "pt",
    native_name: "Português (Brasil)",
    plural: PluralRule::OneOther,
    date_pattern: "{d} de {M} de {y}",
    month_day_pattern: "{d} de {M}",
    months: [
        "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
        "dez.",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: ".",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_PT,
};

static RU: LanguageSpec = LanguageSpec {
    code: "ru",
    native_name: "Русский",
    plural: PluralRule::Russian,
    date_pattern: "{d} {M} {y}",
    month_day_pattern: "{d} {M}",
    months: [
        "янв.",
        "февр.",
        "мар.",
        "апр.",
        "мая",
        "июн.",
        "июл.",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: "\u{a0}",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_RU,
};

static TR: LanguageSpec = LanguageSpec {
    code: "tr",
    native_name: "Türkçe",
    plural: PluralRule::OneOther,
    date_pattern: "{d} {M} {y}",
    month_day_pattern: "{d} {M}",
    months: [
        "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: ".",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_TR,
};

static DE: LanguageSpec = LanguageSpec {
    code: "de",
    native_name: "Deutsch",
    plural: PluralRule::OneOther,
    date_pattern: "{d}. {M} {y}",
    month_day_pattern: "{d}. {M}",
    months: [
        "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
        "Dez.",
    ],
    clock: ClockStyle::TwentyFourHour,
    am: "",
    pm: "",
    datetime_separator: " · ",
    number_group: ".",
    number_decimal: ",",
    direction: Direction::Ltr,
    shipped: true,
    overlay: LANG_DE,
};

/// A resolved interface language backed by its [`LanguageSpec`].
#[derive(Clone, Copy, Debug)]
pub struct Language {
    spec: &'static LanguageSpec,
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.spec.code == other.spec.code
    }
}

impl Eq for Language {}

impl std::hash::Hash for Language {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.spec.code.hash(state);
    }
}

impl Default for Language {
    fn default() -> Self {
        Self::En
    }
}

impl Language {
    const fn new(spec: &'static LanguageSpec) -> Self {
        Self { spec }
    }

    /// English (the source language).
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const En: Self = Self::new(&EN);
    /// Korean.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Ko: Self = Self::new(&KO);
    /// Simplified Chinese.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Zh: Self = Self::new(&ZH);
    /// Traditional Chinese (Taiwan/Hong Kong/Macau).
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const ZhHant: Self = Self::new(&ZH_HANT);
    /// Japanese.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Ja: Self = Self::new(&JA);
    /// Spanish.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Es: Self = Self::new(&ES);
    /// French.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Fr: Self = Self::new(&FR);
    /// Brazilian Portuguese.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Pt: Self = Self::new(&PT);
    /// Russian.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Ru: Self = Self::new(&RU);
    /// Turkish.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const Tr: Self = Self::new(&TR);
    /// German.
    #[allow(
        non_upper_case_globals,
        reason = "language constants keep enum-style names for call sites"
    )]
    pub const De: Self = Self::new(&DE);

    /// Every built-in language. English and Korean lead so existing switcher positions stay
    /// stable; the rest follow the reference language list.
    pub const ALL: [Self; 11] = [
        Self::En,
        Self::Ko,
        Self::Zh,
        Self::ZhHant,
        Self::Ja,
        Self::Es,
        Self::Fr,
        Self::Pt,
        Self::Ru,
        Self::Tr,
        Self::De,
    ];

    /// The static facts about this language.
    pub const fn spec(self) -> &'static LanguageSpec {
        self.spec
    }

    /// The BCP 47 language subtag.
    pub const fn code(self) -> &'static str {
        self.spec.code
    }

    /// The language written in itself.
    pub const fn native_name(self) -> &'static str {
        self.spec.native_name
    }

    /// CLDR plural rule.
    pub const fn plural_rule(self) -> PluralRule {
        self.spec.plural
    }

    /// Writing direction.
    pub const fn direction(self) -> Direction {
        self.spec.direction
    }

    /// True for right-to-left languages (none of the shipped languages, but the layout and text
    /// alignment honour the flag when one is added).
    pub const fn is_rtl(self) -> bool {
        self.spec.direction.is_rtl()
    }

    /// Whether the language is offered as shipped (coverage-gated).
    pub const fn is_shipped(self) -> bool {
        self.spec.shipped
    }

    /// Resolve a locale tag such as `ko_KR.UTF-8`, `zh-TW`, `zh_Hant` or `de-AT` to a language.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let normalized = normalize_tag(tag)?;
        let mut parts = normalized.split('-');
        let language = parts.next()?;
        let mut script: Option<&str> = None;
        let mut region: Option<&str> = None;
        for part in parts {
            if part.len() == 4 && script.is_none() {
                script = Some(part);
            } else if region.is_none() {
                region = Some(part);
            }
        }
        if language == "zh" {
            if let Some(script) = script {
                return match script {
                    "Hans" => Some(Self::Zh),
                    "Hant" => Some(Self::ZhHant),
                    _ => None,
                };
            }
            return match region {
                Some("TW" | "HK" | "MO") => Some(Self::ZhHant),
                _ => Some(Self::Zh),
            };
        }
        match language {
            "en" => Some(Self::En),
            "ko" => Some(Self::Ko),
            "ja" => Some(Self::Ja),
            "es" => Some(Self::Es),
            "fr" => Some(Self::Fr),
            "pt" => Some(Self::Pt),
            "ru" => Some(Self::Ru),
            "tr" => Some(Self::Tr),
            "de" => Some(Self::De),
            _ => None,
        }
    }

    /// The `Lang` preference value that selects this language.
    pub fn preference(self) -> Lang {
        match self.spec.code {
            "en" => Lang::En,
            "ko" => Lang::Ko,
            "zh" => Lang::Zh,
            "zh-Hant" => Lang::ZhHant,
            "ja" => Lang::Ja,
            "es" => Lang::Es,
            "fr" => Lang::Fr,
            "pt" => Lang::Pt,
            "ru" => Lang::Ru,
            "tr" => Lang::Tr,
            "de" => Lang::De,
            _ => Lang::En,
        }
    }

    /// The overlay template for `id`, if this language translates it.
    pub fn translation(self, id: &str) -> Option<&'static str> {
        let overlay = self.spec.overlay;
        overlay
            .binary_search_by(|(key, _)| (*key).cmp(id))
            .ok()
            .and_then(|index| overlay.get(index))
            .map(|(_, template)| *template)
            .or_else(|| {
                (self.code() != "en")
                    .then(|| super::parts::translation(self, id))
                    .flatten()
            })
    }
}

/// The template for `id`: the language overlay, falling back to the English `source`.
pub fn template_for(language: Language, id: &str, source: &'static str) -> &'static str {
    if language.code() == "en" {
        return source;
    }
    language.translation(id).unwrap_or(source)
}

/// Normalise a BCP 47 tag: drop the encoding suffix and `@` modifier, map `_` to `-`, title-case
/// the script and upper-case the region. Returns `None` for `C`/`POSIX` and malformed tags.
pub fn normalize_tag(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return None;
    }
    let (raw, modifier) = match trimmed.split_once('@') {
        Some((raw, modifier)) => (raw, Some(modifier)),
        None => (trimmed, None),
    };
    let raw = match raw.rfind('.') {
        Some(dot) if dot + 1 < raw.len() => &raw[..dot],
        _ => raw,
    };
    let tag = raw.replace('_', "-");
    let mut parts = tag.split('-').filter(|part| !part.is_empty());
    let language = parts.next()?.to_ascii_lowercase();
    if language == "c" || language == "posix" {
        return None;
    }
    if !(2..=3).contains(&language.len()) || !language.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut script: Option<String> = None;
    let mut region: Option<String> = None;
    let mut variants: Vec<String> = Vec::new();
    for part in parts {
        if part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()) && script.is_none() {
            let mut chars = part.chars();
            let mut titled = String::new();
            if let Some(first) = chars.next() {
                titled.push(first.to_ascii_uppercase());
            }
            for ch in chars {
                titled.push(ch.to_ascii_lowercase());
            }
            script = Some(titled);
        } else if ((part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
            || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit())))
            && region.is_none()
        {
            region = Some(part.to_ascii_uppercase());
        } else if part.chars().all(|c| c.is_ascii_alphanumeric()) {
            variants.push(part.to_ascii_lowercase());
        } else {
            return None;
        }
    }
    if let Some(modifier) = modifier {
        match modifier.to_ascii_lowercase().as_str() {
            "hans" if script.is_none() => script = Some("Hans".to_owned()),
            "hant" if script.is_none() => script = Some("Hant".to_owned()),
            "latn" if script.is_none() => script = Some("Latn".to_owned()),
            "cyrl" if script.is_none() => script = Some("Cyrl".to_owned()),
            _ => {}
        }
    }
    let mut out = language;
    if let Some(script) = script {
        out.push('-');
        out.push_str(&script);
    }
    if let Some(region) = region {
        out.push('-');
        out.push_str(&region);
    }
    for variant in variants {
        out.push('-');
        out.push_str(&variant);
    }
    Some(out)
}

/// Resolve a language preference against the current process environment.
pub fn resolve(lang: Lang) -> Language {
    match lang {
        Lang::System => detect_system_language(),
        Lang::En => Language::En,
        Lang::Ko => Language::Ko,
        Lang::Zh => Language::Zh,
        Lang::ZhHant => Language::ZhHant,
        Lang::Ja => Language::Ja,
        Lang::Es => Language::Es,
        Lang::Fr => Language::Fr,
        Lang::Pt => Language::Pt,
        Lang::Ru => Language::Ru,
        Lang::Tr => Language::Tr,
        Lang::De => Language::De,
    }
}

/// The locale the process runs under: `LC_ALL`, `LC_MESSAGES`, then the OS preferred-language
/// list (macOS `AppleLanguages`, a Finder-launched app has no `LANG`), then `LANG` and the first
/// supported entry of `LANGUAGE`; unknown tags fall back to English. The OS probe runs once and
/// is skipped for headless tool runs.
pub fn detect_system_language() -> Language {
    if let Some(language) = env_language(&["LC_ALL", "LC_MESSAGES"]) {
        return language;
    }
    // Snapshot, tree and script runs are tools: they render English unless `LC_ALL` says otherwise,
    // so a picture does not depend on the machine it was taken on.
    if let Some(language) = *OS_LANGUAGE.get_or_init(|| {
        if crate::platform::launched_headless() {
            None
        } else {
            os_language()
        }
    }) {
        return language;
    }
    env_language(&["LANG", "LANGUAGE"]).unwrap_or(Language::En)
}

/// The OS preferred language, asked at most once per process.
static OS_LANGUAGE: std::sync::OnceLock<Option<Language>> = std::sync::OnceLock::new();

/// Data-directory file holding the last OS preferred-language answer (empty: none).
const OS_LANGUAGE_CACHE: &str = "os-language";

/// Desktop startup: answer the OS language from the last run's cache, so launching does not wait
/// for the probe, and refresh the cache on a worker (a changed OS language applies on the next
/// launch). Without a cache the first lookup probes as before.
pub(crate) fn seed_os_language(data_dir: &std::path::Path) {
    if env_language(&["LC_ALL", "LC_MESSAGES"]).is_some() {
        return;
    }
    let path = data_dir.join(OS_LANGUAGE_CACHE);
    if let Ok(tag) = std::fs::read_to_string(&path) {
        let _ = OS_LANGUAGE.set(Language::from_tag(tag.trim()));
    }
    let dir = data_dir.to_path_buf();
    std::thread::spawn(move || {
        let tag = os_language().map_or("", Language::code);
        if std::fs::create_dir_all(&dir).is_ok() {
            // Best effort: a missing cache only means the next launch probes again.
            std::fs::write(&path, tag).is_ok()
        } else {
            false
        }
    });
}

fn env_language(keys: &[&str]) -> Option<Language> {
    for key in keys {
        if let Ok(value) = lumen_common::proc::login_env::var(key) {
            // `C` and `POSIX` carry no language and must not hide later sources.
            if let Some(language) = value.split(':').find_map(Language::from_tag) {
                return Some(language);
            }
        }
    }
    None
}

/// First supported tag in the quoted entries of a `defaults read -g AppleLanguages` plist dump
/// (`("ko-KR", "en-KR")`).
#[cfg_attr(
    not(any(target_os = "macos", test)),
    allow(dead_code, reason = "only used by the macOS preferred-language probe")
)]
pub(crate) fn first_supported_quoted_tag(text: &str) -> Option<Language> {
    text.split('"')
        .skip(1)
        .step_by(2)
        .find_map(Language::from_tag)
}

#[cfg(target_os = "macos")]
fn os_language() -> Option<Language> {
    let output = lumen_common::proc::command(lumen_common::host::program("defaults"))
        .args(["read", "-g", "AppleLanguages"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // Unquoted single entries print bare (`(\n    ko\n)`); fall back to scanning tokens.
    first_supported_quoted_tag(&text).or_else(|| {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .find_map(Language::from_tag)
    })
}

#[cfg(windows)]
fn os_language() -> Option<Language> {
    let output = lumen_common::proc::command(lumen_common::host::program("powershell"))
        .args(["-NoProfile", "-Command", "(Get-UICulture).Name"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    Language::from_tag(String::from_utf8_lossy(&output.stdout).trim())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_language() -> Option<Language> {
    None
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::En) };
}

/// Set the language [`super::tr`] and [`super::tr_args`] use on this thread.
pub fn set_current(language: Language) {
    CURRENT.with(|cell| cell.set(language));
}

/// The language [`super::tr`] and [`super::tr_args`] use on this thread.
pub fn current() -> Language {
    CURRENT.with(Cell::get)
}

/// Coverage of one language overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocaleCoverage {
    /// BCP 47 tag.
    pub code: &'static str,
    /// Native name.
    pub native_name: &'static str,
    /// Messages with a non-empty overlay template.
    pub translated: usize,
    /// Total catalog messages.
    pub total: usize,
    /// `translated * 100 / total`, rounded down.
    pub percent: u32,
    /// Whether the language is marked shipped and gated by [`SHIPPED_MIN_PERCENT`].
    pub shipped: bool,
}

/// Coverage for every built-in language, in [`Language::ALL`] order.
pub fn coverage() -> Vec<LocaleCoverage> {
    let total = super::catalog::catalog().len();
    Language::ALL
        .iter()
        .map(|language| {
            let translated = if language.code() == "en" {
                total
            } else {
                language.spec.overlay.len() + super::parts::translated_count(*language)
            };
            let percent = translated
                .saturating_mul(100)
                .checked_div(total)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(0);
            LocaleCoverage {
                code: language.code(),
                native_name: language.native_name(),
                translated,
                total,
                percent,
                shipped: language.is_shipped(),
            }
        })
        .collect()
}
