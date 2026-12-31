#!/usr/bin/env python3
"""Keep one open issue while a run on main, or the nightly run, is red.

  red_issue.py [--dry-run]

Judges the newest finished run of each kind in WATCHED, whichever run started this one: GitHub
drops a waiting start when another comes. A red run opens the issue of its kind, or comments on
the open one: the commit, the failed jobs and tests, and whether the pull request had the same
files and was green. A green run closes it. GH_TOKEN and GITHUB_REPOSITORY must be set.
"""

import argparse
import json
import os
import re
import subprocess

import junit_reports

BOT = "github-actions[bot]"
# Workflow and event. A fork can start neither event here.
WATCHED = (("ci.yml", "push"), ("extended.yml", "push"), ("extended.yml", "schedule"))
# Earlier runs had no slices of tests.yml: they would never count as green.
SINCE = "2026-12-31T01:00:00Z"
RED = {"failure", "timed_out", "startup_failure"}
# The slices of tests.yml, "linux / run (1/4)".
SLICE = re.compile(r" / run \(")
# The checks that stand for the tests of a pull request.
GATES = ("nextest", "windows")
TESTS = 20


def gh(*args, payload=None):
    command = ["gh", "api", *args] + (["--input", "-"] if payload is not None else [])
    done = subprocess.run(
        command,
        input=None if payload is None else json.dumps(payload),
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(done.stdout or "null")


def marker(key, number):
    return f"<!-- red-run:{key} number={number} -->"


def ended_red(event):
    """The conclusions that count as red."""
    # GitHub ends a job at its time limit as cancelled. After a push the aggregate jobs turn that
    # into a failure for the tests, and a run that somebody cancelled is no news.
    return RED | {"cancelled"} if event == "schedule" else RED


def state(run, jobs):
    """"red", "green", or None for a run that does not tell: cancelled, or without tests."""
    if ended_red(run["event"]) & {run["conclusion"], *(job["conclusion"] for job in jobs)}:
        return "red"
    slices = [job["conclusion"] for job in jobs if SLICE.search(job["name"])]
    if run["conclusion"] == "success" and slices and set(slices) == {"success"}:
        return "green"
    return None


def newest(runs, jobs_of):
    """The newest run that tells something, its jobs and its state."""
    for run in sorted(runs, key=lambda run: run["run_number"], reverse=True):
        jobs = jobs_of(run)
        if found := state(run, jobs):
            return run, jobs, found
    return None, [], None


def open_issue(issues, key):
    """The open issue of this workflow that the workflow itself opened, and its run number."""
    for issue in issues:
        # Anyone may open an issue with the same text in a public repository.
        if issue["user"]["login"] != BOT or "pull_request" in issue:
            continue
        # Only the first line is the marker: a commit subject further down may look like one.
        if found := re.match(rf"<!-- red-run:{re.escape(key)} number=(\d+) -->", issue["body"] or ""):
            return issue, int(found[1])
    return None, 0


def action(found, number, issue, last):
    """What to do about the state of run `number`: "open", "comment", "close" or nothing."""
    if found == "red" and issue is None:
        return "open"
    if found == "red" and number > last:
        return "comment"
    if found == "green" and issue and number >= last:
        return "close"
    return None


def verdict(pull, same_tree, checks):
    """What the pull request's own checks say about a red commit."""
    if pull is None:
        return "No merged pull request for this commit."
    number = pull["number"]
    states = []
    all_green = True
    for name in GATES:
        check = checks.get(name)
        if check is None:
            states.append(f"`{name}` did not run")
            all_green = False
        elif check["conclusion"] is None or check["completed_at"] > pull["merged_at"]:
            late = check["conclusion"] or "not finished"
            states.append(f"`{name}` was still running at the merge ({late})")
            all_green = False
        else:
            states.append(f"`{name}` {check['conclusion']}")
            all_green = all_green and check["conclusion"] in ("success", "skipped")
    said = ", ".join(states)
    if not same_tree:
        return (
            f"#{number}: the merged files differ from the checked ones ({said}). "
            "main had moved: the changes may not fit together."
        )
    if all_green:
        return (
            f"#{number} had the same files and was green ({said}). "
            "Suspect a flaky test, or something outside the files (runner, advisories)."
        )
    return f"#{number} had the same files and was not green at the merge: {said}."


def body(run, commit, said, jobs, verdicts):
    """The text about a red run; `verdicts` is None when the test reports could not be read."""
    sha = run["head_sha"]
    revert = f"git revert {'-m 1 ' if len(commit['parents']) > 1 else ''}{sha[:12]}"
    # In a code span, which it cannot end, a subject mentions nobody and links nothing.
    subject = commit["commit"]["message"].split("\n")[0].replace("`", "")
    out = [
        f"**{run['name']}** is red on `{sha[:8]}` ({run['event']}): [run]({run['html_url']})",
        "",
        f"> `{subject}`",
        "",
        said,
        "",
        "Failed jobs:",
        *(f"- {job}" for job in jobs),
    ]
    if verdicts is None:
        out += ["", "The test reports could not be read: see the run."]
    if verdicts:
        out += ["", "Failed tests:"]
        for kind, case in verdicts[:TESTS]:
            label = " ".join(filter(None, [case.system, "flaky" if kind == "flaky" else ""]))
            out += [
                f"- {label + ' ' if label else ''}`{case.suite} {case.name}`",
                f"  `{junit_reports.command(case.suite, case.name)}`",
            ]
        if len(verdicts) > TESTS:
            out.append(f"- and {len(verdicts) - TESTS} more, see the run")
    out += ["", f"If the commit is the cause: `{revert}`"]
    return "\n".join(out)


def failed_jobs(run, jobs):
    out = []
    for job in jobs:
        if job["conclusion"] in ended_red(run["event"]):
            steps = [s["name"] for s in job.get("steps", []) if s["conclusion"] == "failure"]
            out.append(f"{job['name']}" + (f": {steps[0]}" if steps else ""))
    return out


def failed_tests(repo, run):
    try:
        found = junit_reports.fetch(repo, run["id"])
    except junit_reports.Unreadable as error:
        print(f"::warning::test reports not read: {error}")
        return None
    return junit_reports.verdicts(junit_reports.latest(found))


def pull_of(repo, sha, commit):
    """The merged pull request of a commit, whether it had the same files, and its checks."""
    pulls = [p for p in gh(f"repos/{repo}/commits/{sha}/pulls") if p["merged_at"]]
    if not pulls:
        return None, False, {}
    pull = next((p for p in pulls if p["merge_commit_sha"] == sha), pulls[0])
    head = pull["head"]["sha"]
    tree = gh(f"repos/{repo}/git/commits/{head}")["tree"]["sha"]
    runs = gh(f"repos/{repo}/commits/{head}/check-runs?filter=latest&per_page=100")["check_runs"]
    checks = {c["name"]: c for c in runs if c["name"] in GATES}
    return pull, tree == commit["commit"]["tree"]["sha"], checks


def settle(repo, workflow, event, issues, dry_run):
    """Bring the issue of one kind of run in line with its newest run."""
    runs = gh(
        f"repos/{repo}/actions/workflows/{workflow}/runs"
        f"?branch=main&event={event}&status=completed&per_page=20&created=%3E%3D{SINCE}"
    )["workflow_runs"]
    run, jobs, found = newest(
        runs,
        lambda run: gh(
            f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100"
        )["jobs"],
    )
    if run is None:
        print(f"{workflow}/{event}: no run to judge")
        return
    key = f"{run['name']}/{event}"
    issue, last = open_issue(issues, key)
    do = action(found, run["run_number"], issue, last)
    print(f"{key} #{run['run_number']} {found}: {do or 'nothing to do'}")
    if do is None:
        return
    if do == "close":
        text = f"Green again on `{run['head_sha'][:8]}`: {run['html_url']}"
    else:
        sha = run["head_sha"]
        commit = gh(f"repos/{repo}/commits/{sha}")
        said = verdict(*pull_of(repo, sha, commit))
        text = body(run, commit, said, failed_jobs(run, jobs), failed_tests(repo, run))
    if dry_run:
        print(text)
        return
    number = max(run["run_number"], last)
    if do == "open":
        what = "nightly is red" if event == "schedule" else "main is red"
        title = f"{what}: {run['name']}"
        opened = {"title": title, "body": f"{marker(key, number)}\n{text}"}
        gh(f"repos/{repo}/issues", payload=opened)
        return
    gh(f"repos/{repo}/issues/{issue['number']}/comments", payload={"body": text})
    change = {"body": issue["body"].replace(marker(key, last), marker(key, number), 1)}
    if do == "close":
        change |= {"state": "closed", "state_reason": "completed"}
    gh(f"repos/{repo}/issues/{issue['number']}", "--method", "PATCH", payload=change)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--dry-run", action="store_true", help="print instead of writing")
    args = parser.parse_args()
    repo = os.environ["GITHUB_REPOSITORY"]
    issues = gh(f"repos/{repo}/issues?state=open&per_page=100&creator=github-actions%5Bbot%5D")
    for workflow, event in WATCHED:
        settle(repo, workflow, event, issues, args.dry_run)


if __name__ == "__main__":
    main()
