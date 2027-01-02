#!/usr/bin/env python3
"""Measure frame times of a real Lumen window while fixed inputs drive it.

    python3 scripts/perf/frames.py                      # build the release app, five runs
    python3 scripts/perf/frames.py --binary PATH --runs 3 --out DIR
    python3 scripts/perf/frames.py --compare latency1   # default and trial setting, in turns

Each run starts the app with an empty data directory, an empty home directory and a generated
workspace, and answers its model requests from a server in this script, so nothing of the user is
read and nothing leaves the machine. A window opens and must stay visible until it closes itself.
See docs/development/performance.md for the method.
"""

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MODEL = "frame-stats-model"
STAGES = [
    "input", "update", "view", "scene", "layout", "paint_list", "shaping", "layout+shaping",
    "sync", "prepare", "acquire", "submit", "present", "total", "key_to_frame", "work",
]
TRANSCRIPT_TURNS = 8
STREAM_DELTAS = 500
STREAM_PAUSE_S = 0.02
FILE_LINES = 30_000
LONG_CHAT_MESSAGES = 500
CHANGED_FILES = 2_000
RUN_TIMEOUT_S = 240
# GPU settings the app can try while it is being measured (`window/gpu.rs`).
TRIALS = ("latency1", "memory", "adapter")
COMPARED = ("total", "acquire", "key_to_frame")


def paragraph(index):
    return (
        f"## Part {index}\n\n"
        "The window draws **rows**, `inline code` and a list so that the transcript has the shapes "
        "of a normal reply, with sentences long enough to wrap twice in the column.\n\n"
        "- first point about layout and text\n- second point about buffers\n\n"
        "```rust\nfn total(values: &[u32]) -> u32 {\n    values.iter().sum()\n}\n```\n\n"
    )


