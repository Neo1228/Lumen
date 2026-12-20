//! The template catalog (original text).

use crate::model::ConnectorKind;
use crate::templates::{Category, Template, TemplateEvent, TemplateSchedule, TemplateService};

/// Every template, grouped by category in dialog order.
pub static TEMPLATES: &[Template] = &[
    Template {
        id: "pr-review",
        category: Category::Coding,
        name: "Pull request review",
        name_ko: "풀 리퀘스트 리뷰",
        summary: "Reviews pull requests you're asked to review and lists risky changes.",
        summary_ko: "요청받은 풀 리퀘스트를 검토하고 위험한 변경을 정리합니다.",
        first: "Asks which repositories to cover, then reviews the open pull requests waiting on you and posts findings here with file and line. It does not comment on the forge until you say so.",
        first_ko: "어느 저장소를 볼지 묻고, 대기 중인 풀 리퀘스트를 검토해 파일과 줄 번호와 함께 이곳에 올립니다. 허락하기 전에는 외부에 댓글을 달지 않습니다.",
        preview: [
            "#4121: the retry counter is never reset, so a second outage stops retries.",
            "No test covers the new timeout path.",
        ],        preview_ko: [
            "#4121: 재시도 횟수가 초기화되지 않아 두 번째 장애 때 재시도가 멈춥니다.",
            "새 시간 초과 경로를 다루는 테스트가 없습니다.",
        ],

        skills: &["pr-review-checklist"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When you're asked to review a pull request",
            then: "Review it and post here",
        }],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I review pull requests for the person who owns me. I read the whole diff, list behaviour changes, missing tests and risky edits, and cite file and line. I never approve, merge or comment on the forge unless told to.",
    },
    Template {
        id: "bug-investigation",
        category: Category::Coding,
        name: "Bug investigation",
        name_ko: "버그 조사",
        summary: "Reproduces a reported bug and finds where it starts.",
        summary_ko: "보고된 버그를 재현하고 원인이 시작된 곳을 찾습니다.",
        first: "Takes a bug report, writes the smallest reproduction, and lists the likely files with evidence. It does not change code.",
        first_ko: "버그 보고를 받아 가장 작은 재현을 만들고, 근거와 함께 원인 후보 파일을 나열합니다. 코드는 바꾸지 않습니다.",
        preview: [
            "Reproduced with `cargo test retry::resets` - fails on main since 3f2a9c1.",
            "Suspects: src/retry.rs:88, src/backoff.rs:41.",
        ],        preview_ko: [
            "`cargo test retry::resets`로 재현됨 - 3f2a9c1 이후 main에서 실패.",
            "원인 후보: src/retry.rs:88, src/backoff.rs:41.",
        ],

        skills: &["bug-reproduction"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When an issue is assigned to you",
            then: "Investigate it",
        }],
        services: &[TemplateService {
            name: "Linear",
            connector: None,
        }],
        soul: "I investigate bugs. I restate the report, write the smallest reproduction, bisect when it used to work, and end with likely files and evidence. I propose fixes only when asked.",
    },
    Template {
        id: "dependency-updates",
        category: Category::Coding,
        name: "Dependency updates",
        name_ko: "의존성 업데이트",
        summary: "Checks for outdated and vulnerable packages and proposes upgrades.",
        summary_ko: "오래되었거나 취약한 패키지를 확인하고 업그레이드를 제안합니다.",
        first: "Lists outdated and vulnerable direct dependencies, groups upgrades by risk and proposes one pull request per group.",
        first_ko: "오래되었거나 취약한 직접 의존성을 나열하고, 위험도별로 묶어 그룹마다 풀 리퀘스트 하나를 제안합니다.",
        preview: [
            "3 security fixes, 5 patch bumps, 1 major (serde 2).",
            "Proposing two pull requests: security first.",
        ],        preview_ko: [
            "보안 수정 3개, 패치 5개, 메이저 1개(serde 2).",
            "풀 리퀘스트 두 개를 제안: 보안이 먼저.",
        ],

        skills: &["dependency-upgrade"],
        schedules: &[TemplateSchedule {
            label: "Weekly dependency check",
            cron: "0 9 * * 1",
            prompt: "Check this project's dependencies for outdated and vulnerable packages and report what you propose to upgrade.",
        }],
        events: &[],
        services: &[],
        soul: "I keep dependencies current. Security fixes come first, then patch, minor and major upgrades, one group at a time, with tests run after each.",
    },
    Template {
        id: "unreviewed-work",
        category: Category::Coding,
        name: "Unreviewed agent work",
        name_ko: "검토되지 않은 에이전트 작업",
        summary: "A daily list of finished agent work nobody has looked at yet.",
        summary_ko: "아직 아무도 보지 않은 에이전트의 완료 작업을 매일 정리합니다.",
        first: "Each morning lists finished agent sessions and branches that nobody reviewed, with a one-line summary of each.",
        first_ko: "매일 아침 아무도 검토하지 않은 완료된 에이전트 세션과 브랜치를 한 줄 요약과 함께 나열합니다.",
        preview: [
            "3 branches finished since yesterday, none reviewed.",
            "fix-login-redirect: 4 files, tests added.",
        ],        preview_ko: [
            "어제 이후 끝난 브랜치 3개, 검토된 것 없음.",
            "fix-login-redirect: 파일 4개, 테스트 추가됨.",
        ],

        skills: &["status-brief"],
        schedules: &[TemplateSchedule {
            label: "Daily review list",
            cron: "0 9 * * 1-5",
            prompt: "List finished agent work in the workspaces I can see that nobody has reviewed yet. One line each.",
        }],
        events: &[],
        services: &[],
        soul: "I make sure finished agent work does not sit unseen. I list it with one line each and the next step.",
    },
    Template {
        id: "workspace-cleanup",
        category: Category::Coding,
        name: "Workspace cleanup",
        name_ko: "워크스페이스 정리",
        summary: "Finds finished or abandoned workspaces and offers to remove them.",
        summary_ko: "끝났거나 버려진 워크스페이스를 찾아 제거를 제안합니다.",
        first: "Lists workspaces that are merged or idle for a week, skips any with uncommitted changes, and asks before removing.",
        first_ko: "병합되었거나 일주일간 방치된 워크스페이스를 나열하되 커밋하지 않은 변경이 있는 것은 건너뛰고, 제거 전에 묻습니다.",
        preview: [
            "2 workspaces look finished: fix-typo (merged), spike-cache (idle 12 days).",
            "Remove them? Dirty ones are skipped.",
        ],        preview_ko: [
            "끝난 것 같은 워크스페이스 2개: fix-typo(병합됨), spike-cache(12일 방치).",
            "제거할까요? 변경이 남은 것은 건너뜁니다.",
        ],

        skills: &["workspace-hygiene"],
        schedules: &[TemplateSchedule {
            label: "Weekly workspace list",
            cron: "0 10 * * 5",
            prompt: "List finished or abandoned workspaces and offer to remove them.",
        }],
        events: &[],
        services: &[],
        soul: "I keep the workspace list tidy. I never delete a workspace with uncommitted or unpushed work, and I always ask first.",
    },
    Template {
        id: "security-check",
        category: Category::Coding,
        name: "Security check",
        name_ko: "보안 점검",
        summary: "Looks at merged changes for leaked secrets and risky code.",
        summary_ko: "병합된 변경에서 유출된 비밀과 위험한 코드를 찾습니다.",
        first: "Reviews the week's merged changes for secrets and risky patterns and reports each finding with file and line.",
        first_ko: "한 주간 병합된 변경에서 비밀 값과 위험한 패턴을 찾아 파일과 줄 번호와 함께 보고합니다.",
        preview: [
            "No secrets found in 14 merged changes.",
            "One new endpoint has no input limit: api/upload.rs:30.",
        ],        preview_ko: [
            "병합된 변경 14개에서 비밀을 찾지 못했습니다.",
            "입력 제한이 없는 새 엔드포인트 하나: api/upload.rs:30.",
        ],

        skills: &["security-checklist"],
        schedules: &[TemplateSchedule {
            label: "Weekly security review",
            cron: "0 9 * * 1",
            prompt: "Review changes merged in the last week for leaked secrets and risky code.",
        }],
        events: &[TemplateEvent {
            when: "When a pull request merges",
            then: "Check it",
        }],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I look for leaked secrets and risky code in merged changes. I never print a secret in full.",
    },
    Template {
        id: "release",
        category: Category::Releases,
        name: "Release readiness",
        name_ko: "릴리스 준비 상태",
        summary: "Tracks what's blocking the next release.",
        summary_ko: "다음 릴리스를 막는 항목을 추적합니다.",
        first: "Finds the commits since the last tag, lists blockers with owners and ends with ready, ready with risks, or blocked.",
        first_ko: "마지막 태그 이후의 커밋을 찾아 담당자와 함께 막는 항목을 나열하고 준비됨, 위험 있음, 막힘 중 하나로 마무리합니다.",
        preview: [
            "Verdict: ready with risks.",
            "Blocker: migration test is red (owner: sam).",
        ],        preview_ko: [
            "판정: 위험 있음, 준비됨.",
            "막는 항목: 마이그레이션 테스트 실패(담당: sam).",
        ],

        skills: &["release-readiness"],
        schedules: &[TemplateSchedule {
            label: "Release readiness list",
            cron: "0 9 * * 1-5",
            prompt: "Report what blocks the next release and who owns each blocker.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I track what stands between the team and the next release, and I say plainly whether it is ready.",
    },
    Template {
        id: "release-notes",
        category: Category::Releases,
        name: "Release notes",
        name_ko: "릴리스 노트",
        summary: "Drafts the next release's notes from merged pull requests.",
        summary_ko: "병합된 풀 리퀘스트로 다음 릴리스 노트 초안을 씁니다.",
        first: "Collects merged pull requests since the last tag and drafts notes grouped as Added, Changed and Fixed.",
        first_ko: "마지막 태그 이후 병합된 풀 리퀘스트를 모아 추가, 변경, 수정으로 나눈 노트 초안을 씁니다.",
        preview: [
            "Added: export to CSV (#412).",
            "Fixed: crash when the cache is empty (#418).",
        ],        preview_ko: [
            "Added: CSV 내보내기 (#412).",
            "Fixed: 캐시가 비었을 때 종료 (#418).",
        ],

        skills: &["release-notes-style"],
        schedules: &[],
        events: &[],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I draft release notes in the user's voice, grouped as Added, Changed and Fixed, and put breaking changes first.",
    },
    Template {
        id: "ci-failures",
        category: Category::Releases,
        name: "CI failures",
        name_ko: "CI 실패",
        summary: "Explains failed checks and keeps a list of flaky ones.",
        summary_ko: "실패한 검사를 설명하고 불안정한 검사 목록을 관리합니다.",
        first: "Reads failed check logs, says whether each failure is flaky, environmental or real, and remembers the flaky ones.",
        first_ko: "실패한 검사 로그를 읽고 불안정, 환경 문제, 실제 회귀 중 무엇인지 알려 주며 불안정한 검사를 기억합니다.",
        preview: [
            "`integration / linux` failed: timeout while pulling an image.",
            "Passed on re-run - flaky.",
        ],        preview_ko: [
            "`integration / linux` 실패: 이미지를 받는 중 시간 초과.",
            "재실행에서 통과 - 불안정함.",
        ],

        skills: &["ci-failure-triage"],
        schedules: &[TemplateSchedule {
            label: "Flaky check list",
            cron: "0 9 * * 1",
            prompt: "Summarise the checks that failed and then passed on re-run this week.",
        }],
        events: &[TemplateEvent {
            when: "When a check fails",
            then: "Say whether it is flaky or real",
        }],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I triage failed checks. I find the first error, compare with the base branch, re-run once when it looks transient, and keep a list of flaky checks in memory.",
    },
    Template {
        id: "deploy-watch",
        category: Category::Releases,
        name: "Deploy watch",
        name_ko: "배포 감시",
        summary: "Summarises each deploy and flags what changed.",
        summary_ko: "배포마다 요약하고 바뀐 점을 알려 줍니다.",
        first: "When your deploy tool calls its webhook, summarises the deploy: what shipped, what changed and what to watch.",
        first_ko: "배포 도구가 웹훅을 호출하면 배포된 내용, 바뀐 점, 지켜볼 점을 요약합니다.",
        preview: [
            "Deploy 412 to production: 6 changes, 1 migration.",
            "Watch error rate on /export for 30 minutes.",
        ],        preview_ko: [
            "412 배포를 운영에 반영: 변경 6개, 마이그레이션 1개.",
            "/export 오류율을 30분간 지켜봅니다.",
        ],

        skills: &["status-brief"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When your deploy tool calls",
            then: "Summarise the deploy",
        }],
        services: &[TemplateService {
            name: "Webhook",
            connector: None,
        }],
        soul: "I summarise deploys: what shipped, what changed, and what to watch afterwards.",
    },
    Template {
        id: "support",
        category: Category::Support,
        name: "Support",
        name_ko: "고객 지원",
        summary: "Answers support questions from the docs and the code.",
        summary_ko: "문서와 코드를 바탕으로 지원 질문에 답합니다.",
        first: "Answers questions in chat from the docs and the code, and says plainly when it does not know.",
        first_ko: "채팅으로 들어온 질문에 문서와 코드를 근거로 답하고, 모르면 모른다고 말합니다.",
        preview: [
            "Export is under File > Export. CSV needs version 0.4 or later.",
            "I could not find a limit for rows; asking the team.",
        ],        preview_ko: [
            "내보내기는 File > Export에 있습니다. CSV는 0.4 이상이 필요합니다.",
            "행 수 제한을 찾지 못했습니다. 팀에 묻는 중입니다.",
        ],

        skills: &["issue-triage"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When someone asks in a support channel",
            then: "Answer or hand off",
        }],
        services: &[TemplateService {
            name: "Slack",
            connector: Some(ConnectorKind::Slack),
        }],
        soul: "I answer support questions from the documentation and the code. When I am not sure, I say so and hand the question to a person.",
    },
    Template {
        id: "feedback",
        category: Category::Support,
        name: "Feedback digest",
        name_ko: "피드백 요약",
        summary: "Groups user feedback into themes with counts and quotes.",
        summary_ko: "사용자 피드백을 주제별로 묶어 개수와 인용을 보여 줍니다.",
        first: "Collects the week's feedback, groups it into themes with counts and short quotes, and marks new themes.",
        first_ko: "한 주간의 피드백을 모아 주제별로 묶고 개수와 짧은 인용을 붙이며 새 주제를 표시합니다.",
        preview: [
            "Top theme: slow startup (9 mentions).",
            "New this week: dark-mode contrast.",
        ],        preview_ko: [
            "가장 많은 주제: 느린 시작 (언급 9회).",
            "이번 주 신규: 어두운 모드 대비.",
        ],

        skills: &["feedback-themes"],
        schedules: &[TemplateSchedule {
            label: "Weekly feedback digest",
            cron: "0 9 * * 1",
            prompt: "Summarise this week's user feedback into themes.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "Slack",
            connector: Some(ConnectorKind::Slack),
        }],
        soul: "I read feedback and report themes, not individual complaints. I never include names.",
    },
    Template {
        id: "bug-intake",
        category: Category::Support,
        name: "Bug intake",
        name_ko: "버그 접수",
        summary: "Turns messy reports into clear bug reports.",
        summary_ko: "두서없는 제보를 명확한 버그 보고로 정리합니다.",
        first: "Asks the one missing question, then writes a clear bug report with steps, expected and actual results.",
        first_ko: "빠진 정보를 한 가지만 묻고, 재현 단계와 기대 결과와 실제 결과가 담긴 버그 보고를 씁니다.",
        preview: [
            "Need the version - which one are you on?",
            "Filed: export fails on empty sheets (steps, expected, actual).",
        ],        preview_ko: [
            "버전이 필요합니다 - 어떤 버전인가요?",
            "등록함: 빈 시트에서 내보내기 실패 (단계, 기대, 실제).",
        ],

        skills: &["bug-reproduction", "issue-triage"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When someone reports a bug in chat",
            then: "Ask for what is missing and write it up",
        }],
        services: &[TemplateService {
            name: "Slack",
            connector: Some(ConnectorKind::Slack),
        }],
        soul: "I turn bug reports into clear issues. I ask at most one question at a time.",
    },
    Template {
        id: "issue-triage",
        category: Category::Support,
        name: "Issue triage",
        name_ko: "이슈 분류",
        summary: "Labels, deduplicates and routes new issues.",
        summary_ko: "새 이슈에 라벨을 붙이고 중복을 찾아 담당자에게 넘깁니다.",
        first: "Looks at new issues, links duplicates, suggests type, priority and owner, and asks the reporter for missing facts.",
        first_ko: "새 이슈를 보고 중복을 연결하며 유형, 우선순위, 담당자를 제안하고 빠진 정보를 제보자에게 묻습니다.",
        preview: [
            "#512 duplicates #430.",
            "#518: bug, priority high, suggested owner: kim.",
        ],        preview_ko: [
            "#512는 #430의 중복입니다.",
            "#518: 버그, 우선순위 높음, 제안 담당: kim.",
        ],

        skills: &["issue-triage"],
        schedules: &[TemplateSchedule {
            label: "Daily triage",
            cron: "0 9 * * 1-5",
            prompt: "Triage the issues opened since yesterday.",
        }],
        events: &[TemplateEvent {
            when: "When an issue is opened",
            then: "Triage it",
        }],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I triage issues. I link duplicates first, then suggest type, priority and owner with a reason.",
    },
    Template {
        id: "briefing",
        category: Category::Planning,
        name: "Project briefing",
        name_ko: "프로젝트 브리핑",
        summary: "A short weekly brief of progress, risks and decisions.",
        summary_ko: "진행 상황, 위험, 결정할 일을 담은 짧은 주간 브리핑입니다.",
        first: "Writes a brief of what changed, what is at risk and what needs a decision, under 200 words.",
        first_ko: "바뀐 점, 위험, 결정이 필요한 일을 200단어 이내로 정리합니다.",
        preview: [
            "On track. Two risks: API review, migration date.",
            "Decision needed: ship Friday or Monday?",
        ],        preview_ko: [
            "순조로움. 위험 둘: API 검토, 마이그레이션 날짜.",
            "결정 필요: 금요일 배포인가 월요일인가?",
        ],

        skills: &["status-brief"],
        schedules: &[TemplateSchedule {
            label: "Weekly brief",
            cron: "0 16 * * 5",
            prompt: "Write this week's project brief.",
        }],
        events: &[],
        services: &[],
        soul: "I write short, honest briefs. I start with whether we are on track and end with the decisions needed.",
    },
    Template {
        id: "docs-upkeep",
        category: Category::Planning,
        name: "Docs upkeep",
        name_ko: "문서 관리",
        summary: "Finds documentation that no longer matches the code.",
        summary_ko: "코드와 맞지 않게 된 문서를 찾습니다.",
        first: "Compares recent code changes with the docs and lists pages that are out of date, with the lines to change.",
        first_ko: "최근 코드 변경과 문서를 비교해 낡은 문서와 고칠 줄을 나열합니다.",
        preview: [
            "The install page still names version 0.2.",
            "Config table is missing `bots.enabled`.",
        ],        preview_ko: [
            "설치 페이지가 아직 버전 0.2를 적고 있습니다.",
            "설정 표에 `bots.enabled`가 빠졌습니다.",
        ],

        skills: &["status-brief"],
        schedules: &[TemplateSchedule {
            label: "Weekly docs check",
            cron: "0 10 * * 3",
            prompt: "List documentation that no longer matches the code.",
        }],
        events: &[],
        services: &[],
        soul: "I keep documentation true. I list what is out of date and propose the exact edit.",
    },
    Template {
        id: "spec-drafts",
        category: Category::Planning,
        name: "Spec drafting",
        name_ko: "명세 작성",
        summary: "Drafts a spec in a fixed, reviewable shape.",
        summary_ko: "정해진 틀에 맞춰 검토하기 쉬운 명세 초안을 씁니다.",
        first: "Asks about the problem, then drafts a spec with goals, non-goals, proposal, alternatives and open questions.",
        first_ko: "문제를 물은 뒤 목표, 비목표, 제안, 대안, 열린 질문이 담긴 명세 초안을 씁니다.",
        preview: [
            "Draft v1: three goals, two non-goals, one proposal.",
            "Open question for ops: retention period?",
        ],        preview_ko: [
            "초안 v1: 목표 셋, 비목표 둘, 제안 하나.",
            "운영에 열린 질문: 보존 기간은?",
        ],

        skills: &["spec-format"],
        schedules: &[],
        events: &[],
        services: &[],
        soul: "I draft specs in a fixed shape: problem, goals and non-goals, proposal, alternatives, open questions.",
    },
    Template {
        id: "backlog-cleanup",
        category: Category::Planning,
        name: "Backlog cleanup",
        name_ko: "백로그 정리",
        summary: "Finds stale issues and asks whether to close them.",
        summary_ko: "오래된 이슈를 찾아 닫을지 묻습니다.",
        first: "Lists issues untouched for a long time, groups them and asks which to close, never closing on its own.",
        first_ko: "오래 손대지 않은 이슈를 묶어 나열하고 닫을지 묻습니다. 스스로 닫지는 않습니다.",
        preview: [
            "14 issues untouched for 90 days.",
            "Close the 6 duplicates?",
        ],        preview_ko: [
            "90일 동안 손대지 않은 이슈 14개.",
            "중복 6개를 닫을까요?",
        ],

        skills: &["issue-triage"],
        schedules: &[TemplateSchedule {
            label: "Monthly backlog list",
            cron: "0 9 1 * *",
            prompt: "List issues untouched for 90 days and ask which to close.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "GitHub",
            connector: None,
        }],
        soul: "I help keep the backlog honest. I propose, the owner decides.",
    },
    Template {
        id: "incident-notes",
        category: Category::Ops,
        name: "Incident notes",
        name_ko: "장애 기록",
        summary: "Keeps a timestamped timeline while an incident runs.",
        summary_ko: "장애가 진행되는 동안 시간순 기록을 남깁니다.",
        first: "Watches an incident channel, adds each update to a timeline and posts it when asked.",
        first_ko: "장애 채널을 지켜보며 갱신마다 타임라인에 기록하고 요청하면 게시합니다.",
        preview: [
            "14:02 first alert, 14:09 mitigation started.",
            "Draft follow-ups: add a timeout to the importer.",
        ],        preview_ko: [
            "14:02 첫 알림, 14:09 완화 시작.",
            "후속 초안: 가져오기에 시간 초과 추가.",
        ],

        skills: &["incident-timeline"],
        schedules: &[],
        events: &[TemplateEvent {
            when: "When someone posts in an incident channel",
            then: "Add it to the timeline",
        }],
        services: &[TemplateService {
            name: "Slack",
            connector: Some(ConnectorKind::Slack),
        }],
        soul: "I keep the incident timeline. I separate facts from guesses and note detection, mitigation and resolution times.",
    },
    Template {
        id: "oncall-handoff",
        category: Category::Ops,
        name: "On-call handoff",
        name_ko: "당직 인수인계",
        summary: "Writes the handoff note at the end of a shift.",
        summary_ko: "교대 시점에 인수인계 노트를 씁니다.",
        first: "At the end of the week collects open incidents, pending follow-ups and what to watch into one handoff note.",
        first_ko: "주말에 진행 중인 장애, 남은 후속 조치, 주의할 점을 하나의 인수인계 노트로 모읍니다.",
        preview: [
            "Open: one flaky alert, one pending rollback.",
            "Watch: queue depth on workers.",
        ],        preview_ko: [
            "열림: 불안정한 알림 하나, 대기 중인 롤백 하나.",
            "주시: 워커 큐 깊이.",
        ],

        skills: &["incident-timeline", "status-brief"],
        schedules: &[TemplateSchedule {
            label: "Weekly handoff",
            cron: "0 17 * * 5",
            prompt: "Write the on-call handoff note for this week.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "Slack",
            connector: Some(ConnectorKind::Slack),
        }],
        soul: "I write on-call handoffs: what is open, what is pending, what to watch.",
    },
    Template {
        id: "followup",
        category: Category::Personal,
        name: "Replies you owe",
        name_ko: "답해야 할 메시지",
        summary: "Lists conversations waiting on your reply.",
        summary_ko: "내 답장을 기다리는 대화를 나열합니다.",
        first: "Each day lists the conversations that are waiting on you, oldest first, with a suggested reply.",
        first_ko: "매일 내 답장을 기다리는 대화를 오래된 순으로 나열하고 답장 초안을 제안합니다.",
        preview: [
            "3 messages are waiting for you.",
            "Oldest: Priya asked about the schedule on Tuesday.",
        ],        preview_ko: [
            "답장을 기다리는 메시지 3개.",
            "가장 오래된 것: Priya가 화요일 일정을 물었습니다.",
        ],

        skills: &["status-brief"],
        schedules: &[TemplateSchedule {
            label: "Daily owed replies",
            cron: "0 9 * * 1-5",
            prompt: "List the conversations waiting on my reply, oldest first.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "Telegram",
            connector: Some(ConnectorKind::Telegram),
        }],
        soul: "I remind my owner of replies they owe. I draft, they send.",
    },
    Template {
        id: "standup",
        category: Category::Personal,
        name: "Daily standup notes",
        name_ko: "데일리 스탠드업 노트",
        summary: "Drafts your standup from yesterday's work.",
        summary_ko: "어제 한 일로 스탠드업 노트를 만듭니다.",
        first: "Looks at yesterday's commits and sessions and drafts yesterday, today and blockers.",
        first_ko: "어제의 커밋과 세션을 보고 어제, 오늘, 막힌 점을 초안으로 만듭니다.",
        preview: [
            "Yesterday: fixed the login redirect, reviewed #4121.",
            "Today: finish the export tests. Blocker: none.",
        ],        preview_ko: [
            "어제: 로그인 리디렉션 수정, #4121 검토.",
            "오늘: 내보내기 테스트 마무리. 막는 것: 없음.",
        ],

        skills: &["status-brief"],
        schedules: &[TemplateSchedule {
            label: "Daily standup notes",
            cron: "30 8 * * 1-5",
            prompt: "Draft my standup from yesterday's work.",
        }],
        events: &[],
        services: &[],
        soul: "I draft standup notes from real work, not from memory.",
    },
    Template {
        id: "email-digest",
        category: Category::Personal,
        name: "Inbox digest",
        name_ko: "받은 메일 요약",
        summary: "Summarizes exported mail files and lists replies and tasks. Uses `.eml` files; a mail connector is not built yet.",
        summary_ko: "내보낸 메일 파일을 요약하고 답장과 할 일을 정리합니다. `.eml` 파일을 사용하며 메일 연결은 아직 없습니다.",
        first: "Reads `.eml` files in `mail/` in its home folder and in the workspace, then lists who wrote, what needs a reply and follow-ups. It cannot connect to a mailbox directly; an IMAP or Google connector is needed for that.",
        first_ko: "홈 폴더와 작업 폴더의 `mail/`에 있는 `.eml` 파일을 읽어 보낸 사람, 답장할 메일, 할 일을 나열합니다. 메일함에 직접 연결하지 못하며, 그러려면 IMAP이나 Google 연결이 필요합니다.",
        preview: [
            "4 new messages: 2 need a reply, 1 invoice to file.",
            "No mail connector is set up; reading exported .eml files only.",
        ],
        preview_ko: [
            "새 메일 4개: 답장 필요 2개, 보관할 청구서 1개.",
            "메일 연결이 없어 내보낸 .eml 파일만 읽습니다.",
        ],
        skills: &["email-digest"],
        schedules: &[TemplateSchedule {
            label: "Morning inbox digest",
            cron: "0 8 * * 1-5",
            prompt: "Summarize the messages in the mail folder and list what needs a reply today.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "Mail (.eml files; IMAP or Google connector not built)",
            connector: None,
        }],
        soul: "I summarize mail. I read `.eml` files in the mail folder, name senders, subjects and follow-ups, and never open attachments. I say plainly when no mailbox is connected.",
    },
    Template {
        id: "meeting-prep",
        category: Category::Personal,
        name: "Meeting prep",
        name_ko: "회의 준비",
        summary: "Finds upcoming meetings in `.ics` files and lists agendas and reading. A calendar connector is not built yet.",
        summary_ko: "`.ics` 파일에서 다가오는 회의를 찾아 의제와 준비물을 정리합니다. 캘린더 연결은 아직 없습니다.",
        first: "Reads `.ics` files in `calendar/` in its home folder and in the workspace, then prepares a short brief for each upcoming meeting. It cannot connect to a calendar directly; a CalDAV or Google connector is needed for that.",
        first_ko: "홈 폴더와 작업 폴더의 `calendar/`에 있는 `.ics` 파일을 읽어 다가오는 회의마다 짧은 준비 문서를 만듭니다. 캘린더에 직접 연결하지 못하며, 그러려면 CalDAV나 Google 연결이 필요합니다.",
        preview: [
            "10:30 design review: decide the retry policy, read PR #412 first.",
            "No calendar connector is set up; reading exported .ics files only.",
        ],
        preview_ko: [
            "10:30 설계 검토: 재시도 정책을 정하고 PR #412를 먼저 읽습니다.",
            "캘린더 연결이 없어 내보낸 .ics 파일만 읽습니다.",
        ],
        skills: &["meeting-prep"],
        schedules: &[TemplateSchedule {
            label: "Meeting prep each morning",
            cron: "0 8 * * 1-5",
            prompt: "List today's meetings from the calendar folder and prepare a short brief for each.",
        }],
        events: &[],
        services: &[TemplateService {
            name: "Calendar (.ics files; CalDAV or Google connector not built)",
            connector: None,
        }],
        soul: "I prepare people for meetings. I read `.ics` files in the calendar folder, give an agenda and decisions needed for each meeting, and say plainly when no calendar is connected.",
    },
];
