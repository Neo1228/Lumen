# fixup request: update pinned UTC 24-hour datetime assertions (A11yI18n-67, G8-05)

File: `crates/lumen-state/src/i18n/tests.rs` (Fixup-owned), test `dates_and_times_are_localized`.

Reason: `i18n::format_datetime` now formats in the viewer's local time zone and the language's
clock style (`ClockStyle`), per audit row G8-05. The deterministic pure helper is
`i18n::format_datetime_at(language, unix_secs, offset_minutes)`; `format_time` stays the
24-hour UTC helper, and `i18n::format_time_local(language, unix_secs)` is the local variant.

Exact change (lines 442-449):

```rust
    assert_eq!(
        format_datetime_at(Language::En, stamp, 0),
        "Dec 19, 2026 · 2:05 PM"
    );
    assert_eq!(
        format_datetime_at(Language::Ko, stamp, 0),
        "2026년 12월 19일 오후 2:05"
    );
    assert_eq!(
        format_datetime_at(Language::De, stamp, 0),
        "19. Dez. 2026 · 14:05"
    );
```

Leave `assert_eq!(format_time(stamp), "14:05");` as is.
