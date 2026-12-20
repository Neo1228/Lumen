section: Changed
- **Motion parity** — shared enter/exit and flash helpers now cover the reference timings:
  settings shell enter (180 ms ease-out, 8 px rise), media stage crossfade (120 ms from 0.28),
  compact agent content reveal (180 ms SwiftOut, -2 px), contextual tour target ring (1.8 s loop),
  feature wall marquee (36 s), click ring (460 ms), message tint (1100 ms), child card (260 ms)
  and meta pulse (1100 ms); onboarding launch demo (7 s stepped loop); browser agent glow breathe
  (2.4 s); sidebar fold clip (180 ms SwiftOut); board card enter/exit (240/180 ms, scale 0.96);
  quiet turn leave (300 ms fade then 280 ms collapse); context menu zoom 0.98/0.95; and the
  tab-entry caret (850 ms step-end). Flashes can repeat, shift in both axes, shift by their own
  size and tint their paint; reduced motion holds the reference static states.
