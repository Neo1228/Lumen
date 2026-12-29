# Integration marks

Brand marks of the services Lumen names. `SOURCES.tsv` records the source, licence, terms URL, read
date, hash, decision, reason and quality check of every mark; `LICENSE-*` hold the file licences.

The marks are trademarks of their owners. Lumen uses them only to name the service. No affiliation
or endorsement is implied.

Decisions:

- `allowed`: the owner's brand kit and published terms permit this use (GitHub, Linear).
- `official`: the user supplied the mark for the provider and the owner publishes the same SVG (OpenGateway).
- `non-official`: permission is not granted or not verified. The project owner chose to show the
  mark anyway. A file licence covers copyright only and gives no trademark permission. Remove the
  mark and restore the generic icon if its owner asks.
- `gap`: no clean vector was found; the generic icon stays.

Rules: shapes are never changed; raster, masked or styled files are rejected by
`scripts/verify_brand_marks.sh`. Read the terms again before updating a file.

## Sources read

All pages were read on 2026-12-29. `SOURCES.tsv` has one row per mark with its source, terms page
and currency note; a note starting `NOT confirmed` means the current mark could not be confirmed.
