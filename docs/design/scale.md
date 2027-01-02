# Size scale

Tokens live in `crates/ui/src/scale.rs` (`lumen_ui::scale`); the views read them through `view/theme.rs`. Sizes never come from a literal in a view.

## Scale

| Kind | Values (px) | Source |
| --- | --- | --- |
| Text | 11, 12, 13, 14, 18, 24; Hangul drawn at 12 or more | Fluent 2 and Primer type ramps; WCAG 1.4.4 |
| Line height | 16, 16, 20, 20, 24, 32 in the same order; 18 for 12 px text that wraps; code 12 on 16; a document preview at 1.6 | 1.25-1.45 for controls, 1.45-1.6 for reading |
| Weight | 400, 500, 600; the wordmark and emphasis in Markdown use 700 | |
| Spacing | 2, 4, 6, 8, 12, 16, 20, 24, 32 | Fluent 2, Primer |
| Radius | 4, 6, 8, 12 (popovers, dialogs, composer), pill; nested = outer minus gap, at least 4 | |
| Icon | 12 (11 px text), 14 (12, 13), 16 (13, 14), 20 (18) | |
| Control height | 24, 28, 32; 20 only inside a control; pointer target at least 24 | WCAG 2.5.8 |
| Row | 24, 28 or 32 for one line, 44 for two lines; a session in the sidebar 32, as navigation; 56 for a settings row | |
| Line length | help and dialogs 448 px at 12 px text, chat 600 px at 13 px text | WCAG 1.4.8 |

Two lines that belong together (title and detail) have no gap: the line boxes carry the air. Borders are painted inside a box and take no layout space.

### Reading lines

Wrapped text needs more air than a label (1.45 to 1.6, WCAG 1.4.12 asks that 1.5 works). 11 on 16 and 13 on 20 are inside that range; 12 on 16 is 1.33. Wrapped 12 px text therefore has a line of 18 (1.5). 20 would keep the 4 px grid but is 1.67, outside the range; with 18 an even number of lines is still on the grid. One line keeps 16, so a row with a short description has the height of its neighbours. `reading_line` and `reading_height` decide by the number of lines. Text of 14 px keeps 20 (1.43): it is used for titles and page subtitles of a line or two.

### Line length

The caps grow with the text size (`help_measure`, `prose_measure`). Measured with the bundled faces: help holds 79 Latin or 40 Hangul characters, chat 98 Latin or 50 Hangul. Code, tables and document previews use the full column. `wrap_help` also avoids a last line of one word when a slightly narrower column does so without another line. Japanese and Chinese lines are filled between characters, since those scripts have no spaces; Korean breaks at its spaces.

## States

Each state is defined once; a view picks a component and does not paint its own. Hover and press answer only on a control: `El::control()`, which `button()` and the shared widgets set. A pane, a dialog, a menu surface, a scrim or a field takes presses too, to move the focus or to close something, and shows nothing. That is the default. `pressables.rs` holds every press target of every scene against it: a control role without the mark fails, and so does a container with it.

| State | Look | Defined in |
| --- | --- | --- |
| Hover | foreground wash: 7 % on controls (`ALPHA_HOVER`), 3 % on quiet rows (`state_hover`); fades in 150 ms | `view/theme.rs`, `theme_tokens_scale.rs` and `lumen_ui::transitions` |
| Pressed | 12 % layer in the ink that contrasts with the fill, and an edge of at least 3:1; appears in the frame of the press, fades out like hover | `crates/ui/src/runtime/press.rs` |
| Focus-visible | focus ring for keyboard focus | the runtime |
| Disabled | `Pressable` dims the control and takes its handler | `view/widgets/press.rs` |
| Selected | `selected` fill and, where the role has one, the checked or selected state for assistive technology | `view/theme.rs` |

The scenes `pressed-button`, `pressed-row` and their `light-` variants draw the state; `pressed-chat` holds the pointer on the empty transcript, which stays as it is.

## Guard

`apps/lumen/src/view/tests/token_sizes.rs` scans all view code, the shared widgets included, and fails on a size outside the scale. Each kind has its own list: text, line, space, radius, icon and height. The scanner evaluates numbers, tokens and simple sums and products of them (`SPACE_MD + 1.0`), follows constants and `let` values of any name into the call that uses them, looks into both arms of an `if`, and reads struct fields named after a size. A sum of tokens alone is a composition and may be any height; heights of 44 or more that hold a number must sit on the 4 px grid. It reports nothing today and has no baseline.

It does not see a value that passes through a function, a name from another view file, or a width. Two tests measure the drawn result instead: `layout_geometry.rs` (gaps and insets) and `fit_audit.rs` (text sizes). `layout_allow.txt` and `token_ratchet.txt` only shrink.

Exceptions, each marked `token-ignore` with its reason or listed in the guard:

| Where | Value | Reason |
| --- | --- | --- |
| `widgets/segmented.rs` | 3 | the ring around a switch thumb: a 20 track less a 14 thumb, halved |
| `widgets/marks.rs` | 11, 3 | a glyph of nine dots, drawn from boxes |
| `settings/surface_tiles.rs`, `shell/pet.rs` | any | miniature drawings of the app and the pet; text of 10 px is accepted only under the keys of the miniatures |
| `chat/landing.rs` | 80 | the logo |
| `shell/metrics.rs` | 44 | room for the macOS window buttons |
| window header and tab strip | 36 | the macOS window buttons are centred on it |
| window buttons | 12 | the size the platform draws |
| `HAIRLINE` | 1 | rules and borders |
| composer field | 7 | 6 and the 1 px border of its card |

