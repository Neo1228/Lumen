//! Korean text of the Agents, Chats, Accounts, Automations and Git pull request rows.

/// The Korean text for a source string of those rows, if there is one.
pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        "New agents" => "새 에이전트",
        "Default agent" => "기본 에이전트",
        "Auto" => "자동",
        "No agent CLI found on PATH. Install one, then detect again." => {
            "PATH에서 에이전트 CLI를 찾지 못했습니다. 설치한 뒤 다시 감지하세요."
        }
        "The agent the catalog marks as default. Auto picks the first one found." => {
            "카탈로그에서 기본으로 표시할 에이전트입니다. 자동은 처음 찾은 것을 고릅니다."
        }
        "Permissions" => "권한",
        "What every agent may do without asking. Choosing one clears the per-agent exceptions." => {
            "모든 에이전트가 묻지 않고 할 수 있는 일입니다. 고르면 에이전트별 예외가 지워집니다."
        }
        "Ask before acting" => "실행 전에 묻기",
        "Approve edits" => "수정 자동 승인",
        "Full access" => "전체 권한",
        "Open agents as" => "에이전트 열기 방식",
        "Where an agent opens by default. Chat drives the agent through its structured protocol (Claude, Codex and agents that speak ACP); other agents always open in a terminal tab." => {
            "에이전트를 기본으로 어디에서 열지 정합니다. 채팅은 구조화된 프로토콜(Claude, Codex, ACP 에이전트)로 에이전트를 구동하며, 나머지 에이전트는 항상 터미널 탭에서 열립니다."
        }
        "Terminal" => "터미널",
        "Chat" => "채팅",
        "Check for agent updates" => "에이전트 업데이트 확인",
        "Once a day, look up the newest release of each installed agent and say when one is out. Updating always asks first and shows the command." => {
            "하루에 한 번 설치된 각 에이전트의 최신 릴리스를 조회해 새 버전이 나오면 알려 줍니다. 업데이트는 항상 먼저 묻고 명령을 보여 줍니다."
        }
        "Trust folders automatically" => "폴더 자동 신뢰",
        "Mark the folder as trusted before an agent with a trust prompt starts (Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi, Antigravity), so it cannot swallow the prompt. Lumen edits that agent's config file and keeps a .lumen-backup copy of it." => {
            "신뢰 확인이 있는 에이전트(Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi, Antigravity)를 시작하기 전에 폴더를 신뢰 폴더로 표시해 프롬프트가 묻히지 않게 합니다. Lumen이 해당 에이전트의 설정 파일을 수정하며 .lumen-backup 사본을 남깁니다."
        }
        "Hibernate idle agents" => "유휴 에이전트 절전",
        "Stop a finished agent in a background terminal tab once it has been quiet, and resume the same conversation when you open the tab. Works for Claude and Codex; the tab you are looking at never sleeps." => {
            "백그라운드 터미널 탭에서 작업을 마친 에이전트가 한동안 조용하면 멈추고, 탭을 열면 같은 대화를 이어갑니다. Claude와 Codex에서 동작하며 보고 있는 탭은 절전하지 않습니다."
        }
        "Hibernate after" => "절전까지 대기 시간",
        "How long a finished agent has to be quiet before its tab sleeps." => {
            "작업을 마친 에이전트가 얼마나 조용하면 탭을 절전할지 정합니다."
        }
        "5 minutes" => "5분",
        "15 minutes" => "15분",
        "30 minutes" => "30분",
        "1 hour" => "1시간",
        "2 hours" => "2시간",
        "4 hours" => "4시간",
        "Agent CLIs" => "에이전트 CLI",
        "No agents detected" => "감지된 에이전트 없음",
        "If one is installed, the probe may have timed out." => {
            "설치되어 있다면 감지 시간이 초과되었을 수 있습니다."
        }
        "Default" => "기본값",
        "Turned off" => "꺼짐",
        "Detect again" => "다시 감지",
        "Look for agent CLIs on PATH once more." => "PATH에서 에이전트 CLI를 다시 찾습니다.",
        "Status" => "상태",
        "Live agent state from hooks, OSC 7501 and window titles." => {
            "훅, OSC 7501, 창 제목에서 읽는 실시간 에이전트 상태입니다."
        }
        "Agent status hooks" => "에이전트 상태 훅",
        "Install Lumen's hook in each agent CLI config after one consent dialog. Feeds sidebar dots, notifications and the attention pill." => {
            "동의 대화상자 한 번 뒤 각 에이전트 CLI 설정에 Lumen 훅을 설치합니다. 사이드바 점, 알림, 주의 표시를 채웁니다."
        }
        "Chats" => "채팅",
        "Resume running chats on restart" => "재시작 시 진행 중이던 채팅 이어가기",
        "A reply that was cut off by closing the app is requested again when Lumen starts." => {
            "앱을 닫아 끊긴 답변을 Lumen을 시작할 때 다시 요청합니다."
        }
        "Continue when usage limits reset" => "사용 한도가 풀리면 이어가기",
        "After a rate or usage limit, send \u{201c}continue\u{201d} by itself once the provider says it has lifted." => {
            "요청 또는 사용 한도에 걸린 뒤 제공자가 풀렸다고 알리면 \u{201c}continue\u{201d}를 자동으로 보냅니다."
        }
        "Switch profile when a limit is hit" => "한도에 걸리면 프로필 전환",
        "After a rate or usage limit, move to the next provider profile. Needs two or more profiles." => {
            "요청 또는 사용 한도에 걸리면 다음 제공자 프로필로 옮깁니다. 프로필이 두 개 이상 필요합니다."
        }
        "Show Automations button" => "자동화 버튼 표시",
        "Keep the Automations button in the left rail. The Automations page stays in Settings." => {
            "왼쪽 레일에 자동화 버튼을 둡니다. 자동화 페이지는 설정에 남습니다."
        }
        "How automations work" => "자동화 작동 방식",
        "A schedule starts a prompt in the folder you pick. Missed runs follow the catch-up rule, and every run is kept in the history." => {
            "일정이 되면 고른 폴더에서 프롬프트를 시작합니다. 놓친 실행은 따라잡기 규칙을 따르고 모든 실행은 기록에 남습니다."
        }
        "Remove filler words" => "군더더기 말 제거",
        "Drop \u{201c}um\u{201d}, \u{201c}uh\u{201d} and \u{201c}er\u{201d} from English dictation before it reaches the message box." => {
            "영어 받아쓰기에서 \u{201c}um\u{201d}, \u{201c}uh\u{201d}, \u{201c}er\u{201d}를 메시지 입력창에 넣기 전에 뺍니다."
        }
        "Insert final newline" => "마지막 줄바꿈 넣기",
        "End non-empty files with a line break when you save. Off by default." => {
            "저장할 때 내용이 있는 파일을 줄바꿈으로 끝냅니다. 기본값은 꺼짐입니다."
        }
        "Trim trailing whitespace" => "줄 끝 공백 제거",
        "Remove spaces and tabs at the end of each line when you save. Off by default." => {
            "저장할 때 각 줄 끝의 공백과 탭을 지웁니다. 기본값은 꺼짐입니다."
        }
        "Branch name pattern" => "브랜치 이름 패턴",
        "How /worktree new names a branch when none is given. {user} is your git name, {date} is YYYYMMDD." => {
            "/worktree new에서 브랜치를 지정하지 않을 때의 이름 규칙입니다. {user}는 git 이름, {date}는 YYYYMMDD입니다."
        }
        "Pull requests" => "풀 리퀘스트",
        "Open pull requests as drafts" => "풀 리퀘스트를 초안으로 열기",
        "/git pr adds --draft, so reviewers are not asked until you mark it ready." => {
            "/git pr에 --draft를 붙여 준비됨으로 바꾸기 전에는 리뷰어에게 요청하지 않습니다."
        }
        "Terminal font size" => "터미널 글꼴 크기",
        "Terminal line height" => "터미널 줄 높이",
        "Terminal palette" => "터미널 팔레트",
        "Import color scheme" => "색 구성 가져오기",
        "Bundled schemes" => "기본 색 구성",
        "Terminal bell notifications" => "터미널 벨 알림",
        "Background fetch" => "백그라운드 가져오기",
        "Update the local base branch" => "로컬 베이스 브랜치 업데이트",
        "Branch prefix" => "브랜치 접두사",
        "Jira issue key case" => "Jira 이슈 키 대소문자",
        "Automatically rename branches and worktrees" => "브랜치와 워크트리 자동 이름 변경",
        "Worktree location" => "워크트리 위치",
        "Source control group order" => "소스 제어 그룹 순서",
        "Default comparison base" => "기본 비교 기준",
        "Delete branch on workspace removal" => "작업 공간 제거 시 브랜치 삭제",
        "Draft by default" => "기본값으로 초안",
        "Conventional commits" => "컨벤셔널 커밋",
        "Commit message instructions" => "커밋 메시지 지침",
        "Commit message prompt" => "커밋 메시지 프롬프트",
        "Agent browser use" => "에이전트 브라우저 사용",
        "Default home page" => "기본 홈페이지",
        "Default search engine" => "기본 검색 엔진",
        "Default zoom" => "기본 확대/축소",
        "Memory Saver" => "메모리 절약",
        "Clear browsing data" => "브라우징 데이터 지우기",
        "Computer use" => "컴퓨터 사용",
        "Saved hosts" => "저장된 호스트",
        "Import from SSH config" => "SSH 구성에서 가져오기",
        "Add host" => "호스트 추가",
        "Notifications permission" => "알림 권한",
        "Native menu bar" => "네이티브 메뉴 막대",
        "Translucent window" => "반투명 창",
        "Multiple windows" => "여러 창",
        "Pet" => "펫",
        "Put idle agents to sleep" => "유휴 에이전트 절전 모드",
        "App rail" => "앱 레일",
        "Activity Center" => "활동 센터",
        "Orchestration panel" => "오케스트레이션 패널",
        "Share destination" => "공유 대상",
        "Shared links" => "공유 링크",
        "Published links" => "게시한 링크",
        "Allow agents and the Lumen CLI to publish skill links" => {
            "에이전트와 Lumen CLI의 스킬 링크 게시 허용"
        }
        "Import skills from a link or bundle" => "링크 또는 번들에서 스킬 가져오기",
        "Installed skills" => "설치된 스킬",
        "Allow publishing public artifact links" => "공개 아티팩트 링크 게시 허용",
        "Show artifacts button" => "아티팩트 버튼 표시",
        "Artifacts listed" => "표시할 아티팩트 수",
        "Preview size" => "미리 보기 크기",
        "Default task source" => "기본 작업 소스",
        "Default task type" => "기본 작업 유형",
        "Default task state" => "기본 작업 상태",
        "Merge method" => "병합 방식",
        "Parallel workers" => "병렬 작업자",
        "Show actions" => "작업 표시",
        "Open link" => "링크 열기",
        "Use default behavior" => "기본 동작 사용",
        "Choose what a click does. Cmd/Ctrl-click always opens the link directly." => {
            "클릭 동작을 선택합니다. Cmd/Ctrl 클릭은 항상 링크를 바로 엽니다."
        }
        "Choose what a mouse-wheel click does on a detected terminal URL." => {
            "감지된 터미널 URL에서 휠 클릭의 동작을 선택합니다."
        }
        "File and URL link clicks" => "파일 및 URL 링크 클릭",
        "Choose how links and file paths open in terminals and chats." => {
            "터미널과 채팅에서 링크와 파일 경로가 열리는 방식을 선택합니다."
        }
        "Remote browsing" => "원격 브라우징",
        "Choose where remote workspace pages render." => {
            "원격 작업 공간 페이지가 렌더링되는 위치를 선택합니다."
        }
        "Leave blank to open an empty tab." => "비워 두면 빈 탭을 엽니다.",
        "Lowercase" => "소문자",
        "Uppercase key" => "대문자 키",
        "Changes first" => "변경 사항 먼저",
        "Staged first" => "스테이징 먼저",
        "Repository default" => "저장소 기본값",
        "Branch upstream" => "브랜치 업스트림",
        "Refresh the remote base and fast-forward the matching local branch when creating a workspace. Skip branches with uncommitted changes or local-only commits." => {
            "작업 공간을 만들 때 원격 베이스를 새로 고치고 일치하는 로컬 브랜치를 빨리 감기합니다. 커밋되지 않은 변경이나 로컬 전용 커밋이 있는 브랜치는 건너뜁니다."
        }
        "Choose PROJ-123 or proj-123 in suggested workspace and branch names. Existing and manually entered names stay unchanged." => {
            "제안된 작업 공간 및 브랜치 이름에서 PROJ-123 또는 proj-123을 선택합니다. 기존 이름과 직접 입력한 이름은 바뀌지 않습니다."
        }
        "When an agent starts, rename the generated branch (e.g. Nautilus) to match the task. Pushed and manually named branches stay unchanged." => {
            "에이전트가 시작되면 생성된 브랜치(예: Nautilus)를 작업에 맞게 이름을 바꿉니다. 푸시되었거나 수동으로 이름을 지정한 브랜치는 바뀌지 않습니다."
        }
        "Choose whether Staged Changes or Changes appear first in Source Control." => {
            "소스 제어에서 스테이징된 변경 사항과 변경 사항 중 어느 것을 먼저 표시할지 선택합니다."
        }
        "Compare commits against the repository default or the branch’s upstream. If there’s no upstream, use the repository default. Override per worktree in Git. PR and rebase targets stay unchanged." => {
            "커밋을 저장소 기본값 또는 브랜치 업스트림과 비교합니다. 업스트림이 없으면 저장소 기본값을 사용합니다. Git에서 워크트리별로 재정의할 수 있습니다. PR 및 리베이스 대상은 바뀌지 않습니다."
        }
        "Floating animated pet in the bottom-right corner." => {
            "오른쪽 아래에 떠다니는 애니메이션 펫입니다."
        }
        "Track agents across worktrees on a board or in a separate window." => {
            "보드나 별도 창에서 워크트리 전반의 에이전트를 추적합니다."
        }
        "Stop idle background agent terminals after a delay. Reopen to resume supported sessions." => {
            "유휴 백그라운드 에이전트 터미널을 일정 시간 후 중지합니다. 지원되는 세션은 다시 열면 재개됩니다."
        }
        "Run Codex chats with matching settings in one process." => {
            "동일한 설정의 Codex 채팅을 한 프로세스에서 실행합니다."
        }
        "Download a native runtime for faster startup and lower memory use." => {
            "더 빠른 시작과 적은 메모리 사용을 위해 네이티브 런타임을 다운로드합니다."
        }
        "Icon bar on the left edge for switching between workspaces and other pages." => {
            "작업 공간과 다른 페이지를 전환하기 위한 왼쪽 가장자리의 아이콘 바입니다."
        }
        "Unified inbox on the app rail for agents and bots that need your attention." => {
            "주의가 필요한 에이전트와 봇을 위한 앱 레일의 통합 받은 편지함입니다."
        }
        "New worktree card style" => "새 워크트리 카드 스타일",
        "Use the new worktree card layout." => "새 워크트리 카드 레이아웃을 사용합니다.",
        "Worktree card v2" => "워크트리 카드 v2",
        "Use the second worktree card layout." => "두 번째 워크트리 카드 레이아웃을 사용합니다.",
        "Ephemeral VMs" => "임시 VM",
        "Run untrusted work in short-lived virtual machines." => {
            "신뢰할 수 없는 작업을 짧게 유지되는 가상 머신에서 실행합니다."
        }
        "Show the orchestration dashboard in the app." => {
            "앱에 오케스트레이션 대시보드를 표시합니다."
        }
        "Mobile" => "모바일",
        "Control terminals and agents from your phone." => {
            "휴대폰에서 터미널과 에이전트를 제어합니다."
        }
        "Provider credentials also live under Accounts in Chat & agent. Linear settings live under Integrations › Linear." => {
            "제공자 자격 증명은 Chat & agent의 계정에도 있습니다. Linear 설정은 통합 › Linear에 있습니다."
        }
        "Provider accounts" => "제공자 계정",
        "Token storage" => "토큰 저장",
        "GitHub authentication via the gh CLI." => "gh CLI를 통한 GitHub 인증입니다.",
        "GitLab authentication via the glab CLI." => "glab CLI를 통한 GitLab 인증입니다.",
        "Bitbucket Cloud authentication with a saved API token or environment variables." => {
            "저장된 API 토큰 또는 환경 변수를 사용한 Bitbucket Cloud 인증입니다."
        }
        "Azure DevOps Repos authentication via token environment variables." => {
            "토큰 환경 변수를 통한 Azure DevOps Repos 인증입니다."
        }
        "Gitea authentication via API token environment variables." => {
            "API 토큰 환경 변수를 통한 Gitea 인증입니다."
        }
        "Connect Linear to browse and link issues." => {
            "이슈를 찾아보고 연결하려면 Linear를 연결하세요."
        }
        "Connect Jira Cloud or update Jira API token credentials." => {
            "Jira Cloud를 연결하거나 Jira API 토큰 자격 증명을 업데이트합니다."
        }
        _ => return None,
    })
}
