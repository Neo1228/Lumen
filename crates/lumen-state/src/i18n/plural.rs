//! CLDR plural rules for the supported interface languages.
//!
//! Only integer counts occur in the catalog (`Arg::Usize`, `Arg::I64` and the integer part of
//! `Arg::Float`), so the compact CLDR rules below cover the shipped set exactly: English, German,
//! Spanish, Portuguese and Turkish share `one`/`other`; French selects `one` for 0 and 1;
//! Japanese, Chinese and Korean always select `other`; Russian selects `one`, `few`, `many` and
//! `other`. Fractions (operands `v`/`f`) are outside the formatter's integer model.

/// One CLDR plural rule family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PluralRule {
    /// `one` for 1, else `other` (en, de, es, pt, tr).
    OneOther,
    /// `one` for 0 and 1, else `other` (fr).
    French,
    /// Always `other` (ja, zh, zh-Hant, ko).
    OtherOnly,
    /// Russian cardinal rule: `one`/`few`/`many`/`other` (ru).
    Russian,
}

impl PluralRule {
    /// The CLDR plural categories this rule can select, in selector order.
    pub const fn categories(self) -> &'static [&'static str] {
        match self {
            Self::OneOther | Self::French => &["one", "other"],
            Self::OtherOnly => &["other"],
            Self::Russian => &["one", "few", "many", "other"],
        }
    }

    /// The CLDR plural category for an integer `count`.
    pub fn category(self, count: i64) -> &'static str {
        let n = count.unsigned_abs();
        match self {
            Self::OneOther => {
                if n == 1 {
                    "one"
                } else {
                    "other"
                }
            }
            Self::French => {
                if n <= 1 {
                    "one"
                } else {
                    "other"
                }
            }
            Self::OtherOnly => "other",
            Self::Russian => {
                let mod10 = n % 10;
                let mod100 = n % 100;
                if mod10 == 1 && mod100 != 11 {
                    "one"
                } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                    "few"
                } else if mod10 == 0 || (5..=9).contains(&mod10) || (11..=14).contains(&mod100) {
                    "many"
                } else {
                    "other"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PluralRule;

    #[test]
    fn one_other_rule() {
        let rule = PluralRule::OneOther;
        assert_eq!(rule.category(0), "other");
        assert_eq!(rule.category(1), "one");
        assert_eq!(rule.category(2), "other");
        assert_eq!(rule.category(21), "other");
        assert_eq!(rule.category(-1), "one");
    }

    #[test]
    fn french_rule_treats_zero_and_one_as_one() {
        let rule = PluralRule::French;
        assert_eq!(rule.category(0), "one");
        assert_eq!(rule.category(1), "one");
        assert_eq!(rule.category(2), "other");
        assert_eq!(rule.category(1_000_000), "other");
    }

    #[test]
    fn other_only_rule() {
        let rule = PluralRule::OtherOnly;
        for n in [0, 1, 2, 11, 100] {
            assert_eq!(rule.category(n), "other");
        }
    }

    #[test]
    fn russian_rule_matches_cldr_examples() {
        let rule = PluralRule::Russian;
        assert_eq!(rule.category(1), "one");
        assert_eq!(rule.category(21), "one");
        assert_eq!(rule.category(101), "one");
        assert_eq!(rule.category(11), "many");
        assert_eq!(rule.category(111), "many");
        assert_eq!(rule.category(2), "few");
        assert_eq!(rule.category(22), "few");
        assert_eq!(rule.category(12), "many");
        assert_eq!(rule.category(112), "many");
        assert_eq!(rule.category(0), "many");
        assert_eq!(rule.category(5), "many");
        assert_eq!(rule.category(10), "many");
        assert_eq!(rule.category(20), "many");
        assert_eq!(rule.category(25), "many");
    }

    #[test]
    fn categories_match_selectors() {
        assert_eq!(PluralRule::OneOther.categories(), &["one", "other"]);
        assert_eq!(PluralRule::French.categories(), &["one", "other"]);
        assert_eq!(PluralRule::OtherOnly.categories(), &["other"]);
        assert_eq!(
            PluralRule::Russian.categories(),
            &["one", "few", "many", "other"]
        );
    }
}
