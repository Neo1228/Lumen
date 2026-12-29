# Translation coverage

Messages translated per interface language, out of every message in the catalog. English is the source language. A test in `lumen-i18n` (`published_coverage_table_is_current`) fails when this table does not match the catalog; its failure message prints the current table to paste here. See [Internationalization](i18n.md).

**Right-to-left languages are not supported yet.** No right-to-left language is offered, and the layout has not been built or tested for one.

| Language | Tag | Translated / total | Coverage |
| --- | --- | --- | --- |
| English | `en` | 10283 / 10283 | 100% |
| 한국어 | `ko` | 10283 / 10283 | 100% |
| 中文（简体） | `zh` | 10283 / 10283 | 100% |
| 繁體中文 | `zh-Hant` | 10283 / 10283 | 100% |
| 日本語 | `ja` | 10283 / 10283 | 100% |
| Español | `es` | 10283 / 10283 | 100% |
| Français | `fr` | 10283 / 10283 | 100% |
| Português (Brasil) | `pt` | 10283 / 10283 | 100% |
| Русский | `ru` | 10283 / 10283 | 100% |
| Türkçe | `tr` | 10283 / 10283 | 100% |
| Deutsch | `de` | 10283 / 10283 | 100% |

The numbers count catalog messages that have a text in the language. They do not measure translation quality, and text that never reaches the catalog is not counted; [pseudo-localization](i18n.md#pseudo-localization) finds that.
