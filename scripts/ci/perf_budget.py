#!/usr/bin/env python3
"""Startup, memory, idle CPU and large-repo budgets for the Lumen CLI and daemon.

Runs against a built binary (BIN, default target/debug/lumen) in an isolated LUMEN_HOME.
Budgets are generous defaults for a debug build and can be overridden per environment
(LUMEN_PERF_MAX_* variables) for release CI or local tuning. Exits 1 when a budget fails so
regressions in startup, idle CPU or memory are caught before a release.

With LUMEN_PERF_INTERACTIVE=1 it also runs the in-process window budgets (streaming frame,
context recount, tick and save cost), which need a release build of the tests.
"""

from __future__ import annotations

import json
import os
import resource
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

BIN = os.path.abspath(os.environ.get("BIN", "target/debug/lumen"))


def budget(name: str, default: float) -> float:
    return float(os.environ.get(f"LUMEN_PERF_MAX_{name}", default))


MAX_VERSION_MS = budget("VERSION_MS", 400)
MAX_STATUS_MS = budget("STATUS_MS", 600)
MAX_STATUS_RSS_MB = budget("STATUS_RSS_MB", 160)
MAX_IDLE_CPU_PCT = budget("IDLE_CPU_PCT", 5)
MAX_IDLE_RSS_MB = budget("IDLE_RSS_MB", 180)
MAX_LARGE_REPO_MS = budget("LARGE_REPO_MS", 3000)


def run_timed(env: dict, args: list[str], repeat: int = 3) -> tuple[float, float]:
    """Return (median wall ms, max child RSS MB) for a short-lived CLI command."""
    timings = []
    rss = 0.0
    for _ in range(repeat):
        before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        start = time.perf_counter()
        subprocess.run(
            [BIN, *args],
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=30,
            check=False,
        )
        timings.append((time.perf_counter() - start) * 1000)
        after = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        rss = max(rss, after)
        _ = before
    # ru_maxrss is KiB on Linux and bytes on macOS.
    rss_mb = rss / (1024 * 1024) if sys.platform == "darwin" else rss / 1024
    return statistics.median(timings), rss_mb


