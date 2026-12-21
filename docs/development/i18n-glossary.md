# Localisation glossary and locale architecture

English is the source language. Every user-facing message is a catalog entry with a stable id and
the English source. The ids that existed before the parallel-work layout live in the frozen
`crates/lumen-state/src/i18n/catalog.rs`; every other language is a sparse overlay in its own
frozen module `crates/lumen-state/src/i18n/lang_<code>.rs`: sorted `(id, template)` pairs, with
missing ids falling back to English at runtime. **New ids go only into
`crates/lumen-state/src/i18n/parts/<owner>.rs`**, one entry with the English source and all ten
translations (`msg!(…)`), merged with the base catalog when the catalog is first read; see
[parallel-work.md](parallel-work.md). The view-only Settings tables look English strings up in
the merged catalog first.

## Locale architecture

- **Language table** — `crates/lumen-state/src/i18n/language.rs` holds one static
  `LanguageSpec` per language: BCP 47 code, native name, CLDR plural rule (`i18n/plural.rs`),
  date pattern and month names, clock style, number group/decimal separators, writing direction,
  coverage overlay, and `shipped`. `Language` is a thin `Copy` value over that table;
  `Language::ALL` lists the eleven built-in locales (`en, ko, zh, zh-Hant, ja, es, fr, pt, ru,
  tr, de`). The `Lang` preference and the Settings selector are driven by it.
- **Detection** — the system language comes from `LC_ALL`/`LC_MESSAGES`, then the OS preferred-language list (macOS `AppleLanguages`, Windows `Get-UICulture`; a Finder-launched app has no `LANG`), then `LANG`/`LANGUAGE`; the OS probe runs once per process. `normalize_tag` maps BCP 47 tags (`zh_TW.UTF-8`, `zh-Hant`, `pt-BR`,
  `de_AT`, `@hant` modifiers) and `Language::from_tag` maps `zh-TW`/`zh-HK`/`zh-MO` and script
  `Hant` to `zh-Hant`, everything else `zh` to Simplified Chinese.
- **Overlays and parts** — the base overlays `lang_<code>.rs` are frozen; a new translation is a
  field of the message's `msg!` entry in a part file, sorted by id inside that file. Keep the argument
  names of the English source exactly (`{path}`, `{n}`); every template must parse and render.
  Do not add empty values. Run `cargo nextest run --offline -p lumen-state i18n::` to check
  sorting, placeholder parity, plural completeness and the coverage report.
- **Coverage gate** — `i18n::tests::locale_coverage_report_and_shipped_gate` prints every
  locale's `translated/total` and percentage, fails for shipped languages below
  `SHIPPED_MIN_PERCENT` (25%) and also requires every locale to hold a translation for every
  catalog id (100%), part messages included. Every locale is at 100%: a new message needs all ten
  translations in its `msg!` entry. Never empty an existing value.
- **Plurals** — selector categories follow CLDR for integer counts: `en, de, es, pt, tr` and
  `fr` use `one`/`other` (French uses `one` for 0 and 1); `ja, zh, zh-Hant, ko` need only
  `other`; `ru` uses `one`/`few`/`many`/`other`. An overlay template that contains a plural
  block must define every category its language's rule selects plus `other`. Korean prose uses
  one counter form instead of a plural block.
- **Formatting** — numbers, decimals, dates, clock times and relative times come from the
  `LanguageSpec` data in `i18n/numbers.rs`: en/ko/ja/zh group with `,` and decimal `.`; de/es/pt/tr
  group with `.` and decimal `,`; fr uses a narrow no-break space and `,`; ru uses a no-break
  space and `,`. Dates follow the locale pattern (MDY for en, YMD for CJK and Korean, DMY for
  the rest); clocks use 12-hour labels for en/ko and 24-hour for the rest.
- **Direction (RTL decision)** — cosmic-text already shapes bidirectional text, and the renderer
  has bidi/Hebrew coverage tests, so no RTL locale ships today (none is in the reference set).
  `LanguageSpec::direction` is data-driven (`Direction::Ltr`/`Rtl`); the shell checks
  `Language::is_rtl()` and mirrors the columns (inspector left, main centre, rail/sidebar right,
  resize seams swapped), and `view::i18n::align_start()` picks the reading-start alignment
  (`Align::Start` for LTR, `Align::End` for RTL). Adding an RTL language needs its overlay, its
  table row with `Direction::Rtl`, and the direction/alignment tests.
