# Settings group card shadow-xs

- File: `apps/lumen/src/view/settings/rows.rs`
- In `settings_group_cards`, the group card builder (around line 533): add
  `.shadow(lumen_framework::Shadow::xs())` right after `.radius(CARD_RADIUS_PX)`, and update the
  doc comment at line 494 (`shadow-xs` is now drawn).
- Reason: the reference `SettingsGroup.tsx:86` paints `shadow-xs`
  (`0 1px 2px 0 rgb(0 0 0 / 0.05)`). Lumen skipped it because no shadow primitive existed; the
  primitive is now in `crates/ui` (`Shadow::xs()`, `El::shadow`). Requested by Pixel (round 67);
  the file is SettingsA-owned.