def sample_process(pid: int) -> tuple[float, float] | None:
    """Return (idle CPU %, RSS MB) for a live process, or None when it exited."""
    try:
        out = subprocess.run(
            ["ps", "-o", "%cpu=,rss=", "-p", str(pid)],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return None
    line = out.stdout.strip()
    if out.returncode != 0 or not line:
        return None
    parts = line.split()
    if len(parts) < 2:
        return None
    return float(parts[0]), float(parts[1]) / 1024


def cpu_seconds(pid: int) -> float | None:
    """CPU seconds (user + system) the process has used so far."""
    if sys.platform == "darwin":
        out = subprocess.run(
            ["ps", "-o", "cputime=", "-p", str(pid)], capture_output=True, text=True, check=False
        ).stdout.strip()
        if not out:
            return None
        # [days-][hours:]minutes:seconds.hundredths
        days, _, clock = out.rpartition("-")
        total = 0.0
        for part in clock.split(":"):
            total = total * 60 + float(part)
        return total + 86400 * int(days or 0)
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8") as handle:
            fields = handle.read().rsplit(")", 1)[1].split()
    except (OSError, IndexError):
        return None
    ticks = os.sysconf("SC_CLK_TCK")
    return (int(fields[11]) + int(fields[12])) / ticks


def idle_cpu_pct(pid: int, window: float = 10.0) -> float | None:
    """CPU use over a `window`-second slice (not the lifetime average `ps` reports)."""
    first = cpu_seconds(pid)
    if first is None:
        return None
    start = time.perf_counter()
    time.sleep(window)
    last = cpu_seconds(pid)
    if last is None:
        return None
    return 100.0 * (last - first) / (time.perf_counter() - start)


def measure_serve_idle(env: dict, workspace: str) -> tuple[float, float]:
    """Start `lumen serve` loopback-only, wait for the banner, then sample idle CPU and RSS."""
    proc = subprocess.Popen(
        [BIN, "serve", "--bind", "127.0.0.1:0", "--workspace", workspace, "--no-pairing"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        deadline = time.time() + 20
        ready = False
        while time.time() < deadline:
            if proc.poll() is not None:
                break
            line = proc.stdout.readline() if proc.stdout else ""
            if line:
                ready = True
                break
            time.sleep(0.05)
        if not ready:
            raise RuntimeError(f"serve did not start: {proc.stderr.read()[:400] if proc.stderr else ''}")
        time.sleep(3.0)
        window = idle_cpu_pct(proc.pid)
        if window is not None:
            rss = sample_process(proc.pid)
            return window, rss[1] if rss else 0.0
        samples = []
        for _ in range(3):
            sample = sample_process(proc.pid)
            if sample:
                samples.append(sample)
            time.sleep(2.0)
        if not samples:
            raise RuntimeError("serve exited while sampling idle state")
        return max(s[0] for s in samples), max(s[1] for s in samples)
    finally:
        proc.send_signal(signal.SIGTERM)
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)


def measure_large_repo(env: dict, files: int = 1500) -> float:
    """Time `worktree list` against a repo with `files` tracked files."""
    repo = tempfile.mkdtemp(prefix="lumen-perf-repo-")
    try:
        subprocess.run(["git", "init", "-q", repo], check=True)
        subprocess.run(["git", "-C", repo, "config", "user.email", "perf@example.invalid"], check=True)
        subprocess.run(["git", "-C", repo, "config", "user.name", "Perf"], check=True)
        subprocess.run(["git", "-C", repo, "config", "commit.gpgsign", "false"], check=True)
        for i in range(files):
            sub = os.path.join(repo, "src", f"d{i % 30}")
            os.makedirs(sub, exist_ok=True)
            with open(os.path.join(sub, f"f{i}.rs"), "w", encoding="utf-8") as handle:
                handle.write("pub fn f() {}\\n")
        subprocess.run(["git", "-C", repo, "add", "-A"], check=True)
        subprocess.run(["git", "-C", repo, "commit", "-qm", "init"], check=True)
        env = dict(env)
        env["LUMEN_PERF_CWD"] = repo
        timings = []
        for _ in range(3):
            start = time.perf_counter()
            subprocess.run(
                [BIN, "worktree", "list", "--json"],
                cwd=repo,
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=30,
                check=False,
            )
            timings.append((time.perf_counter() - start) * 1000)
        return statistics.median(timings)
    finally:
        shutil.rmtree(repo, ignore_errors=True)


def measure_interactive() -> bool:
    """Run the ignored `perf_budget` tests of the app; False when a budget fails."""
    command = [
        "cargo", "test", "--release", "--locked", "-p", "lumen", "perf_budget",
        "--", "--ignored", "--test-threads=1", "--nocapture",
    ]
    return subprocess.run(command, check=False).returncode == 0


def main() -> int:
    if not os.path.exists(BIN):
        print(f"perf_budget: binary not found: {BIN}", file=sys.stderr)
        return 2
    home = tempfile.mkdtemp(prefix="lumen-perf-home-")
    workspace = tempfile.mkdtemp(prefix="lumen-perf-ws-")
    env = dict(os.environ)
    env["LUMEN_HOME"] = os.path.join(home, "lumen")
    env["HOME"] = home
    env.setdefault("LUMEN_FONTS", "bundled")
    results: list[tuple[str, float, str, float, bool]] = []
    try:
        version_ms, _ = run_timed(env, ["--version"])
        results.append(("startup --version", version_ms, "ms", MAX_VERSION_MS, version_ms <= MAX_VERSION_MS))

        status_ms, status_rss = run_timed(env, ["status", "--json"])
        results.append(("status --json", status_ms, "ms", MAX_STATUS_MS, status_ms <= MAX_STATUS_MS))
        results.append(("status RSS", status_rss, "MB", MAX_STATUS_RSS_MB, status_rss <= MAX_STATUS_RSS_MB))

        idle_cpu, idle_rss = measure_serve_idle(env, workspace)
        results.append(("serve idle CPU", idle_cpu, "%", MAX_IDLE_CPU_PCT, idle_cpu <= MAX_IDLE_CPU_PCT))
        results.append(("serve idle RSS", idle_rss, "MB", MAX_IDLE_RSS_MB, idle_rss <= MAX_IDLE_RSS_MB))

        large_ms = measure_large_repo(env)
        results.append(("large repo worktree list", large_ms, "ms", MAX_LARGE_REPO_MS, large_ms <= MAX_LARGE_REPO_MS))
    finally:
        shutil.rmtree(home, ignore_errors=True)
        shutil.rmtree(workspace, ignore_errors=True)

    failures = 0
    print(f"binary: {BIN}")
    for name, value, unit, limit, ok in results:
        mark = "ok" if ok else "FAIL"
        print(f"  {mark:4}  {name:28} {value:8.1f} {unit:2}  (budget <= {limit:.1f})")
        if not ok:
            failures += 1
    print(json.dumps({"failures": failures, "results": [
        {"name": name, "value": round(value, 2), "unit": unit, "limit": limit, "ok": ok}
        for name, value, unit, limit, ok in results
    ]}))
    if os.environ.get("LUMEN_PERF_INTERACTIVE") == "1" and not measure_interactive():
        print("perf_budget: interactive budgets failed", file=sys.stderr)
        return 1
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
