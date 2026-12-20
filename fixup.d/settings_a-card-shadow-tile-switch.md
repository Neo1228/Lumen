# SettingsA wave 2: card shadow, link-row icon tile, switch vertical offset (Fixup-owned files)

All three are measured against the reference at 4x (`/tmp/r30/sa2`, same-size full-frame renders,
Lumen content shifted by the fixture inset (+16, -10) logical px). The helper for the shadow
already lives in SettingsA's own `settings_a_parts/card_shadow.rs`; the edits below only call it.

Apply with `git apply` of the diff at the bottom (also at `/tmp/r30/sa2/fixup-patch.diff`).

## 1. `view/settings/rows.rs` `settings_group_cards`: `shadow-xs` under every group card
Reference `SettingsGroup.tsx:86` has `rounded-xl border border-border bg-card shadow-xs`
(`0 1px 2px 0 rgb(0 0 0 / .05)`). In the light theme it is a visible 2.5 px fade under the card
and 1.5 px at the sides (ref below the bottom border, rows of px at 4x: 245, 247, 249, 252, 253,
254; Lumen with the change: 242, 246, 249, 251, 253, 254; before: 255 all). Replace the final
`out.push(card);` by
`out.push(crate::view::settings_a_parts::card_shadow::with_shadow(card, outer_w, card_h, CARD_RADIUS_PX));`.
The wrapper has the card's exact size, the layers are absolute (no layout change, the fit audit
skips them as drop-shadow layers).

## 2. `view/settings/link_row.rs`: icon tile colours
`with_alpha` replaced the colour's alpha, but `t().border` is already white at alpha 18, so the
tile's `border-border/60` became white at 60% (162/255 on the dark card, ref 38) and the fill used
`accent` (#404040) instead of `muted` (#262626): dark tile border 162 -> 38, fill 39 -> 29 (ref
38 / 29). `with_alpha` must scale the alpha, the fill is `bg-muted/40` = `t().secondary` at 40%,
the border is drawn over that fill, and `rounded-lg` is 10 px (`--radius: 10px`), not 8.

## 3. `view/settings/rows.rs` `settings_switch_row`: switch sits 2.5 px above the row centre
The reference switch lives in an inline-flex inside a `div`, so its line box is 25 px with the
switch at the top: the switch centre is 2.5 px above the row centre (single line row 44: switch top
817.0 / bottom 837.0 for a 807..851 row, two line row 59: 869.0..889.0 for 852..911). Lumen centres
it: +2.0 px (single line) and +2.5 px (two lines) lower than the reference in every switch row of
every pane. Wrap the control in a 36 x 25 box with the switch at the top and pass `25.0` as
`control_h`.

## Diff
```diff
diff --git a/apps/lumen/src/view/settings/link_row.rs b/apps/lumen/src/view/settings/link_row.rs
index 81330816..ac3a90b1 100644
--- a/apps/lumen/src/view/settings/link_row.rs
+++ b/apps/lumen/src/view/settings/link_row.rs
@@ -12,7 +12,15 @@ use crate::view::theme::{dim, fg_text, muted, over};
 
 /// `color` at an alpha of `a` out of 255.
 fn with_alpha(color: Color, a: u8) -> Color {
-    Color::rgba(color.r, color.g, color.b, a)
+    // `/N%` scales the colour's own alpha (the border token is already translucent white).
+    let scaled = (f32::from(color.a) * f32::from(a) / 255.0).round() as u8;
+    Color::rgba(color.r, color.g, color.b, scaled)
+}
+
+/// The icon tile: `bg-muted/40` under a `border-border/60` hairline.
+fn tile_colors() -> (Color, Color) {
+    let fill = over(with_alpha(t().secondary, 102), t().card);
+    (fill, over(with_alpha(t().border, 153), fill))
 }
 use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};
 
@@ -118,9 +126,9 @@ pub(in crate::view) fn link_row(
             .child(
                 row()
                     .size(Size::Fixed(TILE), Size::Fixed(TILE))
-                    .radius(8.0)
-                    .fill(over(with_alpha(t().accent, 102), t().card))
-                    .border(over(with_alpha(t().border, 153), t().card), 1.0)
+                    .radius(10.0)
+                    .fill(tile_colors().0)
+                    .border(tile_colors().1, 1.0)
                     .center()
                     .child(El::icon(
                         icon,
@@ -190,10 +198,10 @@ pub(in crate::view) fn link_row(
         .child(
             row()
                 .size(Size::Fixed(TILE), Size::Fixed(TILE))
-                .radius(8.0)
+                .radius(10.0)
                 // `border-border/60 bg-muted/40`.
-                .fill(over(with_alpha(t().accent, 102), t().card))
-                .border(over(with_alpha(t().border, 153), t().card), 1.0)
+                .fill(tile_colors().0)
+                .border(tile_colors().1, 1.0)
                 .center()
                 .child(El::icon(
                     icon,
diff --git a/apps/lumen/src/view/settings/rows.rs b/apps/lumen/src/view/settings/rows.rs
index 0560ea0f..2e5459fc 100644
--- a/apps/lumen/src/view/settings/rows.rs
+++ b/apps/lumen/src/view/settings/rows.rs
@@ -413,7 +413,11 @@ pub(in crate::view) fn settings_switch_row(
     let (title, description) = (tr(title), tr(description));
     let control = switch_control(state, key, &title, on, action)
         .access(lumen_framework::AccessInfo::default().with_description(description.clone()));
-    settings_control_row(cols, &title, &description, control, 36.0, 20.0)
+    // The reference's switch sits in a 25px line box, 2.5px above the row's centre.
+    let control = col()
+        .size(Size::Fixed(36.0), Size::Fixed(25.0))
+        .child(control);
+    settings_control_row(cols, &title, &description, control, 36.0, 25.0)
 }
 
 /// The label column of a settings row: a 14px medium title over a 12.5px muted description.
@@ -594,7 +598,12 @@ pub(in crate::view) fn settings_group_cards(mut page: El, outer_w: f32, key_pref
             }
             out.push(blank(GROUP_GAP_PX));
         }
-        out.push(card);
+        out.push(crate::view::settings_a_parts::card_shadow::with_shadow(
+            card,
+            outer_w,
+            card_h,
+            CARD_RADIUS_PX,
+        ));
         out.push(blank(GROUP_SPACING_PX));
     };
     for child in children {
```
