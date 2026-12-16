"""Paired, synthetic StageText experiment. No performance assertions or real notes."""

import json
import math
import os
import subprocess
import tempfile
from collections import Counter
from hashlib import sha256
from pathlib import Path
from time import perf_counter_ns

CLI = Path("target/debug/hearth").resolve(strict=True)
BODY = b"version A\n"
# The fixture is the oracle. Never derive expected acceptance from HEARTH output.
# Values: byte-only acceptance, live verdict, reason.
CASES = {
    "intact": (True, "verified", None),
    "changed": (False, "refuted", "digest"),
    "unrelated": (True, "unverified", "namespace"),
    "mode": (True, "refuted", "metadata"),
    "third-link": (True, "refuted", "metadata"),
    "no-witness": (True, "unverified", "missing"),
    "no-target": (False, "unverified", "missing"),
    "new-pair": (True, "refuted", "metadata"),
}
ROUNDS = 10


def call(root, *args, data=b"", code=0):
    result = subprocess.run(
        [CLI, *args],
        cwd=root,
        input=data,
        capture_output=True,
        timeout=10,
        env={"LANG": "C"},
        check=False,
    )
    if result.returncode != code:
        raise RuntimeError(f"{args[0]}: expected {code}, got {result.returncode}")
    return json.loads(result.stdout)


def run(root, case):
    call(root, "init", "store")
    p = call(root, "propose", "store", "memo.txt", data=BODY)
    key = p["run_id"]
    call(root, "approve", "store", key, p["proposal_digest"])
    applied = call(root, "apply", "store", key)
    dest = root / "store/stage/memo.txt"
    witness = root / "store/witness" / key
    if (
        applied["state"] != "verified"
        or not dest.samefile(witness)
        or dest.read_bytes() != BODY
    ):
        raise RuntimeError("fixture failed before comparison")

    if case == "changed":
        dest.write_bytes(b"version B\n")
    elif case == "mode":
        dest.chmod(0o400)
    elif case == "third-link":
        os.link(dest, root / "spare")
    elif case == "no-witness":
        witness.rename(root / "old-witness")
    elif case == "no-target":
        dest.rename(root / "old-dest")
    elif case in ("unrelated", "new-pair"):
        dest.rename(root / "old-dest")
        dest.write_bytes(BODY)
        dest.chmod(0o600)
        if case == "new-pair":
            witness.rename(root / "old-witness")
            os.link(dest, witness)
    elif case != "intact":
        raise ValueError("unknown fixture")

    by_bytes = (
        dest.exists() and sha256(dest.read_bytes()).digest() == sha256(BODY).digest()
    )
    start = perf_counter_ns()
    live = call(root, "verify", "store", key, code=0 if case == "intact" else 4)
    elapsed = perf_counter_ns() - start
    observed = by_bytes, live["verdict"], live["reason"]
    if live["state"] != "verified" or observed != CASES[case]:
        raise RuntimeError(f"{case}: unexpected comparison outcome")
    return by_bytes, live["verdict"] == "verified", elapsed


def main():
    latency = []
    counts = Counter()
    cases = list(CASES)
    for i in range(ROUNDS):
        for case in cases[i % len(cases) :] + cases[: i % len(cases)]:
            with tempfile.TemporaryDirectory(prefix="hearth-pair-") as tmp:
                accepted, verified, elapsed = run(Path(tmp).resolve(), case)
            bucket = "control" if case == "intact" else "negative"
            counts[bucket] += 1
            counts["bytes_accept_" + bucket] += int(accepted)
            counts["live_accept_" + bucket] += int(verified)
            latency.append(elapsed)
    latency.sort()
    for pct in (50, 95):
        counts[f"verify_p{pct}_ns"] = latency[math.ceil(len(latency) * pct / 100) - 1]
    print(json.dumps(dict(counts), sort_keys=True))


if __name__ == "__main__":
    main()
