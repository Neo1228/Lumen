# Size scale

Tokens live in `crates/ui/src/scale.rs` (`lumen_ui::scale`); the views read them through `view/theme.rs`. Sizes never come from a literal in a view.

## Scale

| Kind | Values (px) | Source |
| --- | --- | --- |
| Text | 11, 12, 13, 14, 18, 24; Hangul drawn at 12 or more | Fluent 2 and Primer type ramps; WCAG 1.4.4 |
| Line height | 16, 16, 20, 20, 24, 32 in the same order; code 12 on 16; a document preview at 1.6 | 1.25-1.45 for controls, 1.45-1.6 for reading |
| Weight | 400, 500, 600; the wordmark and emphasis in Markdown use 700 | |
| Spacing | 2, 4, 6, 8, 12, 16, 20, 24, 32 | Fluent 2, Primer |
| Radius | 4, 6, 8, 12 (popovers, dialogs, composer), pill; nested = outer minus gap, at least 4 | |
| Icon | 12 (11 px text), 14 (12, 13), 16 (13, 14), 20 (18) | |
| Control height | 24, 28, 32; 20 only inside a control; pointer target at least 24 | WCAG 2.5.8 |
| Row | 24, 28 or 32 for one line, 44 for two lines; 56 for a settings row | |
| Line length | help and dialogs 448 px at 12 px text, chat 600 px at 13 px text | WCAG 1.4.8 |

Two lines that belong together (title and detail) have no gap: the line boxes carry the air. Borders are painted inside a box and take no layout space.

### Line length

The caps grow with the text size (`help_measure`, `prose_measure`). Measured with the bundled faces: help holds 79 Latin or 40 Hangul characters, chat 98 Latin or 50 Hangul. Code, tables and document previews use the full column. `wrap_help` also avoids a last line of one word when a slightly narrower column does so without another line.

## States

Each state is defined once; a view picks a component and does not paint its own.

| State | Look | Defined in |
| --- | --- | --- |
| Hover | foreground wash: 7 % on controls (`ALPHA_HOVER`), 3 % on quiet rows (`state_hover`); fades in 150 ms | `view/theme.rs`, `theme_tokens_scale.rs` and `lumen_ui::transitions` |
| Pressed | 12 % layer in the ink that contrasts with the fill, and an edge of at least 3:1; appears in the frame of the press, fades out like hover | `crates/ui/src/runtime/press.rs` |
| Focus-visible | focus ring for keyboard focus | the runtime |
| Disabled | `Pressable` dims the control and takes its handler | `view/widgets/press.rs` |
| Selected | `selected` fill and, where the role has one, the checked or selected state for assistive technology | `view/theme.rs` |

Text fields and passive roles do not show a pressed layer. The scenes `pressed-button`, `pressed-row` and their `light-` variants draw the state.

## Guard

`apps/lumen/src/view/tests/token_guard.rs` fails on a size outside the scale: text, spacing, radius, icon, height and line-height literals, and constants whose name says they are one (`_H`, `GAP`, `PAD`). Composed heights of 44 or more must sit on the 4 px grid. There is no baseline: the count of violations is zero. `layout_allow.txt` and `token_ratchet.txt` only shrink.

Exceptions, each marked `token-ignore` with its reason or listed in the guard:

| Where | Value | Reason |
| --- | --- | --- |
| `widgets/segmented.rs` | 3 | the ring around a switch thumb: a 20 track less a 14 thumb, halved |
| `widgets/marks.rs` | 11, 3 | a glyph of nine dots, drawn from boxes |
| `settings/surface_tiles.rs`, `shell/pet.rs` | any | miniature drawings of the app and the pet, not interface text |
| window header and tab strip | 36 | the macOS window buttons are centred on it |
| window buttons | 12 | the size the platform draws |
| spacing of 1 | 1 | hairlines and separators |
| `chat/landing.rs` | 80 | the logo |

## Before and after

Uses in the source, test code excluded: distinct values, then each value with its number of uses. Before is main at `866e1227f`.

