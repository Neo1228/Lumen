#!/usr/bin/env python3
"""The history of the runs on main: how long they take, and which tests are flaky.

  ci_health.py --out ci-trend.jsonl

Takes the file of the last time from the newest `ci-trend` artifact of the default branch, adds
the pushes and nightly runs that finished since, writes it back and puts the tables into the job summary. The
workflow uploads the file again, so nothing is written into the repository. Nothing is
read from pull requests, whose reports anyone can write. GH_TOKEN and GITHUB_REPOSITORY must be
set.
"""

import argparse
import datetime
import io
import json
import os
import statistics
import subprocess
import zipfile
from pathlib import Path

import junit_reports

ARTIFACT = "ci-trend"
# Workflow and event. A fork can start neither event here.
RUNS = (("ci.yml", "push"), ("extended.yml", "push"), ("extended.yml", "schedule"))
SYSTEMS = ("linux", "windows", "macos")
# One token may make 1000 requests an hour and a run takes about 15; the rest comes next time.
MOST_RUNS = 40
# Test reports are kept 7 days.
LOOK_BACK = 6
KEEP_DAYS = 400
SUSPECT_DAYS = 30
# A month that is this much slower than the one before is worth a look.
SLOWER = 1.3


def gh(path, raw=False):
    command = ["gh", "api", "--allow-escape-sequences", path]
    done = subprocess.run(command, check=True, capture_output=True)
    return done.stdout if raw else json.loads(done.stdout)


def when(text):
    return datetime.datetime.fromisoformat(text.replace("Z", "+00:00"))


def seconds(start, end):
    return round((when(end) - when(start)).total_seconds())


def system_of(job):
    """The system of a `SYSTEM-tests / build` job of tests.yml."""
    caller = job["name"].split(" / ")[0]
    return next((s for s in SYSTEMS if s in caller), None)


def entry(run, jobs, cases):
    """One line of the history."""
    ends = [j["completed_at"] for j in jobs if j["completed_at"] and j["conclusion"] != "skipped"]
    compile_, test = {}, {}
    for job in jobs:
        for step in job.get("steps", []):
            if step["name"] == "Compile the tests" and step["conclusion"] == "success":
                if system := system_of(job):
                    compile_[system] = seconds(step["started_at"], step["completed_at"])
    for case in junit_reports.latest(cases):
        if case.system and not case.stressed:
            test[case.system] = test.get(case.system, 0) + case.seconds
    return {
        "id": run["id"],
        "attempt": run["run_attempt"],
        "workflow": run["name"],
        "event": run["event"],
        "created": run["created_at"],
        "conclusion": run["conclusion"],
        "wall": seconds(run["run_started_at"], max(ends)) if ends else 0,
        "compile": compile_,
        "test": {system: round(total) for system, total in test.items()},
        "bad": [[v, c.system, c.suite, c.name] for v, c in junit_reports.verdicts(cases)],
    }


def kind(line):
    return "nightly" if line["event"] == "schedule" else f"main: {line['workflow']}"


