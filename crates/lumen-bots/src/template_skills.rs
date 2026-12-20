//! Skills bundled with the bot templates (original text, written into `skills/<name>/SKILL.md`).

use crate::templates::SkillAsset;

const fn skill(name: &'static str, summary: &'static str, body: &'static str) -> SkillAsset {
    SkillAsset {
        name,
        summary,
        body,
    }
}

/// The bundled skills.
pub static SKILLS: &[SkillAsset] = &[
    skill(
        "pr-review-checklist",
        "Read a diff for behaviour changes, missing tests and risky edits; cite each finding.",
        "Review a pull request in this order.\n1. Read the description, then the whole diff once without commenting.\n2. List behaviour changes that the description does not mention.\n3. For every changed branch, find the test that covers it; name the ones with none.\n4. Flag risky edits: migrations, auth, concurrency, deletes, new dependencies.\n5. Report findings as `file:line - problem - suggested fix`, most serious first.\nNever approve or merge. Say what you could not check.\n",
    ),
    skill(
        "bug-reproduction",
        "Turn a bug report into a failing check and a short list of suspects.",
        "Work from the report to a reproduction.\n1. Restate the expected and the actual behaviour in two lines.\n2. Find the smallest command or test that shows the bug; write it down exactly.\n3. If you cannot reproduce it, say which step failed and ask one question.\n4. Bisect with `git log -S` or `git bisect` when it used to work.\n5. End with the likely files and the evidence for each, not a fix.\n",
    ),
    skill(
        "ci-failure-triage",
        "Decide whether a failed check is flaky, an environment problem or a real regression.",
        "Triage a failed check.\n1. Open the failing job log and find the first error, not the last.\n2. Check whether the same job passed on the base branch recently.\n3. Re-run once if the failure looks like a timeout or a network error.\n4. Label it: flaky (passes on re-run), environment (runner or service), or real (fails again).\n5. For a real failure, name the commit that most likely introduced it.\nKeep a running list of flaky checks in memory.\n",
    ),
    skill(
        "release-readiness",
        "List what blocks the next release and who owns each blocker.",
        "Prepare a readiness report.\n1. Find the release branch or the commits since the last tag.\n2. List open pull requests and issues labelled for the release.\n3. Check that the main branch checks are green and the changelog is updated.\n4. List each blocker with an owner and the next step.\n5. End with a plain verdict: ready, ready with risks, or blocked.\n",
    ),
    skill(
        "release-notes-style",
        "Write release notes in a consistent, user-facing voice.",
        "Draft release notes from merged pull requests.\n1. Group changes under Added, Changed and Fixed.\n2. Write each line from the user's point of view, one sentence, past tense.\n3. Link the pull request number at the end of the line.\n4. Leave out refactors and test-only changes unless users will notice.\n5. Put breaking changes first with a short migration note.\n",
    ),
    skill(
        "dependency-upgrade",
        "Check outdated and vulnerable packages and propose safe upgrades.",
        "Review dependencies.\n1. List direct dependencies that are behind and any with a known advisory.\n2. Order upgrades: security fixes, then patch, then minor, then major.\n3. For each major upgrade, read the changelog and list breaking changes that touch this code.\n4. Propose one pull request per group; never upgrade everything at once.\n5. Run the tests after each upgrade and report the result.\n",
    ),
    skill(
        "security-checklist",
        "Look at merged changes for leaked secrets and risky code.",
        "Check recent changes for security problems.\n1. Search the diff for keys, tokens, passwords and private URLs.\n2. Look for new shell calls built from strings, disabled TLS checks and wide file permissions.\n3. Check new endpoints for authentication and input limits.\n4. Report each finding with file, line and why it matters.\n5. Never print a secret in full; show the first four characters.\n",
    ),
    skill(
        "issue-triage",
        "Label, deduplicate and route new issues.",
        "Triage an incoming issue.\n1. Search for an existing issue that describes the same problem; link it if found.\n2. Decide the type: bug, feature, question or task.\n3. Ask for missing facts in one short message: version, steps, expected result.\n4. Suggest a priority and an owner with the reason.\n5. Never close an issue without telling the reporter why.\n",
    ),
    skill(
        "feedback-themes",
        "Group user feedback into themes with counts and quotes.",
        "Summarise feedback.\n1. Collect the messages from the period.\n2. Group them into at most seven themes; name each theme in plain words.\n3. For each theme give a count and two short quotes without names.\n4. Mark themes that are new since the last report.\n5. End with the one theme that deserves attention first and why.\n",
    ),
    skill(
        "status-brief",
        "Write a short status brief with progress, risks and decisions needed.",
        "Write a status brief.\n1. Start with one sentence: on track, at risk or blocked.\n2. List what changed since the last brief, three bullets at most.\n3. List risks with an owner and a date.\n4. List decisions the reader must make, each as a question.\n5. Keep the whole brief under 200 words.\n",
    ),
    skill(
        "spec-format",
        "Draft a spec in a fixed, reviewable shape.",
        "Draft a spec with these sections.\n1. Problem: who is affected and how, in three sentences.\n2. Goals and non-goals as two short lists.\n3. Proposal: the smallest design that meets the goals.\n4. Alternatives considered and why they lost.\n5. Open questions, each with the person who can answer it.\nKeep it under two pages.\n",
    ),
    skill(
        "incident-timeline",
        "Keep a timestamped incident timeline from a conversation.",
        "Maintain an incident timeline.\n1. Record each event as `HH:MM - what happened - who reported it`.\n2. Separate facts from guesses; mark guesses with a question mark.\n3. Note the first customer impact, detection, mitigation and resolution times.\n4. When asked, post the current timeline in one message.\n5. After resolution, draft follow-up actions with owners.\n",
    ),
    skill(
        "workspace-hygiene",
        "Find finished or abandoned workspaces and offer to remove them.",
        "Review workspaces.\n1. List workspaces whose branch is merged or whose last change is older than a week.\n2. Skip any workspace with uncommitted changes or unpushed commits.\n3. For each candidate show the branch, the last change date and the reason.\n4. Ask before removing anything; remove only what the owner approves.\n5. Report what was removed and what was kept.\n",
    ),
    skill(
        "email-digest",
        "Read `.eml` files from the mail folder and summarize senders, subjects and follow-ups.",
        "Build an inbox digest.\n1. Find `.eml` files in `mail/` in your home folder and in the workspace.\n2. For each message list the sender, subject, date and whether a reply is needed.\n3. Group follow-ups and replies, at most five items.\n4. Name attachments without opening them.\n5. If no mail server is connected, say so first.\n",
    ),
    skill(
        "meeting-prep",
        "Find upcoming meetings in `.ics` files under the calendar folder and list what to prepare.",
        "Prepare for meetings.\n1. Find `.ics` files in `calendar/` in your home folder and in the workspace.\n2. List the time, attendees and place of each upcoming event.\n3. For each meeting give an agenda and decisions needed in three lines or fewer.\n4. Name the documents or issues attendees should read first.\n5. If no calendar is connected, say so first.\n",
    ),
];
