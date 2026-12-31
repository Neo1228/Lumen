#!/usr/bin/env bash
# Architecture ratchet (compiles nothing, needs no network):
#   1. forbidden dependency directions between the workspace packages (every dependency kind);
#   2. docs/architecture/crates.md draws exactly the normal dependency edges in its mermaid
#      graphs, and states the real number of workspace members;
#   3. no state library reaches a package it is denied (DENY below);
#   4. no build that ships enables `test-support`: that feature compiles test switches, such as the
#      one that skips the flush to disk.
#
#   scripts/ci/arch_check.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

metadata="$(cargo metadata --offline --no-deps --format-version 1)"
# The program comes from the here-document, so the metadata goes in through the environment.
# Only package paths and dependencies are kept: the whole document can exceed the limit of one
# variable on Linux (128 KiB).
graph="$(printf '%s' "$metadata" | python3 -c '
import json, sys
print(json.dumps([
    [p["name"], p["manifest_path"].replace("\\", "/"),
     [[d["name"], d["kind"] or "normal", d["features"]] for d in p["dependencies"] if d.get("path")],
     p["features"]]
    for p in json.load(sys.stdin)["packages"]
]))')"

GRAPH="$graph" python3 - <<'PY'
import json, os, re, sys
from pathlib import Path

packages = json.loads(os.environ["GRAPH"])
names = {name for name, *_ in packages}
apps = {name for name, manifest, *_ in packages if manifest.rsplit("/", 3)[-3] == "apps"}

# Only these may depend on lumen-state: it sits below them and above everything else.
ABOVE_STATE = {"lumen-cli"} | apps
# Leaves, with the Lumen packages each one may still use.
LEAVES = {"lumen-common": set(), "lumen-input": set(), "lumen-i18n": set(), "lumen-ui": {"lumen-input"}}

errors = []
edges = set()
for name, _, deps, features in packages:
    for dep, kind, enabled in deps:
        if kind != "dev" and "test-support" in enabled:
            errors.append(f"forbidden: {name} -> {dep} ({kind}) enables test-support outside tests")
    for feature, enables in features.items():
        if feature != "test-support" and any("test-support" in entry for entry in enables):
            errors.append(f"forbidden: feature {feature} of {name} enables test-support")
    for dep, kind, _ in deps:
        if dep not in names or dep == name:
            continue
        if kind == "normal":
            edges.add((name, dep))
        label = f"{name} -> {dep} ({kind})"
        if dep == "lumen-state" and name not in ABOVE_STATE:
            errors.append(f"forbidden: {label}: only {', '.join(sorted(ABOVE_STATE))} may depend on lumen-state")
        if name in LEAVES and dep not in LEAVES[name]:
            errors.append(f"forbidden: {label}: {name} is a leaf")
        if dep in apps:
            errors.append(f"forbidden: {label}: nothing depends on an app")

# Boundaries between the state libraries: neither a normal chain nor a direct dev-dependency
# may join them. agent-status and store also stay below state and the owners of UI records.
DENY = {
    "lumen-git": {"lumen-provider", "lumen-state"},
    "lumen-agent-status": {"lumen-terminal", "lumen-provider", "lumen-state"},
    "lumen-store": {
        "lumen-state", "lumen-workspace", "lumen-editor", "lumen-terminal", "lumen-provider",
        "lumen-companion", "lumen-platform", "lumen-integrations", "lumen-agent-status",
    },
}
normal = {}
for name, _, deps, _ in packages:
    normal[name] = {dep for dep, kind, _ in deps if kind == "normal" and dep in names}
for name, _, deps, _ in packages:
    if name not in DENY:
        continue
    reached = {dep: name for dep, kind, _ in deps if kind != "normal" and dep in names}
    queue = [name]
    for current in queue:
        for dep in sorted(normal[current]):
            if dep not in queue:
                queue.append(dep)
                reached[dep] = current
    for dep in sorted(DENY[name] & reached.keys()):
        errors.append(f"denied: {name} must not reach {dep} (through {reached[dep]})")
doc = Path("docs/architecture/crates.md").read_text(encoding="utf-8")
section = re.search(r"^## Dependency graph$(.*?)(?=^## |\Z)", doc, re.M | re.S)
drawn = set()
for block in re.findall(r"^```mermaid$(.*?)^```$", section.group(1) if section else "", re.M | re.S):
    nodes = dict(re.findall(r'^\s*(\w+)\["([^"]+)"\]\s*$', block, re.M))
    for line in block.splitlines():
        if "-->" not in line:
            continue
        edge = re.fullmatch(r"\s*(\w+)\s*-->\s*(\w+)\s*", line)
        if not edge or edge[1] not in nodes or edge[2] not in nodes:
            errors.append(f"crates.md: cannot read the edge `{line.strip()}` (one `A --> B` of declared nodes per line)")
            continue
        drawn.add((nodes[edge[1]], nodes[edge[2]]))
if not drawn:
    errors.append("crates.md: no mermaid edges found under `## Dependency graph`")
errors += [f"crates.md: missing edge {a} --> {b}" for a, b in sorted(edges - drawn)]
errors += [f"crates.md: draws {a} --> {b}, which no manifest declares" for a, b in sorted(drawn - edges)]

stated = re.search(r"workspace contains (\d+) members", doc)
if not stated:
    errors.append("crates.md: the sentence `workspace contains N members` is missing")
elif int(stated[1]) != len(packages):
    errors.append(f"crates.md: says {stated[1]} workspace members, there are {len(packages)}")

if errors:
    print(f"arch_check: {len(errors)} problem(s)", file=sys.stderr)
    for error in errors:
        print(f"  {error}", file=sys.stderr)
    sys.exit(1)
print(f"arch_check: ok ({len(packages)} packages, {len(edges)} edges)")
PY
