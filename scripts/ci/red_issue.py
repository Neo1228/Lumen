#!/usr/bin/env python3
"""Keep one open issue while a run on main, or the nightly run, is red.

  red_issue.py --run-id ID [--dry-run]

A red run opens the issue of its workflow, or comments on the open one: the commit, the failed
jobs and tests, and whether the pull request had the same files and was green. A later green run
of the same workflow closes it. GH_TOKEN and GITHUB_REPOSITORY must be set.
"""

import argparse
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

import junit_reports

BOT = "github-actions[bot]"
RED = {"failure", "timed_out", "startup_failure"}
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


def open_issue(issues, key):
    """The open issue of this workflow that the workflow itself opened, and its run number."""
    for issue in issues:
        # Anyone may open an issue with the same text in a public repository.
        if issue["user"]["login"] != BOT or "pull_request" in issue:
            continue
        if found := re.search(rf"<!-- red-run:{re.escape(key)} number=(\d+) -->", issue["body"] or ""):
            return issue, int(found[1])
    return None, 0


def action(run, issue, last):
    """What to do about a finished run: "open", "comment", "close" or nothing."""
    if run["event"] not in ("push", "schedule"):
        return None
    if run["conclusion"] in RED:
        return "comment" if issue else "open"
    # An older run may finish after a newer one; its green says nothing about that.
    if run["conclusion"] == "success" and issue and run["run_number"] >= last:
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
    sha = run["head_sha"]
    revert = f"git revert {'-m 1 ' if len(commit['parents']) > 1 else ''}{sha[:12]}"
    subject = commit["commit"]["message"].split("\n")[0]
    out = [
        f"**{run['name']}** is red on `{sha[:8]}` ({run['event']}): [run]({run['html_url']})",
        "",
        f"> {subject}",
        "",
        said,
        "",
        "Failed jobs:",
        *(f"- {job}" for job in jobs),
    ]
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


def failed_jobs(repo, run):
    jobs = gh(f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100")["jobs"]
    out = []
    for job in jobs:
        if job["conclusion"] in RED:
            steps = [s["name"] for s in job.get("steps", []) if s["conclusion"] == "failure"]
            out.append(f"{job['name']}" + (f": {steps[0]}" if steps else ""))
    return out


def failed_tests(repo, run):
    with tempfile.TemporaryDirectory() as folder:
        done = subprocess.run(
            ["gh", "run", "download", str(run["id"]), "--repo", repo, "--pattern", "junit-*"]
            + ["--dir", folder],
            capture_output=True,
            text=True,
        )
        # A run that failed before any test has no report to fetch.
        if done.returncode and "no artifact" not in done.stderr:
            print(f"::warning::test reports not read: {done.stderr.strip()}")
        found = junit_reports.cases(Path(folder))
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


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--dry-run", action="store_true", help="print instead of writing")
    args = parser.parse_args()
    repo = os.environ["GITHUB_REPOSITORY"]
    run = gh(f"repos/{repo}/actions/runs/{args.run_id}")
    key = f"{run['name']}/{run['event']}"
    issues = gh(f"repos/{repo}/issues?state=open&per_page=100&creator=github-actions%5Bbot%5D")
    issue, last = open_issue(issues, key)
    do = action(run, issue, last)
    print(f"{key} #{run['run_number']} {run['conclusion']}: {do or 'nothing to do'}")
    if do is None:
        return
    if do == "close":
        text = f"Green again on `{run['head_sha'][:8]}`: {run['html_url']}"
    else:
        sha = run["head_sha"]
        commit = gh(f"repos/{repo}/commits/{sha}")
        said = verdict(*pull_of(repo, sha, commit))
        text = body(run, commit, said, failed_jobs(repo, run), failed_tests(repo, run))
    if args.dry_run:
        print(text)
        return
    number = max(run["run_number"], last)
    if do == "open":
        what = "nightly is red" if run["event"] == "schedule" else "main is red"
        title = f"{what}: {run['name']}"
        opened = {"title": title, "body": f"{marker(key, number)}\n{text}"}
        gh(f"repos/{repo}/issues", payload=opened)
        return
    gh(f"repos/{repo}/issues/{issue['number']}/comments", payload={"body": text})
    change = {"body": issue["body"].replace(marker(key, last), marker(key, number))}
    if do == "close":
        change |= {"state": "closed", "state_reason": "completed"}
    gh(f"repos/{repo}/issues/{issue['number']}", "--method", "PATCH", payload=change)


if __name__ == "__main__":
    main()