| Kind | Before | After |
| --- | --- | --- |
| text size | 19: 9 (8), 9.5 (1), 10 (93), 10.5 (2), 10.8 (2), 11 (558), 11.5 (195), 12 (988), 12.5 (80), 13 (399), 14 (74), 15 (2), 16 (5), 18 (38), 20 (3), 22 (1), 24 (2), 26 (1), 28 (2) | 11: 9 (8), 9.5 (1), 10 (11), 10.5 (2), 10.8 (2), 11 (646), 12 (1261), 13 (400), 14 (102), 18 (41), 24 (6) |
| line height | 21: 1.25 (1), 1.35 (1), 1.5 (1), 1.7 (1), 12 (2), 13 (1), 14 (37), 15 (50), 16 (355), 16.5 (1), 17 (44), 17.875 (1), 18 (152), 18.5 (1), 19 (5), 20 (77), 21 (1), 22 (2), 24 (6), 28 (1), 32 (2) | 13: 1.25 (1), 1.35 (1), 1.5 (1), 1.6 (1), 12 (2), 13 (1), 14 (7), 15 (1), 16 (1903), 20 (683), 24 (7), 28 (1), 32 (3) |
| weight | 4: bold (11), medium (224), regular (21), semibold (101) | 4: bold (11), medium (224), regular (21), semibold (101) |
| gap | 17: -4 (1), 1 (19), 2 (66), 3 (9), 4 (186), 5 (4), 6 (205), 7 (2), 8 (343), 10 (59), 12 (57), 14 (8), 16 (9), 20 (1), 24 (1), 28 (1), 32 (1) | 11: -4 (1), 1 (7), 2 (29), 4 (265), 6 (168), 8 (409), 12 (66), 16 (17), 20 (1), 24 (2), 32 (1) |
| padding | 22: 1 (39), 2 (55), 3 (10), 4 (173), 5 (12), 6 (122), 7 (7), 8 (382), 9 (7), 10 (140), 11 (4), 12 (218), 13 (4), 14 (32), 15 (2), 16 (71), 18 (6), 20 (41), 22 (4), 24 (21), 28 (5), 32 (1) | 11: 1 (38), 2 (52), 3 (2), 4 (201), 6 (112), 8 (541), 12 (267), 16 (80), 20 (41), 24 (32), 32 (1) |
| radius | 14: 1 (2), 1.5 (1), 2 (25), 3 (38), 4 (70), 6 (200), 8 (333), 9 (1), 10 (84), 11 (1), 12 (11), 14 (6), 18 (4), 24 (1) | 4: 4 (137), 6 (200), 8 (415), 12 (24) |
| icon size | 13: 8 (3), 10 (34), 11 (7), 12 (192), 13 (15), 14 (319), 15 (4), 16 (105), 18 (6), 20 (29), 24 (3), 32 (2), 80 (1) | 5: 12 (303), 14 (424), 16 (157), 20 (46), 80 (1) |
| control/row height | 46: 16 (418), 17 (32), 18 (151), 18.5 (1), 19 (5), 20 (173), 21 (4), 22 (49), 23 (2), 24 (326), 25 (6), 26 (99), 27 (5), 28 (217), 30 (56), 32 (169), 33 (1), 34 (56), 35 (5), 36 (68), 37 (3), 38 (23), 39 (1), 40 (38), 41 (5), 42 (6), 44 (39), 45 (5), 46 (10), 48 (16), 49 (1), 50 (2), 51 (5), 52 (25), 54 (11), 56 (15), 57 (3), 58 (8), 59 (1), 60 (14), 61 (1), 62 (4), 64 (10), 68 (10), 70 (5), 72 (2) | 20: 16 (667), 17 (1), 20 (230), 22 (4), 24 (457), 26 (1), 27 (1), 28 (271), 30 (1), 32 (298), 40 (1), 44 (102), 45 (1), 48 (23), 52 (19), 56 (33), 60 (14), 64 (14), 68 (11), 72 (7) |
| border width | 4: 1 (367), 1.5 (6), 2 (6), 3 (2) | 4: 1 (367), 1.5 (6), 2 (6), 3 (2) |

The values left in "text size", "line height" and "control/row height" that are not on the scale (9 to 10.8, 12 to 15, 17, 22, 26, 27, 30, 45) are in the drawings above, are the thumb of the effort slider (22, `pickers/model_footer.rs`), or are sums of a step and a hairline (45 is a 44 row and its separator). Ratios in "line height" multiply the text size.

In the rendered scenes 95.1 % of the vertical gaps between boxes (8582 of 9026) are multiples of 4 px; before it was 78.0 % (7751 of 9941).
