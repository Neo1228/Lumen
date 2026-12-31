#!/usr/bin/env python3
"""Compare the price table in crates/lumen-core/src/pricing.rs with models.dev.

Run by the release workflow. Lumen itself never fetches prices: a difference fails here, and a
person checks the vendor's page and edits the table.

    scripts/check_prices.py             fetch https://models.dev/api.json
    scripts/check_prices.py FILE.json   read a saved copy
"""

import json
import re
import sys
import urllib.request
from pathlib import Path

URL = "https://models.dev/api.json"
TABLE = Path(__file__).resolve().parent.parent / "crates/lumen-core/src/pricing.rs"
ARRAYS = {"CLAUDE_MODELS": "anthropic", "NAMED_MODELS": None, "CODEX_MODELS": "openai"}
ROW = re.compile(
    r'\(\s*"(?P<name>[a-z0-9-]+)",\s*'
    r"(?:(?P<kind>claude|gpt|long_gpt|ModelPricing::new)\((?P<rates>[^)]*)\)|(?P<const>[A-Z_0-9]+))"
)


def table_rows(source):
    """(provider, name, (input, cached, output)) for every priced row of the three arrays."""
    for array, provider in ARRAYS.items():
        found = re.search(
            rf"const {array}: \[\(&str, ModelPricing\); (\d+)\] = \[(.*?)\n\];", source, re.S
        )
        if not found:
            sys.exit(f"check_prices: {array} not found in {TABLE.name}")
        body = re.sub(r"//[^\n]*", "", found.group(2))
        rows = list(ROW.finditer(body))
        if len(rows) != int(found.group(1)):
            sys.exit(f"check_prices: read {len(rows)} of {found.group(1)} rows of {array}")
        for row in rows:
            if row["const"]:
                continue
            rates = tuple(float(value) for value in row["rates"].split(",") if value.strip())
            vendor = provider or ("google" if row["name"].startswith("gemini") else "openai")
            yield vendor, row["name"], rates


def main():
    if len(sys.argv) > 1:
        data = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    else:
        request = urllib.request.Request(URL, headers={"User-Agent": "lumen-release-check"})
        with urllib.request.urlopen(request, timeout=60) as response:
            data = json.load(response)
    models = {
        vendor: {name.replace(".", "-"): model for name, model in data[vendor]["models"].items()}
        for vendor in ("anthropic", "openai", "google")
    }
    drift, unlisted, compared = [], [], 0
    for vendor, name, ours in table_rows(TABLE.read_text(encoding="utf-8")):
        cost = models[vendor].get(name, {}).get("cost")
        if not cost:
            unlisted.append(name)
            continue
        compared += 1
        for label, value, key in zip(("input", "cached input", "output"), ours, ("input", "cache_read", "output")):
            theirs = cost.get(key)
            if theirs is not None and abs(theirs - value) > 1e-9:
                drift.append(f"{name}: {label} is {value:g} here, {theirs:g} at models.dev")
    if unlisted:
        print(f"check_prices: not priced at models.dev, not compared: {', '.join(unlisted)}")
    if compared == 0:
        sys.exit("check_prices: no model could be compared")
    for line in drift:
        print(f"check_prices: {line}", file=sys.stderr)
    if drift:
        sys.exit(f"check_prices: FAIL: {len(drift)} prices differ; check the vendor page")
    print(f"check_prices: ok, {compared} models agree")


if __name__ == "__main__":
    main()