class Model(BaseHTTPRequestHandler):
    """An OpenAI-compatible endpoint: a long reply at once, or a paced one."""

    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        body = json.dumps({"object": "list", "data": [{"id": MODEL, "object": "model"}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        users = [m for m in request.get("messages", []) if m.get("role") == "user"]
        paced = bool(users) and "paced answer" in json.dumps(users[-1].get("content"))
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        if paced:
            words = "".join(paragraph(i) for i in range(20)).split(" ")
            pieces = [words[i % len(words)] + " " for i in range(STREAM_DELTAS)]
        else:
            pieces = [paragraph(i) for i in range(6)]
        try:
            start = time.monotonic()
            for index, piece in enumerate(pieces):
                if paced:
                    # A fixed timetable: a late chunk does not push back the ones after it.
                    time.sleep(max(0.0, start + index * STREAM_PAUSE_S - time.monotonic()))
                self.event({"choices": [{"index": 0, "delta": {"content": piece}}]})
            self.event({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass
        self.close_connection = True

    def event(self, value):
        self.wfile.write(b"data: " + json.dumps(value).encode() + b"\n\n")
        self.wfile.flush()


def scenario():
    """The fixed inputs of one run. Frames outside a named section are not counted."""
    enter = {"key": "Enter"}
    steps = [{"wait_ms": 4000}, {"click": "composer"}, {"wait_ms": 1000}]
    # Typing in the composer: 12 characters a second.
    text = "the quick brown fox jumps over the lazy dog and types on " * 3
    steps += [{"section": "typing"}, {"type": text, "every_ms": 83}, {"wait_ms": 1000}]
    steps += [{"section": ""}, {"key": "SelectAll"}, {"key": "Backspace"}]
    for turn in range(TRANSCRIPT_TURNS):
        steps += [{"type": f"long reply {turn}"}, enter, {"wait_ms": 2000}]
    steps += [{"wait_ms": 2000}, {"section": "scroll_transcript"}]
    for dy in (40, -40):
        steps.append({"wheel": {"at": [0.5, 0.4], "dy": dy}, "count": 180, "every_ms": 16})
    steps += [{"wait_ms": 1000}, {"section": ""}]
    # Back to the newest reply, or the streamed answer would grow below the view.
    steps.append({"wheel": {"at": [0.5, 0.4], "dy": -4000}, "count": 10, "every_ms": 100})
    steps += [{"click": "composer"}, {"type": "paced answer"}, {"wait_ms": 500}]
    steps += [
        {"section": "streaming"}, enter,
        {"wait_ms": int(STREAM_DELTAS * STREAM_PAUSE_S * 1000) + 3000},
        {"section": ""}, {"wait_ms": 1000},
    ]
    steps += [{"section": "settings"}]
    steps.append({"repeat": 10, "steps": [
        {"key": "OpenSettings"}, {"wait_ms": 700}, {"key": "Escape"}, {"wait_ms": 700},
    ]})
    # The window grown and shrunk, one size a frame.
    steps += [{"section": "resize"}]
    for _ in range(4):
        for at in list(range(0, 20)) + list(range(20, 0, -1)):
            steps.append({"resize": [1100 + at * 16, 760 + at * 6], "every_ms": 16})
    steps += [{"wait_ms": 500}]
    steps += [{"section": ""}, {"key": "QuickOpen"}, {"wait_ms": 1500}]
    steps += [{"type": "large.rs", "every_ms": 30}, {"wait_ms": 1000}, enter, {"wait_ms": 2000}]
    steps += [{"section": "scroll_file"}]
    for dy in (-40, 40):
        steps.append({"wheel": {"at": [0.5, 0.5], "dy": dy}, "count": 180, "every_ms": 16})
    steps += [{"wait_ms": 1000}, {"section": ""}, {"quit": True}]
    return {"steps": steps}


def wheel(x, y, dy, count=180):
    return {"wheel": {"at": [x, y], "dy": dy}, "count": count, "every_ms": 16}


def long_chat_scenario():
    """A stored chat of many messages: scrolled, then typed into."""
    steps = [{"wait_ms": 4000}, {"click": "composer"}, {"wait_ms": 1000}]
    steps += [{"section": "scroll_500"}]
    steps += [wheel(0.5, 0.4, 40), wheel(0.5, 0.4, -40), {"wait_ms": 1000}, {"section": ""}]
    steps += [wheel(0.5, 0.4, -4000, 10), {"wait_ms": 500}, {"click": "composer"}]
    steps += [{"section": "typing_500"}]
    steps += [{"type": "the quick brown fox jumps over the lazy dog " * 3, "every_ms": 83}]
    steps += [{"wait_ms": 1000}, {"section": ""}, {"quit": True}]
    return {"steps": steps}


def source_control_scenario():
    """A repository with many changed files: the panel opened, scrolled, and typed beside."""
    steps = [{"wait_ms": 4000}, {"section": "scm_open"}]
    steps += [{"click": "inspector.tab.source-control"}, {"wait_ms": 4000}]
    steps += [{"section": "scm_scroll"}]
    steps += [wheel(0.88, 0.6, -40), wheel(0.88, 0.6, 40), {"wait_ms": 1000}]
    steps += [{"section": ""}, {"click": "composer"}, {"section": "scm_typing"}]
    steps += [{"type": "the quick brown fox jumps over the lazy dog " * 3, "every_ms": 83}]
    steps += [{"wait_ms": 1000}, {"section": ""}, {"quit": True}]
    return {"steps": steps}


def write_repository(folder):
    folder.mkdir()
    for i in range(CHANGED_FILES):
        (folder / f"file_{i:04}.rs").write_text(f"pub const VALUE_{i}: u64 = {i};\n")
    git = ["git", "-C", str(folder), "-c", "user.name=frames", "-c", "user.email=f@localhost"]
    for command in (["init", "-q"], ["add", "."], ["commit", "-q", "-m", "files"]):
        subprocess.run(git + command, check=True)
    for i in range(CHANGED_FILES):
        (folder / f"file_{i:04}.rs").write_text(f"pub const VALUE_{i}: u64 = {i + 1};\n")


def long_chat():
    messages = []
    for i in range(LONG_CHAT_MESSAGES // 2):
        messages.append({"role": "user", "text": f"question {i} about the window"})
        messages.append({"role": "assistant", "text": paragraph(i)})
    return messages


def write_workspace(folder):
    folder.mkdir()
    lines = []
    for i in range(FILE_LINES // 6):
        lines += [
            f"/// Adds {i} to every value and returns the total of the list.",
            f"pub fn total_{i}(values: &[u64], name: &str) -> u64 {{",
            f"    let label = format!(\"{{name}}: {i}\");",
            f"    values.iter().map(|v| v + {i}).sum::<u64>() + label.len() as u64",
            "}",
            "",
        ]
    (folder / "large.rs").write_text("\n".join(lines))


def choose_model(data, messages=()):
    """Make this script's server the picked model. Left to itself the app picks an agent CLI
    it finds on the machine, which answers (or fails to) in its own time."""
    gateway = {"opengateway": {"models": [{"id": MODEL, "label": MODEL}]}}
    (data / "provider.json").write_text(json.dumps(gateway))
    # A store with no session is ignored, so it holds one empty chat.
    chat = {"id": "s1", "title": "New session", "badge": "A", "messages": list(messages)}
    store = {"version": 4, "sessions": [chat], "provider": "opengateway", "model": MODEL}
    (data / "sessions.json").write_text(json.dumps(store))


def load():
    """The one-minute load average; 0 where the system has none."""
    return os.getloadavg()[0] if hasattr(os, "getloadavg") else 0.0


def wait_for_load(limit, seconds):
    until = time.monotonic() + seconds
    while load() > limit and time.monotonic() < until:
        time.sleep(10)


def run_once(binary, url, out, index, extra_env, kind="base"):
    """One launch of the app through the scenario; returns its report and what surrounded it."""
    base = Path(tempfile.mkdtemp(prefix="lumen-frames-"))
    try:
        home, data, workspace = base / "home", base / "data", base / "workspace"
        home.mkdir()
        data.mkdir()
        if kind == "source-control":
            write_repository(workspace)
        else:
            write_workspace(workspace)
        (data / "onboarding.json").write_text('{"seen":true}')
        choose_model(data, long_chat() if kind == "long-chat" else ())
        script = base / "script.json"
        script.write_text(json.dumps(SCENARIOS[kind]()))
        stats = out / f"run-{index}"
        env = {
            "HOME": str(home),
            "USERPROFILE": str(home),
            "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
            "SHELL": "/bin/sh",
            "TMPDIR": str(base),
            "LANG": "en_US.UTF-8",
            "LUMEN_HOME": str(data),
            "LUMEN_FRAME_STATS": str(stats),
            "LUMEN_FRAME_SCRIPT": str(script),
            "LUMEN_OPENGATEWAY_BASE_URL": url,
            "OPENGATEWAY_API_KEY": "local-frame-stats",
        }
        for name in ("SystemRoot", "DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"):
            if name in os.environ:
                env[name] = os.environ[name]
        env.update(extra_env)
        for stale in (stats.with_suffix(".json"), stats.with_suffix(".txt")):
            stale.unlink(missing_ok=True)
        before = load()
        with open(out / f"run-{index}.log", "wb") as log:
            app = subprocess.Popen(
                [str(binary)], cwd=workspace, env=env, stdout=log, stderr=subprocess.STDOUT
            )
            peak_kb = 0
            deadline = time.monotonic() + RUN_TIMEOUT_S
            while app.poll() is None:
                if time.monotonic() > deadline:
                    app.kill()
                    app.wait()
                    raise SystemExit(f"run {index}: the app did not finish; see {log.name}")
                peak_kb = max(peak_kb, resident_kb(app.pid))
                time.sleep(0.5)
        report = stats.with_suffix(".json")
        if app.returncode != 0 or not report.exists():
            raise SystemExit(f"run {index}: exit {app.returncode}; see {out}/run-{index}.log")
        result = json.loads(report.read_text())
        result.update(load_before=before, load_after=load(), peak_rss_mb=peak_kb / 1024)
        return result
    finally:
        shutil.rmtree(base, ignore_errors=True)


SCENARIOS = {
    "base": scenario,
    "long-chat": long_chat_scenario,
    "source-control": source_control_scenario,
}


def heaviest(run):
    return max(run["load_before"], run["load_after"])


def one_round(args, binary, url, out, index, configs):
    """Run every configuration once, in turns; repeat the round while the machine is loaded."""
    order = list(configs) if index % 2 else list(reversed(configs))
    attempts = []
    for _ in range(1 + args.repeats):
        wait_for_load(args.max_load, args.wait_load)
        runs = {}
        for name in order:
            folder = out / name if len(configs) > 1 else out
            folder.mkdir(parents=True, exist_ok=True)
            runs[name] = run = run_once(binary, url, folder, index, configs[name], args.set)
            print(
                f"run {index}/{args.runs} {name}: "
                f"load {run['load_before']:.1f} -> {run['load_after']:.1f}",
                flush=True,
            )
        attempts.append(runs)
        if max(map(heaviest, runs.values())) <= args.max_load:
            break
    return min(attempts, key=lambda runs: max(map(heaviest, runs.values())))


def per_run(run, scenario_name, stage):
    """One run's median of a stage in a scenario, or its frame count for stage `frames`."""
    for section in run["sections"]:
        if section["name"] == scenario_name:
            if stage == "frames":
                return section["frames"]
            values = section["stages"].get(stage)
            return values and values["median_ms"]
    return None


def comparison(trial, rounds):
    """Round by round: the default beside the trial setting."""
    lines = [
        f"| Scenario | Measure | default | {trial} | {trial} higher in |",
        "| --- | --- | --- | --- | --- |",
    ]
    names = [s["name"] for s in rounds[0]["default"]["sections"] if s["name"] != "session"]
    for name in names:
        for stage in ("frames", *COMPARED):
            pairs = [(per_run(r["default"], name, stage), per_run(r[trial], name, stage))
                     for r in rounds]
            pairs = [(a, b) for a, b in pairs if a is not None and b is not None]
            if not pairs:
                continue
            higher = sum(b > a for a, b in pairs)
            lines.append(
                f"| {name} | {stage} | {statistics.median(a for a, _ in pairs):.2f} | "
                f"{statistics.median(b for _, b in pairs):.2f} | {higher} of {len(pairs)} |"
            )
    return "\n".join(lines) + "\n"


def resident_kb(pid):
    if os.name == "nt":
        return 0
    text = subprocess.run(
        ["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True, check=False
    ).stdout.strip()
    return int(text) if text.isdigit() else 0


def summarize(runs):
    """Across runs: the median of each run's median, p95 and p99, and the worst of all."""
    table = {}
    for run in runs:
        # "session" holds the start-up and set-up frames before the first named section.
        for section in (s for s in run["sections"] if s["name"] != "session"):
            for stage, values in section["stages"].items():
                table.setdefault((section["name"], stage), []).append(values)
    rows = []
    order = {name: i for i, name in enumerate(STAGES)}
    sections = list(dict.fromkeys(section for section, _ in table))
    for section, stage in sorted(table, key=lambda k: (sections.index(k[0]), order[k[1]])):
        values = table[(section, stage)]
        rows.append({
            "scenario": section,
            "stage": stage,
            "runs": len(values),
            "samples": sum(v["count"] for v in values),
            "median_ms": statistics.median(v["median_ms"] for v in values),
            "p95_ms": statistics.median(v["p95_ms"] for v in values),
            "p99_ms": statistics.median(v["p99_ms"] for v in values),
            "worst_ms": max(v["worst_ms"] for v in values),
        })
    return rows


def markdown(rows, runs):
    lines = [
        f"Measured on: {runs[0]['window']}",
        "",
        "Load average at the start and end of each run: "
        + ", ".join(f"{r['load_before']:.1f}/{r['load_after']:.1f}" for r in runs),
        "",
        "Peak resident memory (MB): " + ", ".join(f"{r['peak_rss_mb']:.0f}" for r in runs),
        "",
        "| Scenario | Stage | Runs | Samples | Median | p95 | p99 | Worst |",
        "| --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for r in rows:
        lines.append(
            f"| {r['scenario']} | {r['stage']} | {r['runs']} | {r['samples']} | "
            f"{r['median_ms']:.2f} | {r['p95_ms']:.2f} | {r['p99_ms']:.2f} | {r['worst_ms']:.2f} |"
        )
    return "\n".join(lines) + "\n"


def build():
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "-p", "lumen"], cwd=ROOT, check=True
    )
    target = os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target"))
    return Path(target) / "release" / ("lumen.exe" if os.name == "nt" else "lumen")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--binary", type=Path, help="a built release app (default: build one)")
    parser.add_argument("--set", choices=SCENARIOS, default="base", help="which scenarios")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--out", type=Path, help="where the reports go (default: a new folder)")
    parser.add_argument("--max-load", type=float, default=8.0)
    parser.add_argument("--wait-load", type=float, default=600.0, help="seconds to wait for it")
    parser.add_argument(
        "--repeats", type=int, default=2,
        help="times a run above --max-load is made again; the quietest attempt is kept",
    )
    parser.add_argument("--env", action="append", default=[], metavar="NAME=VALUE")
    parser.add_argument("--compare", choices=TRIALS, help="measure a GPU setting beside the default")
    args = parser.parse_args()
    binary = (args.binary or build()).resolve()
    out = (args.out or Path(tempfile.mkdtemp(prefix="lumen-frame-reports-"))).resolve()
    out.mkdir(parents=True, exist_ok=True)
    extra = dict(item.split("=", 1) for item in args.env)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Model)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    configs = {"default": extra}
    if args.compare:
        configs[args.compare] = {**extra, "LUMEN_FRAME_TRY": args.compare}
    rounds = [
        one_round(args, binary, url, out, index, configs) for index in range(1, args.runs + 1)
    ]
    server.shutdown()
    machine = f"{platform.system()} {platform.release()} {platform.machine()}"
    tables = {name: summarize([r[name] for r in rounds]) for name in configs}
    (out / "summary.json").write_text(json.dumps({"machine": machine, "rows": tables}, indent=1))
    text = "\n".join(
        f"## {name}\n\n{markdown(rows, [r[name] for r in rounds])}" for name, rows in tables.items()
    )
    if args.compare:
        text += f"\n## {args.compare} beside the default\n\n{comparison(args.compare, rounds)}"
    (out / "summary.md").write_text(text)
    print(text)
    print(f"reports: {out}", file=sys.stderr)


if __name__ == "__main__":
    main()