- **CJK fonts** — bundled fonts are Geist (Latin) and Pretendard (Latin + Hangul + symbols);
  they contain no Han ideographs, and a full OFL CJK face (5–16 MB per script variant) is too
  large to bundle. Han glyphs therefore use the system font scan through cosmic-text's script
  fallback. `lumen_render::set_ui_locale` (called each frame from the view with the interface
  language) maps `ja` → `ja`, `zh-Hant` → `zh-TW`, `zh` → `zh-CN` and `ko` → `ko` so Japanese
  and Traditional Chinese Han variants are picked by interface language even when the OS locale
  differs; other languages keep the system locale captured by the scan. With `LUMEN_FONTS=bundled`
  only bundled fonts are used and Han text is not covered.

## Korean glossary

The Korean overlay (`lang_ko.rs`) has its own terminology, register and particle rules below.

## Voice and register

- Buttons, menu items, tabs, field labels and headings are noun phrases or short imperatives:
  `닫기`, `새로고침`, `파일 저장`, `메시지 입력창`.
- Instructions and sentences use the polite `합니다`/`하세요` register. Do not mix `해요`, `한다`
  or plain dictionary endings into the same surface.
- Status messages are terse and factual: `저장했습니다`, `복사 실패: …`, `세션이 더 이상 없습니다`.
  Keep the trailing period only where the source has one.
- Prefer active voice and concrete verbs over calques: `제공합니다` only when Lumen offers a
  feature; `을 통해` only for a real path or transport. Avoid `당신`, `그것`, `에 대한`, `것입니다`,
  `할 때입니다`, `경우에는` and `~되어집니다`.
- Product, command, file and format names stay literal: `Lumen`, `git`, `MCP`, `PR`, `JSON`,
  `Whisper`, `Vim`, mode names `Plan`/`Build`/`Full`, slash commands, paths and code identifiers.

## Terminology

| English | Korean | Notes |
| --- | --- | --- |
| Workspace | 워크스페이스 | Never `작업 공간` |
| Worktree | 워크트리 | |
| Session | 세션 | |
| Agent | 에이전트 | Scout, reviewer, worker, tester: `스카우트`, `리뷰어`, `워커`, `테스터` |
| Subagent | 서브에이전트 | |
| Turn | 턴 | |
| Message | 메시지 | |
| Composer | 메시지 입력창, 입력창 | Compact labels may say `입력창`; never `컴포저` |
| Chat | 채팅 | Transcript: `채팅 기록` |
| Transcript | 채팅 기록 | |
| Prompt | 프롬프트 | Queued prompt: `대기 중인 프롬프트` |
| Queue | 대기열 | |
| Approval | 승인 | Approve `승인`, deny `거부`, decline `거절` |
| Provider | 제공자 | Never `공급자` |
| Model | 모델 | |
| Harness mode | 하네스 모드 | `Plan`, `Build`, `Full` stay literal |
| Reasoning effort | 추론 강도 | |
| Context | 컨텍스트 | |
| Tool | 도구 | MCP integration: `MCP 통합` |
| Skill | 스킬 | |
| Plugin | 플러그인 | |
| Extension | 확장 | |
| Automation | 자동화 | |
| Hook | 훅 | |
| Inbox | 받은편지함 | Tab and rail labels may shorten to `받은 알림` |
| Notification | 알림 | |
| Toast | (no noun in UI) | `toast.notifications` is `알림` |
| Sidebar | 사이드바 | |
| Inspector | 인스펙터 | |
| Terminal | 터미널 | |
| Dock | 도크 | |
| Pane / split | 창, 분할 창 | |
| Tab | 탭 | |
| Editor | 편집기 | |
| Viewer | 뷰어 | |
| Explorer | 탐색기 | |
| Source Control | 소스 관리 | Never `소스 컨트롤` |
| Commit | 커밋 | |
| Branch | 브랜치 | |
| Staging | 스테이징 | |
| Diff | diff | `인라인 diff`, `나란히 diff`; avoid `차이` for the noun |
| Hunk | 변경 구간 | Never `헌크` |
| Discard | 버리기 | `변경 버리기`, `버리기`; not `되돌리기` (that is rewind/undo) |
| Rewind | 되돌리기 | `여기로 되돌리기` |
| Fork | 포크 | Never `갈래` |
| Repository | 저장소 | |
| Remote | 원격 | |
| Pull request | 풀 리퀘스트 | Compact chips, filters and counts may say `PR` |
| Issue | 이슈 | |
| Checks | 검사 | |
| Trust | 신뢰 | Revoke trust: `신뢰 해제`; forget trust: `신뢰 지우기` |
| Workspace sleep | 절전 | Action `절전`, state `절전 중` (system idle sleep also `절전`) |
| Mobile companion | 모바일 컴패니언 | |
| Pairing | 페어링 | |
| Dictation | 받아쓰기 | Engine/language: `받아쓰기 엔진`, `받아쓰기 언어` |
| Transcription | 전사 | Endpoint: `전사 엔드포인트` |
| Telemetry | 원격 측정 | Never `텔레메트리` |
| Certificate authority | 로컬 루트 인증서 | |
| Colour scheme | 색상 구성 | |
| Density | 밀도 | `여유` / `조밀` |
| Tour | 둘러보기 | Never `제품 투어` |
| Environment doctor | 환경 점검 | |
| Symbol | 기호 | Never `심벌` |
| Refresh | 새로고침 | One word in labels and statuses |
| Toggle | 전환 | `사이드바 전환`, `문제 목록 전환`; switch states use `켜짐`/`꺼짐` or `사용 중`/`사용 안 함` |
| Pause | 일시정지 | Never `일시중지` |
| Dialog | 대화상자 | One word |
| Glob | 글롭 | Never `글로브` |
| Markdown | 마크다운 | Never `Markdown` in Korean prose |
| Active | 활성 | `사용 중` is the state of an enabled item |
| Disabled | 사용 안 함 | For a plugin or server; `비활성` for a removed shortcut |
| Error | 오류 | `오류:` prefix in messages |
| Failed | 실패 | |

