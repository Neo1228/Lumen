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
        _ => return None,
    })
}