## Before and after

Distinct values in the source, test code excluded, each with its number of uses. Before is main at `866e1227f`. Both columns come from one counter that reads the arguments of the calls that set a size and resolves constants; a value from a function or a local variable is not counted.

| Kind | Before | After |
| --- | --- | --- |
| text size | 19: 9 (8), 9.5 (1), 10 (121), 10.5 (2), 10.8 (2), 11 (608), 11.5 (200), 12 (1044), 12.5 (118), 13 (460), 14 (91), 15 (7), 16 (6), 18 (42), 20 (6), 22 (1), 24 (4), 26 (1), 28 (2) | 11: 9 (8), 9.5 (1), 10 (11), 10.5 (2), 10.8 (2), 11 (725), 12 (1353), 13 (461), 14 (100), 18 (52), 24 (8) |
| line height of a label | 17: 12 (2), 13 (1), 14 (15), 15 (51), 16 (272), 16.5 (1), 17 (63), 17.875 (1), 18 (129), 19 (3), 20 (79), 21 (3), 22 (6), 24 (3), 26 (1), 28 (3), 32 (3) | 8: 12 (2), 13 (1), 14 (7), 15 (1), 16 (160), 20 (73), 24 (1), 32 (3) |
| gap | 17: -4 (1), 1 (19), 2 (69), 3 (9), 4 (187), 5 (4), 6 (205), 7 (2), 8 (350), 10 (65), 12 (58), 14 (8), 16 (9), 20 (1), 24 (1), 28 (1), 32 (1) | 11: -4 (1), 1 (7), 2 (32), 4 (265), 6 (168), 8 (422), 12 (67), 16 (17), 20 (1), 24 (2), 32 (1) |
| padding | 31: 1 (40), 2 (56), 3 (10), 4 (173), 5 (18), 6 (127), 7 (12), 8 (384), 9 (8), 10 (140), 11 (4), 12 (238), 13 (9), 14 (34), 15 (4), 16 (72), 17 (1), 18 (6), 19 (1), 20 (42), 21 (3), 22 (4), 24 (21), 25 (1), 28 (5), 30 (1), 32 (2), 36 (1), 40 (1), 44 (1), 64 (1) | 20: 1 (39), 2 (53), 3 (2), 4 (203), 6 (117), 7 (1), 8 (547), 9 (1), 12 (289), 13 (1), 16 (80), 17 (1), 20 (45), 24 (32), 28 (1), 32 (2), 36 (1), 40 (1), 44 (1), 64 (1) |
| radius | 15: 1 (3), 1.5 (1), 2 (25), 3 (38), 4 (70), 6 (201), 7 (2), 8 (333), 10 (85), 11 (3), 12 (12), 14 (7), 18 (4), 24 (1), 999 (4) | 5: 4 (138), 6 (201), 8 (414), 12 (26), 999 (13) |
| icon size | 13: 8 (3), 10 (16), 12 (88), 13 (1), 14 (164), 15 (1), 16 (50), 18 (4), 20 (13), 24 (1), 32 (1), 34 (2), 80 (1) | 6: 12 (107), 14 (164), 16 (56), 20 (15), 32 (2), 80 (1) |
| control, row or line height, 16 to 72 | 47: 16 (464), 17 (53), 18 (163), 18.5 (2), 19 (8), 19.5 (1), 20 (175), 21 (5), 22 (39), 23 (2), 24 (282), 25 (4), 26 (79), 27 (5), 28 (167), 30 (46), 31 (1), 32 (125), 33 (3), 34 (41), 35 (10), 36 (50), 37 (3), 38 (17), 39 (3), 40 (35), 41 (2), 42 (3), 44 (32), 45 (3), 46 (6), 48 (12), 50 (1), 51 (4), 52 (17), 53 (2), 54 (6), 56 (13), 57 (1), 58 (5), 60 (11), 62 (2), 64 (7), 68 (7), 70 (4), 71 (1), 72 (2) | 28: 16 (699), 17 (1), 20 (243), 22 (3), 24 (381), 26 (1), 27 (2), 28 (211), 30 (2), 31 (4), 32 (220), 33 (1), 36 (29), 38 (1), 40 (6), 42 (2), 43 (2), 44 (73), 45 (1), 48 (18), 51 (1), 52 (21), 55 (1), 56 (22), 60 (10), 64 (10), 68 (11), 72 (6) |

Values after the change that are not on the scale are in the exceptions above, or are sums of steps and a hairline: a 32 bar less its 1 px rule is 31, and a 12 padding beside a 1 px border is 13.

In the rendered scenes 95.1 % of the vertical gaps between boxes (8776 of 9231) are multiples of 4 px; before it was 78.0 % (7751 of 9941). This was measured before wrapped 12 px text went from 16 to 18 px lines, which takes an odd number of lines off the grid by 2 px.