## Dynamic names and particles

Korean particles follow the final sound of the preceding word, so a particle after an argument
must never be hard-coded. Use the catalog formatter:

```text
{path, josa, 을, 를} 열지 못했습니다
{name, josa, 이, 가} 없습니다
{file, josa, 은, 는} 저장되지 않았습니다
{to, josa, 으로, 로} 옮김
```

The first particle follows a final consonant (받침) and the second follows a vowel. In the
`으로`/`로` pair a final ㄹ takes `로`. Hangul endings use their batchim; digits use the reading
of the numeral (`0` 영, `1` 일, `3` 삼, `6` 육, `7` 칠, `8` 팔 are consonants; `2` 이, `4` 사,
`5` 오, `9` 구 are vowels); Latin letters treat `a, e, i, o, u, y` as vowels and `l`/`r` as ㄹ;
trailing closing quotes and brackets are ignored. The same helper is exported as
`i18n::attach_particle`.

Do not write `을(를)`, `이(가)`, `은(는)` or `(으)로` in a template.

## Plurals, numbers and units

- English templates use `{n, plural, one {…} other {…}}`; Korean templates always use the count
  with a counter (`파일 {n}개`, `{n}번 검색함`) — Korean has no plural agreement, so a single form
  is correct and must render the same for every count.
- Counts, decimals and signed integers use `Arg::Usize`, `Arg::I64` and `Arg::Float` so grouping
  follows the language; do not pre-format numbers into strings.
- Keep units literal and spaced like the English source: `{value} px`, `{size} KB`, `{size} MB`,
  `{n} tok` in compact history rows (`토큰` in sentences), `{n} ms` only through `numbers.rs`.
- Percentages: `{percent}%`. Costs: `${cost}`. Sizes: `{lines}줄`, `{bytes}B`.
- Dates and times come from `lumen-state::i18n::{format_date, format_datetime, format_time,
  relative_time}`; never assemble them by hand.

## Punctuation and spacing

- Use the typographic ellipsis `…` (`확인 중…`) and the middle dot ` · ` between metadata parts.
- No space before a particle or after a backtick-wrapped literal: `~/.omp/agent/.env에`.
- When a placeholder is wrapped in backticks, a literal noun keeps the particle outside the
  placeholder: `` `{command}` 명령을 찾을 수 없습니다 ``.
- Use `→` between a menu path Lumen navigates (`설정 → 채팅 및 에이전트`). Keep `>` for paths
  inside the operating system's own settings windows.
- Quotes around user input or query text use `‘{query}’` (or omit quotes when a rephrase reads
  cleanly). Do not attach a vowel/consonant-dependent particle directly after a quoted value.
- Parenthetical platform notes attach without a space before `(` when it closes the sentence:
  `냅니다(macOS).`

## Checking

`cargo nextest run --offline -p lumen-state i18n::` checks catalog sorting, argument parity
between source and every overlay, non-empty values, CLDR plural completeness, the `josa`
formatter, fallback to English for missing ids, the coverage report/shipped gate and that no
Korean template still uses the ambiguous parenthesised particles.
