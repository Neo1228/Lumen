# Colour

Lumen's palette, in dark and light. The code is `apps/lumen/src/theme_tokens_palette.rs`; the tests in `apps/lumen/src/theme_tokens_pairs_tests.rs` compute every pair below and fail under its limit.

## Method

1. **Space.** Colours are stated in OKLCH ([Björn Ottosson, Oklab](https://bottosson.github.io/posts/oklab/); [CSS Color 4](https://www.w3.org/TR/css-color-4/#ok-lab)): equal lightness steps look equal, and a hue stays the same hue when its lightness changes. A colour outside sRGB loses chroma in steps of 0.002 until it fits.
2. **The mark.** The Lumen mark is one ink: `#303030` on light (`assets/lumen-mark.svg`) and `#e6e6e6` on dark (`assets/lumen-mark-dark.svg`, and the app icon on its `#17171a` tile). It has no hue (chroma 0). The accent (primary action and focus ring) is that ink, unchanged, so the product looks like its mark.
3. **Neutrals.** A mark without a hue gives none to take, so the neutrals use the grey the project's site already sets beside the mark (`website/src/styles/custom.css`, "Neutral accent, matching the app and its mark"): hue 286, at chroma 0.006.
4. **Steps.** Each theme has eleven lightness steps. Roles map to steps as in the [Radix scale](https://www.radix-ui.com/colors/docs/palette-composition/understanding-the-scale) (backgrounds, component fills, selected, borders, text). The selected fill sits at the lightness of the mark's ink in the other theme (0.31 dark, 0.925 light). The steps that have to separate from something are not chosen: their lightness is the first value in steps of 0.001 that meets the ratio named.
5. **Contrast.** [WCAG 2.2](https://www.w3.org/TR/WCAG22/): 4.5:1 for text (SC 1.4.3), 3:1 for icons and for what a control is recognised by (SC 1.4.11), the focus ring 3:1 against what is on both sides of it ([SC 2.4.13](https://www.w3.org/WAI/WCAG22/Understanding/focus-appearance.html)).
6. **State colours.** One hue and chroma each; per theme the lightness that gives 4.5:1 on every surface and on the colour's own 15% tint.
7. **Diff washes.** Added lines are blue-green (hue 180), removed lines red-orange (hue 35), and they differ in lightness too. Pairs that vary along blue to yellow and in lightness survive red-green colour blindness ([Okabe and Ito, Color Universal Design](https://jfly.uni-koeln.de/color/); [GitHub's colour-blind themes](https://github.blog/changelog/2021-09-29-new-themes-and-accessibility-settings/) make the same move). The gutter keeps its line numbers and the `+`/`-` counts, so colour is not the only cue.
8. **Syntax colours.** The familiar hue for each kind of token; the lightness that keeps 4.5:1 on the canvas, panels, fills and both diff washes.

Lines that only decorate (`border`, `border_raised`) are translucent washes of the text step and are not held to a contrast: the label names the control they surround. A field, a checkbox and an off switch use `border_strong`.

## Neutral steps

| Step | Dark L | Light L | Tokens | Rule |
| --- | --- | --- | --- | --- |
| 1 canvas | 0.145 | 1.000 | `surface` | |
| 2 raised | 0.205 | 1.000 | `surface_raised` | light cards are told apart by their border |
| 3 side | 0.205 | 0.985 | `surface_side` | |
| 4 frame | 0.260 | 0.970 | `surface_frame` | the work is set off from the frame |
| 5 fill | 0.240 | 0.970 | `fill` | |
| 6 selected | 0.310 | 0.925 | `selected` | lightness of the mark's ink |
| 7 field edge | 0.580 | 0.609 | `border_strong` | 3:1 on every step above |
| 8 faint text | 0.725 | 0.484 | `text_subtle` | 4.5:1 on a selected row under the pointer |
| 9 secondary text | 0.770 | 0.445 | `text_muted` | 5.4:1 on the same |
| 10 running text | 0.885 | 0.300 | `text_body` | |
| 11 text | 0.955 | 0.180 | `text` | |

## Hues

| Token | Hue | Chroma | Dark L | Light L |
| --- | --- | --- | --- | --- |
| `danger` | 25 | 0.17 | 0.697 | 0.517 |
| `success` | 150 | 0.14 | 0.679 | 0.490 |
| `warning` | 75 | 0.14 | 0.683 | 0.513 |
| `info` | 255 | 0.15 | 0.679 | 0.511 |
| `important` | 300 | 0.15 | 0.691 | 0.525 |
| `diff_added` (18% dark, 16% light) | 180 | 0.14 | 0.800 | 0.700 |
| `diff_removed` (same) | 35 | 0.17 | 0.600 | 0.500 |
| `code_keyword` | 255 | 0.13 | 0.700 | 0.493 |
| `code_string` | 45 | 0.11 | 0.710 | 0.501 |
| `code_number` | 135 | 0.09 | 0.692 | 0.482 |
| `code_comment` | 140 | 0.05 | 0.694 | 0.485 |
| `code_function` | 95 | 0.10 | 0.700 | 0.491 |
| `code_control` | 330 | 0.13 | 0.716 | 0.508 |
| `code_variable` | 235 | 0.09 | 0.694 | 0.488 |
| `code_constant` | 250 | 0.13 | 0.698 | 0.492 |
| `code_type` | 180 | 0.10 | 0.687 | 0.481 |

## Red-green colour blindness

The two diff washes over the canvas, passed through the deuteranopia and protanopia matrices of [Machado, Oliveira and Fernandes 2009](https://doi.org/10.1109/TVCG.2009.113) at severity 1.0 (applied to linear RGB), then compared by distance in Oklab. Larger is easier to tell apart.

| Theme | Vision | Before | After |
| --- | --- | --- | --- |
| dark | normal | 0.056 | 0.089 |
| dark | deutan | 0.027 | 0.052 |
| dark | protan | 0.048 | 0.081 |
| light | normal | 0.032 | 0.059 |
| light | deutan | 0.011 | 0.034 |
| light | protan | 0.023 | 0.050 |

## Theme files

A theme file without `"version"` was written for the names in the left column below. Lumen reads each such key as the token that took over its role (`theme_tokens_legacy.rs`); keys of removed tokens are ignored, as unknown keys always were. Where several old keys joined one token and a file sets more than one, the order of that table decides. `accent` in such a file still means the selected fill. A file with `"version": 2` uses the token names; schemes imported now are written that way. Terminal sections and imported terminal schemes are unchanged.

## Old and new values

Old values are those of the release before this palette; a percentage is the opacity.

| Old token | Token | Old dark | New dark | Old light | New light |
| --- | --- | --- | --- | --- | --- |
| `background` | `surface` | `#0a0a0a` | `#0a0a0d` | `#ffffff` | `#ffffff` |
| `foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#0a0a0a` | `#111114` |
| `card` | `surface_raised` | `#171717` | `#17171a` | `#ffffff` | `#ffffff` |
| `popover` | `surface_raised` | `#171717` | `#17171a` | `#ffffff` | `#ffffff` |
| `popover_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#0a0a0a` | `#111114` |
| `panel_surface` | `surface_raised` | `#1f1f23` | `#17171a` | `#ffffff` | `#ffffff` |
| `panel_border` | `border_raised` | `#ffffff 22%` | `#f0f0f4 16%` | `#000000 22%` | `#111114 16%` |
| `menu_border` | `border_raised` | `#ffffff 9%` | `#f0f0f4 16%` | `#000000 7%` | `#111114 16%` |
| `primary` | `accent` | `#e5e5e5` | `#e6e6e6` | `#171717` | `#303030` |
| `primary_foreground` | `on_accent` | `#171717` | `#0a0a0d` | `#fafafa` | `#ffffff` |
| `secondary` | `fill` | `#262626` | `#1f1f22` | `#f5f5f5` | `#f5f5f9` |
| `secondary_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#171717` | `#111114` |
| `muted_foreground` | `text_muted` | `#acacac` | `#b4b4b8` | `#636363` | `#535357` |
| `accent` | `selected` | `#404040` | `#303033` | `#f5f5f5` | `#e6e6ea` |
| `accent_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#171717` | `#111114` |
| `border` | `border` | `#ffffff 7%` | `#f0f0f4 8%` | `#e5e5e5` | `#111114 10%` |
| `input` | `border_strong`, `wash` | `#ffffff 15%` | `#7a7a7e` | `#e5e5e5` | `#828286` |
| `ring` | `ring` | `#737373` | `#e6e6e6` | `#737373` | `#303030` |
| `destructive` | `danger` | `#ff6568` | `#f56c66` | `#dc0013` | `#b53031` |
| `destructive_foreground` | `on_danger` | `#450a0a` | `#0a0a0d` | `#ffffff` | `#ffffff` |
| `success` | removed (nothing drew it) | `#86efac` | `-` | `#147638` | `-` |
| `warning_text` | `warning` | `#eab308` | `#cb8b13` | `#906406` | `#8a5c01` |
| `sidebar` | `surface_side` | `#171717` | `#17171a` | `#fafafa` | `#fafafe` |
| `sidebar_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#0a0a0a` | `#111114` |
| `sidebar_border` | `border` | `#ffffff 7%` | `#f0f0f4 8%` | `#e5e5e5` | `#111114 10%` |
| `sidebar_accent` | `fill` | `#262626` | `#1f1f22` | `#f5f5f5` | `#f5f5f9` |
| `sidebar_ring` | `ring` | `#525252` | `#e6e6e6` | `#737373` | `#303030` |
| `callout_note` | `info` | `#4493f8` | `#529af2` | `#0969da` | `#1b65b9` |
| `callout_important` | `important` | `#ab7df8` | `#ab84ea` | `#8250df` | `#7951b3` |
| `editor_surface` | `surface` | `#1e1e1e` | `#0a0a0d` | `#ffffff` | `#ffffff` |
| `floating_border` | `border_raised` | `#ffffff 14%` | `#f0f0f4 16%` | `#000000 14%` | `#111114 16%` |
| `menu_separator` | `border` | `#ffffff 10%` | `#f0f0f4 8%` | `#000000 7%` | `#111114 10%` |
| `dialog_surface` | `surface_raised` | `#171717` | `#17171a` | `#ffffff` | `#ffffff` |
| `worktree_sidebar` | `surface_frame` | `#2a2a2a` | `#242427` | `#f5f5f5` | `#f5f5f9` |
| `worktree_sidebar_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#0a0a0a` | `#111114` |
| `worktree_sidebar_accent` | `selected` | `#353535` | `#303033` | `#eaeaea` | `#e6e6ea` |
| `worktree_sidebar_accent_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#171717` | `#111114` |
| `worktree_sidebar_border` | `border` | `#ffffff 7%` | `#f0f0f4 8%` | `#e5e5e5` | `#111114 10%` |
| `worktree_sidebar_ring` | `ring` | `#737373` | `#e6e6e6` | `#737373` | `#303030` |
| `worktree_sidebar_section_divider` | `border_raised` | `#ffffff 14%` | `#f0f0f4 16%` | `#d4d4d8` | `#111114 16%` |
| `shell_frame` | `surface_frame` | `#2a2a2a` | `#242427` | `#f5f5f5` | `#f5f5f9` |
| `split_divider` | `border_strong` | `#71717a` | `#7a7a7e` | `#868690` | `#828286` |
| `split_divider_hover` | `ring` | `#a1a1aa` | `#e6e6e6` | `#71717a` | `#303030` |
| `control_off` | `border_strong` | `#808080` | `#7a7a7e` | `#808080` | `#828286` |
| `tab_hover` | `hover` | `#f0f0f0 6%` | `#f0f0f4 6%` | `#0a0a0a 5%` | `#111114 6%` |
| `tab_inactive_foreground` | `text_muted` | `#acacac` | `#b4b4b8` | `#636363` | `#535357` |
| `tab_active_foreground` | `text` | `#f0f0f0` | `#f0f0f4` | `#0a0a0a` | `#111114` |
| `tab_strip_divider` | `border_raised` | `#ffffff 16%` | `#f0f0f4 16%` | `#e5e5e5` | `#111114 16%` |
| `explorer_selected` | `selected` | `#404040 70%` | `#303033` | `#e2e2e2` | `#e6e6ea` |
| `explorer_hover` | `fill` | `#404040 80%` | `#1f1f22` | `#dedede` | `#f5f5f9` |
| `chat_canvas` | `surface` | `#151515` | `#0a0a0d` | `#ffffff` | `#ffffff` |
| `chat_sheet` | `surface` | `#1c1c1c` | `#0a0a0d` | `#ffffff` | `#ffffff` |
| `chat_foreground` | `text_body` | `#d6d6d6` | `#d8d8dd` | `#272727` | `#2d2d31` |
| `chat_foreground_strong` | `text` | `#ececec` | `#f0f0f4` | `#0f0f0f` | `#111114` |
| `chat_foreground_faint` | `text_subtle` | `#929292` | `#a6a6aa` | `#636363` | `#5e5e62` |
| `chat_hint` | `text_subtle` | `#696969` | `#a6a6aa` | `#8f8f8f` | `#5e5e62` |
| `chat_selection` | `selected` | `#284770` | `#303033` | `#b5d2f4` | `#e6e6ea` |
| `chat_user_surface` | `fill` | `#242424` | `#1f1f22` | `#f5f5f5` | `#f5f5f9` |
| `chat_user_border` | `border` | `#f0f0f0 6%` | `#f0f0f4 8%` | `#0a0a0a 7%` | `#111114 10%` |
| `chat_code_surface` | `surface_side` | `#1d1d1d` | `#17171a` | `#fafafa` | `#fafafe` |
| `chat_code_foreground` | `text_body` | `#cfcfcf` | `#d8d8dd` | `#2f2f2f` | `#2d2d31` |
| `chat_code_border` | `border` | `#f0f0f0 7%` | `#f0f0f4 8%` | `#0a0a0a 7%` | `#111114 10%` |
| `chat_inline_code_surface` | `fill` | `#222222` | `#1f1f22` | `#f5f5f5` | `#f5f5f9` |
| `chat_inline_code_border` | `border` | `#323232` | `#f0f0f4 8%` | `#e0e0e0` | `#111114 10%` |
| `chat_composer_surface` | `surface_raised` | `#1e1e1e` | `#17171a` | `#ffffff` | `#ffffff` |
| `chat_composer_border` | `border_strong` | `#f0f0f0 19%` | `#7a7a7e` | `#0a0a0a 19%` | `#828286` |
| `chat_focus_ring` | `ring` | `#828282` | `#e6e6e6` | `#848484` | `#303030` |
| `chat_unread` | `info` | `#78aff6` | `#529af2` | `#094c9c` | `#1b65b9` |
| `diff_added_background` | `diff_added` | `#81b88b 16%` | `#23dbc1 18%` | `#587c0c 13%` | `#08b7a1 16%` |
| `diff_added_gutter` | removed (nothing drew it) | `#81b88b 30%` | `-` | `#587c0c 26%` | `-` |
| `diff_added_emphasis` | removed (nothing drew it) | `#81b88b 20%` | `-` | `#587c0c 15%` | `-` |
| `diff_removed_background` | `diff_removed` | `#c74e39 18%` | `#d25030 18%` | `#ad0707 11%` | `#af2f09 16%` |
| `diff_removed_gutter` | removed (nothing drew it) | `#c74e39 32%` | `-` | `#ad0707 22%` | `-` |
| `diff_removed_emphasis` | removed (nothing drew it) | `#c74e39 20%` | `-` | `#ad0707 15%` | `-` |
| `search_match` | removed (nothing drew it) | `#facc15` | `-` | `#facc15` | `-` |
| `search_match_active` | removed (nothing drew it) | `#fb923c` | `-` | `#fb923c` | `-` |
| `code_keyword` | removed (nothing drew it) | `#569cd6` | `-` | `#0000ff` | `-` |
| `code_string` | removed (nothing drew it) | `#ce9178` | `-` | `#a31515` | `-` |
| `code_number` | removed (nothing drew it) | `#b5cea8` | `-` | `#0a6b47` | `-` |
| `code_comment` | removed (nothing drew it) | `#6a9955` | `-` | `#006d00` | `-` |
| `code_function` | removed (nothing drew it) | `#dcdcaa` | `-` | `#745a22` | `-` |
| `terminal_background` | removed (nothing drew it) | `#282c34` | `-` | `#ffffff` | `-` |
| `terminal_foreground` | `text` | `#ffffff` | `#f0f0f4` | `#2e3434` | `#111114` |
| `code_control` (was a literal in `view/theme.rs`) | `code_control` | `#c586c0` | `#d184ca` | `#a100ca` | `#8d4688` |
| `code_variable` (was a literal in `view/theme.rs`) | `code_variable` | `#9cdcfe` | `#61a6cd` | `#001080` | `#1f678b` |
| `code_constant` (was a literal in `view/theme.rs`) | `code_constant` | `#4fc1ff` | `#59a3eb` | `#0064ad` | `#1363a7` |
| `code_type` (was a literal in `view/theme.rs`) | `code_type` | `#4ec9b0` | `#46af9d` | `#1d647a` | `#056d60` |

## Every pair

| Pair | Limit | Dark | Light |
| --- | --- | --- | --- |
| text on surface | 4.5 | 17.39 | 18.85 |
| text_body on surface | 4.5 | 13.92 | 13.71 |
| text_muted on surface | 4.5 | 9.57 | 7.66 |
| text_subtle on surface | 4.5 | 8.15 | 6.45 |
| danger on surface | 4.5 | 6.80 | 6.12 |
| success on surface | 4.5 | 7.27 | 5.91 |
| warning on surface | 4.5 | 6.82 | 5.81 |
| info on surface | 4.5 | 6.84 | 5.82 |
| important on surface | 4.5 | 6.80 | 5.77 |
| text on surface under hover | 4.5 | 15.59 | 16.69 |
| text_body on surface under hover | 4.5 | 12.47 | 12.14 |
| text_muted on surface under hover | 4.5 | 8.57 | 6.78 |
| text_subtle on surface under hover | 4.5 | 7.30 | 5.71 |
| border_strong beside surface | 3 | 4.63 | 3.83 |
| ring beside surface | 3 | 15.84 | 13.20 |
| accent beside surface | 3 | 15.84 | 13.20 |
| text on surface_raised | 4.5 | 15.74 | 18.85 |
| text_body on surface_raised | 4.5 | 12.60 | 13.71 |
| text_muted on surface_raised | 4.5 | 8.66 | 7.66 |
| text_subtle on surface_raised | 4.5 | 7.37 | 6.45 |
| danger on surface_raised | 4.5 | 6.15 | 6.12 |
| success on surface_raised | 4.5 | 6.58 | 5.91 |
| warning on surface_raised | 4.5 | 6.17 | 5.81 |
| info on surface_raised | 4.5 | 6.19 | 5.82 |
| important on surface_raised | 4.5 | 6.15 | 5.77 |
| text on surface_raised under hover | 4.5 | 13.62 | 16.69 |
| text_body on surface_raised under hover | 4.5 | 10.90 | 12.14 |
| text_muted on surface_raised under hover | 4.5 | 7.49 | 6.78 |
| text_subtle on surface_raised under hover | 4.5 | 6.38 | 5.71 |
| border_strong beside surface_raised | 3 | 4.18 | 3.83 |
| ring beside surface_raised | 3 | 14.33 | 13.20 |
| accent beside surface_raised | 3 | 14.33 | 13.20 |
| text on surface_side | 4.5 | 15.74 | 18.10 |
| text_body on surface_side | 4.5 | 12.60 | 13.17 |
| text_muted on surface_side | 4.5 | 8.66 | 7.35 |
| text_subtle on surface_side | 4.5 | 7.37 | 6.20 |
| danger on surface_side | 4.5 | 6.15 | 5.88 |
| success on surface_side | 4.5 | 6.58 | 5.68 |
| warning on surface_side | 4.5 | 6.17 | 5.58 |
| info on surface_side | 4.5 | 6.19 | 5.59 |
| important on surface_side | 4.5 | 6.15 | 5.54 |
| text on surface_side under hover | 4.5 | 13.62 | 16.00 |
| text_body on surface_side under hover | 4.5 | 10.90 | 11.64 |
| text_muted on surface_side under hover | 4.5 | 7.49 | 6.50 |
| text_subtle on surface_side under hover | 4.5 | 6.38 | 5.48 |
| border_strong beside surface_side | 3 | 4.18 | 3.68 |
| ring beside surface_side | 3 | 14.33 | 12.68 |
| accent beside surface_side | 3 | 14.33 | 12.68 |
| text on surface_frame | 4.5 | 13.62 | 17.33 |
| text_body on surface_frame | 4.5 | 10.90 | 12.61 |
| text_muted on surface_frame | 4.5 | 7.49 | 7.04 |
| text_subtle on surface_frame | 4.5 | 6.38 | 5.94 |
| danger on surface_frame | 4.5 | 5.32 | 5.63 |
| success on surface_frame | 4.5 | 5.69 | 5.44 |
| warning on surface_frame | 4.5 | 5.34 | 5.35 |
| info on surface_frame | 4.5 | 5.35 | 5.35 |
| important on surface_frame | 4.5 | 5.32 | 5.30 |
| text on surface_frame under hover | 4.5 | 11.57 | 15.42 |
| text_body on surface_frame under hover | 4.5 | 9.26 | 11.22 |
| text_muted on surface_frame under hover | 4.5 | 6.37 | 6.27 |
| text_subtle on surface_frame under hover | 4.5 | 5.42 | 5.28 |
| border_strong beside surface_frame | 3 | 3.62 | 3.52 |
| ring beside surface_frame | 3 | 12.40 | 12.14 |
| accent beside surface_frame | 3 | 12.40 | 12.14 |
| text on fill | 4.5 | 14.46 | 17.33 |
| text_body on fill | 4.5 | 11.58 | 12.61 |
| text_muted on fill | 4.5 | 7.95 | 7.04 |
| text_subtle on fill | 4.5 | 6.78 | 5.94 |
| danger on fill | 4.5 | 5.65 | 5.63 |
| success on fill | 4.5 | 6.05 | 5.44 |
| warning on fill | 4.5 | 5.67 | 5.35 |
| info on fill | 4.5 | 5.69 | 5.35 |
| important on fill | 4.5 | 5.65 | 5.30 |
| text on fill under hover | 4.5 | 12.42 | 15.42 |
| text_body on fill under hover | 4.5 | 9.94 | 11.22 |
| text_muted on fill under hover | 4.5 | 6.83 | 6.27 |
| text_subtle on fill under hover | 4.5 | 5.82 | 5.28 |
| border_strong beside fill | 3 | 3.85 | 3.52 |
| ring beside fill | 3 | 13.17 | 12.14 |
| accent beside fill | 3 | 13.17 | 12.14 |
| text on selected | 4.5 | 11.57 | 15.14 |
| text_body on selected | 4.5 | 9.26 | 11.02 |
| text_muted on selected | 4.5 | 6.37 | 6.15 |
| text_subtle on selected | 4.5 | 5.42 | 5.19 |
| danger on selected | 4.5 | 4.52 | 4.92 |
| success on selected | 4.5 | 4.84 | 4.75 |
| warning on selected | 4.5 | 4.54 | 4.67 |
| info on selected | 4.5 | 4.55 | 4.68 |
| important on selected | 4.5 | 4.52 | 4.63 |
| text on selected under hover | 4.5 | 9.82 | 13.39 |
| text_body on selected under hover | 4.5 | 7.86 | 9.74 |
| text_muted on selected under hover | 4.5 | 5.40 | 5.44 |
| text_subtle on selected under hover | 4.5 | 4.60 | 4.59 |
| border_strong beside selected | 3 | 3.08 | 3.08 |
| ring beside selected | 3 | 10.54 | 10.60 |
| accent beside selected | 3 | 10.54 | 10.60 |
| text on wash over surface | 4.5 | 12.25 | 15.24 |
| text_muted on wash over surface | 4.5 | 6.74 | 6.19 |
| danger on its tint over surface | 4.5 | 5.70 | 4.83 |
| success on its tint over surface | 4.5 | 6.01 | 4.73 |
| warning on its tint over surface | 4.5 | 5.71 | 4.73 |
| info on its tint over surface | 4.5 | 5.72 | 4.69 |
| important on its tint over surface | 4.5 | 5.67 | 4.68 |
| text on diff_added over surface | 4.5 | 12.48 | 16.13 |
| text_body on diff_added over surface | 4.5 | 9.98 | 11.73 |
| success on diff_added over surface | 4.5 | 5.22 | 5.06 |
| code_keyword on diff_added over surface | 4.5 | 5.32 | 5.35 |
| code_string on diff_added over surface | 4.5 | 5.31 | 5.34 |
| code_number on diff_added over surface | 4.5 | 5.33 | 5.39 |
| code_comment on diff_added over surface | 4.5 | 5.31 | 5.37 |
| code_function on diff_added over surface | 4.5 | 5.34 | 5.34 |
| code_control on diff_added over surface | 4.5 | 5.31 | 5.34 |
| code_variable on diff_added over surface | 4.5 | 5.30 | 5.33 |
| code_constant on diff_added over surface | 4.5 | 5.31 | 5.33 |
| code_type on diff_added over surface | 4.5 | 5.32 | 5.34 |
| text on diff_removed over surface | 4.5 | 14.80 | 14.55 |
| text_body on diff_removed over surface | 4.5 | 11.85 | 10.58 |
| danger on diff_removed over surface | 4.5 | 5.78 | 4.72 |
| code_keyword on diff_removed over surface | 4.5 | 6.31 | 4.82 |
| code_string on diff_removed over surface | 4.5 | 6.30 | 4.82 |
| code_number on diff_removed over surface | 4.5 | 6.32 | 4.86 |
| code_comment on diff_removed over surface | 4.5 | 6.30 | 4.85 |
| code_function on diff_removed over surface | 4.5 | 6.33 | 4.81 |
| code_control on diff_removed over surface | 4.5 | 6.30 | 4.82 |
| code_variable on diff_removed over surface | 4.5 | 6.28 | 4.81 |
| code_constant on diff_removed over surface | 4.5 | 6.30 | 4.81 |
| code_type on diff_removed over surface | 4.5 | 6.31 | 4.82 |
| text on wash over surface_raised | 4.5 | 10.44 | 15.24 |
| text_muted on wash over surface_raised | 4.5 | 5.74 | 6.19 |
| danger on its tint over surface_raised | 4.5 | 4.99 | 4.83 |
| success on its tint over surface_raised | 4.5 | 5.23 | 4.73 |
| warning on its tint over surface_raised | 4.5 | 4.98 | 4.73 |
| info on its tint over surface_raised | 4.5 | 4.95 | 4.69 |
| important on its tint over surface_raised | 4.5 | 4.94 | 4.68 |
| text on diff_added over surface_raised | 4.5 | 10.84 | 16.13 |
| text_body on diff_added over surface_raised | 4.5 | 8.68 | 11.73 |
| success on diff_added over surface_raised | 4.5 | 4.53 | 5.06 |
| code_keyword on diff_added over surface_raised | 4.5 | 4.62 | 5.35 |
| code_string on diff_added over surface_raised | 4.5 | 4.62 | 5.34 |
| code_number on diff_added over surface_raised | 4.5 | 4.63 | 5.39 |
| code_comment on diff_added over surface_raised | 4.5 | 4.62 | 5.37 |
| code_function on diff_added over surface_raised | 4.5 | 4.64 | 5.34 |
| code_control on diff_added over surface_raised | 4.5 | 4.62 | 5.34 |
| code_variable on diff_added over surface_raised | 4.5 | 4.60 | 5.33 |
| code_constant on diff_added over surface_raised | 4.5 | 4.62 | 5.33 |
| code_type on diff_added over surface_raised | 4.5 | 4.62 | 5.34 |
| text on diff_removed over surface_raised | 4.5 | 13.10 | 14.55 |
| text_body on diff_removed over surface_raised | 4.5 | 10.48 | 10.58 |
| danger on diff_removed over surface_raised | 4.5 | 5.12 | 4.72 |
| code_keyword on diff_removed over surface_raised | 4.5 | 5.58 | 4.82 |
| code_string on diff_removed over surface_raised | 4.5 | 5.58 | 4.82 |
| code_number on diff_removed over surface_raised | 4.5 | 5.59 | 4.86 |
| code_comment on diff_removed over surface_raised | 4.5 | 5.58 | 4.85 |
| code_function on diff_removed over surface_raised | 4.5 | 5.60 | 4.81 |
| code_control on diff_removed over surface_raised | 4.5 | 5.58 | 4.82 |
| code_variable on diff_removed over surface_raised | 4.5 | 5.56 | 4.81 |
| code_constant on diff_removed over surface_raised | 4.5 | 5.58 | 4.81 |
| code_type on diff_removed over surface_raised | 4.5 | 5.59 | 4.82 |
| text on wash over surface_side | 4.5 | 10.44 | 14.59 |
| text_muted on wash over surface_side | 4.5 | 5.74 | 5.93 |
| danger on its tint over surface_side | 4.5 | 4.99 | 4.66 |
| success on its tint over surface_side | 4.5 | 5.23 | 4.57 |
| warning on its tint over surface_side | 4.5 | 4.98 | 4.52 |
| info on its tint over surface_side | 4.5 | 4.95 | 4.53 |
| important on its tint over surface_side | 4.5 | 4.94 | 4.52 |
| text on diff_added over surface_side | 4.5 | 10.84 | 15.58 |
| text_body on diff_added over surface_side | 4.5 | 8.68 | 11.34 |
| success on diff_added over surface_side | 4.5 | 4.53 | 4.89 |
| code_keyword on diff_added over surface_side | 4.5 | 4.62 | 5.17 |
| code_string on diff_added over surface_side | 4.5 | 4.62 | 5.16 |
| code_number on diff_added over surface_side | 4.5 | 4.63 | 5.20 |
| code_comment on diff_added over surface_side | 4.5 | 4.62 | 5.19 |
| code_function on diff_added over surface_side | 4.5 | 4.64 | 5.16 |
| code_control on diff_added over surface_side | 4.5 | 4.62 | 5.16 |
| code_variable on diff_added over surface_side | 4.5 | 4.60 | 5.15 |
| code_constant on diff_added over surface_side | 4.5 | 4.62 | 5.15 |
| code_type on diff_added over surface_side | 4.5 | 4.62 | 5.16 |
| text on diff_removed over surface_side | 4.5 | 13.10 | 13.95 |
| text_body on diff_removed over surface_side | 4.5 | 10.48 | 10.15 |
| danger on diff_removed over surface_side | 4.5 | 5.12 | 4.53 |
| code_keyword on diff_removed over surface_side | 4.5 | 5.58 | 4.62 |
| code_string on diff_removed over surface_side | 4.5 | 5.58 | 4.62 |
| code_number on diff_removed over surface_side | 4.5 | 5.59 | 4.66 |
| code_comment on diff_removed over surface_side | 4.5 | 5.58 | 4.65 |
| code_function on diff_removed over surface_side | 4.5 | 5.60 | 4.62 |
| code_control on diff_removed over surface_side | 4.5 | 5.58 | 4.62 |
| code_variable on diff_removed over surface_side | 4.5 | 5.56 | 4.61 |
| code_constant on diff_removed over surface_side | 4.5 | 5.58 | 4.61 |
| code_type on diff_removed over surface_side | 4.5 | 5.59 | 4.62 |
| code_keyword on surface | 4.5 | 7.41 | 6.25 |
| code_string on surface | 4.5 | 7.41 | 6.25 |
| code_number on surface | 4.5 | 7.43 | 6.29 |
| code_comment on surface | 4.5 | 7.40 | 6.28 |
| code_function on surface | 4.5 | 7.44 | 6.24 |
| code_control on surface | 4.5 | 7.40 | 6.24 |
| code_variable on surface | 4.5 | 7.39 | 6.23 |
| code_constant on surface | 4.5 | 7.40 | 6.23 |
| code_type on surface | 4.5 | 7.42 | 6.24 |
| code_keyword on surface_raised | 4.5 | 6.71 | 6.25 |
| code_string on surface_raised | 4.5 | 6.70 | 6.25 |
| code_number on surface_raised | 4.5 | 6.72 | 6.29 |
| code_comment on surface_raised | 4.5 | 6.70 | 6.28 |
| code_function on surface_raised | 4.5 | 6.73 | 6.24 |
| code_control on surface_raised | 4.5 | 6.70 | 6.24 |
| code_variable on surface_raised | 4.5 | 6.68 | 6.23 |
| code_constant on surface_raised | 4.5 | 6.70 | 6.23 |
| code_type on surface_raised | 4.5 | 6.71 | 6.24 |
| code_keyword on surface_side | 4.5 | 6.71 | 6.00 |
| code_string on surface_side | 4.5 | 6.70 | 6.00 |
| code_number on surface_side | 4.5 | 6.72 | 6.05 |
| code_comment on surface_side | 4.5 | 6.70 | 6.03 |
| code_function on surface_side | 4.5 | 6.73 | 5.99 |
| code_control on surface_side | 4.5 | 6.70 | 6.00 |
| code_variable on surface_side | 4.5 | 6.68 | 5.98 |
| code_constant on surface_side | 4.5 | 6.70 | 5.98 |
| code_type on surface_side | 4.5 | 6.71 | 6.00 |
| code_keyword on fill | 4.5 | 6.16 | 5.74 |
| code_string on fill | 4.5 | 6.16 | 5.74 |
| code_number on fill | 4.5 | 6.18 | 5.79 |
| code_comment on fill | 4.5 | 6.16 | 5.78 |
| code_function on fill | 4.5 | 6.19 | 5.74 |
| code_control on fill | 4.5 | 6.16 | 5.74 |
| code_variable on fill | 4.5 | 6.14 | 5.73 |
| code_constant on fill | 4.5 | 6.16 | 5.73 |
| code_type on fill | 4.5 | 6.17 | 5.74 |
| on_accent on accent | 4.5 | 15.84 | 13.20 |
| on_danger on danger | 4.5 | 6.80 | 6.12 |
| ring beside border_strong | 3 | 3.43 | 3.45 |
| off switch thumb on border_strong | 3 | 4.63 | 3.83 |
| ink on a danger fill | 4.5 | 6.80 | 6.12 |
| ink on a success fill | 4.5 | 7.27 | 5.91 |
| ink on a warning fill | 4.5 | 6.82 | 5.81 |
| ink on a info fill | 4.5 | 6.84 | 5.82 |
| ink on a important fill | 4.5 | 6.80 | 5.77 |
