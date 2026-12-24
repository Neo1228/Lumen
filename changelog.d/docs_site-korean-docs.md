section: Fixed

- Korean docs site: install, first-run, and phone app pages are now translated (previously English fallback). Each Korean page pins its English source with `translationOf` and `sourceSha256`; `website/scripts/check-ko.mjs` fails the build and `scripts/check_docs.sh` when an English source changes before its translation is reviewed.