def middle(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def monthly(history):
    """One row for each month and kind of run."""
    groups = {}
    for line in history:
        groups.setdefault((line["created"][:7], kind(line)), []).append(line)
    rows = []
    for (month, name), lines in sorted(groups.items()):
        row = {
            "month": month,
            "kind": name,
            "runs": len(lines),
            "red": sum(line["conclusion"] != "success" for line in lines),
            "wall": middle([line["wall"] for line in lines]),
        }
        for field in ("compile", "test"):
            for system in SYSTEMS:
                row[f"{field} {system}"] = middle([line[field].get(system) for line in lines])
        rows.append(row)
    return rows


def suspects(history, now):
    """Tests that failed and passed when repeated."""
    since = now - datetime.timedelta(days=SUSPECT_DAYS)
    seen = {}
    for line in history:
        if when(line["created"]) < since:
            continue
        for verdict, system, suite, name in line["bad"]:
            found = seen.setdefault(
                (suite, name), {"systems": set(), "runs": 0, "repeated": 0, "last": ""}
            )
            found["systems"].add(system or "?")
            found["runs"] += 1
            found["repeated"] += verdict == "flaky"
            found["last"] = max(found["last"], line["created"][:10])
    out = [(t, f) for t, f in seen.items() if f["repeated"]]
    return sorted(out, key=lambda item: (-item[1]["runs"], item[0]))


def shown(value, per=1, unit=""):
    return "-" if value is None else f"{value / per:.0f}{unit}"


def report(history, now):
    rows = monthly(history)
    out = [
        "## CI by month (medians)",
        "",
        "| month | runs of | count | red | wall min | compile s linux / windows / macos "
        "| test min linux / windows / macos |",
        "|---|---|---:|---:|---:|---|---|",
    ]
    for row in rows:
        compile_ = " / ".join(shown(row[f"compile {s}"]) for s in SYSTEMS)
        test = " / ".join(shown(row[f"test {s}"], 60) for s in SYSTEMS)
        out.append(
            f"| {row['month']} | {row['kind']} | {row['runs']} | {row['red']} "
            f"| {shown(row['wall'], 60)} | {compile_} | {test} |"
        )
    found = suspects(history, now)
    out += ["", f"## Flaky tests of the last {SUSPECT_DAYS} days: {len(found)}", ""]
    if found:
        out += ["| test | systems | failing runs | passed when repeated | last |"]
        out += ["|---|---|---:|---:|---|"]
        for (suite, name), f in found[:30]:
            out.append(
                f"| `{suite} {name}` | {', '.join(sorted(f['systems']))} | {f['runs']} "
                f"| {f['repeated']} | {f['last']} |"
            )
    return "\n".join(out) + "\n"


def slower(history):
    """Warnings for a month whose runs on main take much longer than the month before."""
    last = {}
    out = []
    for row in monthly(history):
        if not row["kind"].startswith("main") or not row["wall"]:
            continue
        before = last.get(row["kind"])
        if before and row["wall"] > SLOWER * before["wall"]:
            out.append(
                f"{row['kind']}: median wall time {row['wall'] / 60:.0f} min in {row['month']}, "
                f"{before['wall'] / 60:.0f} min in {before['month']}"
            )
        last[row["kind"]] = row
    return out


def previous(repo):
    """The history file of the newest artifact that a run of the default branch uploaded."""
    about = gh(f"repos/{repo}")
    listed = gh(f"repos/{repo}/actions/artifacts?name={ARTIFACT}&per_page=30")["artifacts"]
    for artifact in listed:
        run = artifact["workflow_run"]
        # A fork's pull request can upload an artifact of this name, from a branch of any name.
        if (
            not artifact["expired"]
            and run["head_branch"] == about["default_branch"]
            and run["head_repository_id"] == about["id"]
        ):
            packed = gh(f"repos/{repo}/actions/artifacts/{artifact['id']}/zip", raw=True)
            with zipfile.ZipFile(io.BytesIO(packed)) as archive:
                text = archive.read(f"{ARTIFACT}.jsonl").decode()
            return [json.loads(line) for line in text.splitlines() if line]
    return []


def finished(repo, branch, since):
    for workflow, event in RUNS:
        for page in range(1, 6):
            runs = gh(
                f"repos/{repo}/actions/workflows/{workflow}/runs?status=completed"
                f"&branch={branch}&event={event}&per_page=100&page={page}&created=%3E%3D{since}"
            )["workflow_runs"]
            yield from (r for r in runs if r["conclusion"] not in ("cancelled", "skipped"))
            if len(runs) < 100:
                break


def read_run(repo, run):
    jobs = gh(f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100")["jobs"]
    return entry(run, jobs, junit_reports.fetch(repo, run["id"]))


def read_runs(repo, runs):
    """A line for each run that can be read. The next start tries the others again."""
    for run in runs:
        try:
            yield read_run(repo, run)
        except (junit_reports.Unreadable, subprocess.CalledProcessError) as error:
            print(f"::warning::run {run['id']} not read, left out: {error}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--out", type=Path, default=Path(f"{ARTIFACT}.jsonl"))
    args = parser.parse_args()
    repo = os.environ["GITHUB_REPOSITORY"]
    now = datetime.datetime.now(datetime.timezone.utc)
    history = previous(repo)
    known = {(line["id"], line["attempt"]) for line in history}
    since = (now - datetime.timedelta(days=LOOK_BACK)).date().isoformat()
    branch = gh(f"repos/{repo}")["default_branch"]
    new = [r for r in finished(repo, branch, since) if (r["id"], r["run_attempt"]) not in known]
    new.sort(key=lambda run: run["created_at"])
    added = list(read_runs(repo, new[:MOST_RUNS]))
    history += added
    print(f"{len(added)} runs added, {len(new) - len(added)} left for later")
    oldest = now - datetime.timedelta(days=KEEP_DAYS)
    history = [line for line in history if when(line["created"]) >= oldest]
    history.sort(key=lambda line: line["created"])
    args.out.write_text("".join(json.dumps(line) + "\n" for line in history))
    text = report(history, now)
    for line in slower(history):
        print(f"::warning::{line}")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write(text)
    else:
        print(text)


if __name__ == "__main__":
    main()
