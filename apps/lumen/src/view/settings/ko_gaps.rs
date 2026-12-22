//! Korean text for fixed Settings sources the other tables missed: agent detection, browser, Git AI
//! actions, integrations, sharing, privacy and usage.

/// The Korean text for a source string of those panes, if there is one.
pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        // Chat & agent
        "No agents detected." => "감지된 에이전트가 없습니다.",
        "Set what agents can do without asking. Override individual agents below." => {
            "에이전트가 묻지 않고 할 수 있는 일을 정합니다. 아래에서 에이전트별로 바꿀 수 있습니다."
        }
        // Artifacts and sharing
        "Share HTML and Markdown files with your team and manage their public links." => {
            "HTML 및 Markdown 파일을 팀과 공유하고 공개 링크를 관리합니다."
        }
        "After publishing, copy the link and send it to your team." => {
            "게시한 뒤 링크를 복사해 팀에 보내세요."
        }
        "Choose a file to share" => "공유할 파일 선택",
        "Copy the public link" => "공개 링크 복사",
        "Enable artifact sharing above to publish HTML or Markdown files as public links." => {
            "위에서 아티팩트 공유를 켜면 HTML 또는 Markdown 파일을 공개 링크로 게시할 수 있습니다."
        }
        "Manage it in Lumen" => "Lumen에서 관리",
        "Open Artifacts from the sidebar to preview or remove links." => {
            "사이드바에서 아티팩트를 열어 링크를 미리 보거나 삭제하세요."
        }
        "Open an HTML or Markdown file and select Share as artifact, or ask an agent to share it." => {
            "HTML 또는 Markdown 파일을 열고 아티팩트로 공유를 선택하거나 에이전트에게 공유를 요청하세요."
        }
        "Preview, copy, and manage links shared through your account." => {
            "계정으로 공유한 링크를 미리 보고 복사하고 관리합니다."
        }
        "Where links go and the links you've published." => "링크가 향하는 곳과 게시한 링크입니다.",
        // Browser and computer use
        "Import browser cookies" => "브라우저 쿠키 가져오기",
        "Import cookies" => "쿠키 가져오기",
        "Install browser use skill" => "브라우저 사용 스킬 설치",
        "Install the Browser Use skill so agents can operate Lumen's browser." => {
            "에이전트가 Lumen 브라우저를 조작할 수 있도록 브라우저 사용 스킬을 설치하세요."
        }
        "Open computer use" => "컴퓨터 사용 열기",
        "Computer Use can control local apps and use existing browser sessions. Install the Lumen Computer Use skill and grant privacy permissions on macOS." => {
            "컴퓨터 사용은 로컬 앱을 제어하고 기존 브라우저 세션을 쓸 수 있습니다. Lumen 컴퓨터 사용 스킬을 설치하고 macOS에서 개인정보 권한을 허용하세요."
        }
        "Open in the system browser" => "시스템 브라우저에서 열기",
        "Open links from terminals, chats and Markdown without moving focus." => {
            "터미널, 채팅, Markdown의 링크를 포커스를 옮기지 않고 엽니다."
        }
        "Open web links in Lumen. Sign-in pages still use your system browser." => {
            "웹 링크를 Lumen에서 엽니다. 로그인 페이지는 계속 시스템 브라우저를 씁니다."
        }
        "Use ⌘⇧-click to open a link in Lumen instead of your system browser." => {
            "⌘⇧-클릭하면 시스템 브라우저 대신 Lumen에서 링크를 엽니다."
        }
        "Let agents inspect and operate app windows when you ask." => {
            "요청하면 에이전트가 앱 창을 살펴보고 조작하도록 합니다."
        }
        // Git AI actions
        "Command template" => "명령 템플릿",
        "Commit message" => "커밋 메시지",
        "Generate the commit message from staged changes." => {
            "스테이징한 변경 사항으로 커밋 메시지를 생성합니다."
        }
        "Pull request details" => "풀 리퀘스트 내용",
        "Generate the hosted review title and description." => {
            "호스팅 리뷰의 제목과 설명을 생성합니다."
        }
        "Branch name" => "브랜치 이름",
        "Rename Lumen-created branches from the initial agent task." => {
            "처음 에이전트 작업을 바탕으로 Lumen이 만든 브랜치 이름을 바꿉니다."
        }
        "Commit failure fixes" => "커밋 실패 수정",
        "Start an agent when a commit hook or git commit fails." => {
            "커밋 훅이나 git commit이 실패하면 에이전트를 시작합니다."
        }
        "Push failure fixes" => "푸시 실패 수정",
        "Start an agent when a pre-push hook or git push fails." => {
            "pre-push 훅이나 git push가 실패하면 에이전트를 시작합니다."
        }
        "Broken checks fixes" => "실패한 검사 수정",
        "Start an agent from failed hosted-review checks." => {
            "실패한 호스팅 리뷰 검사에서 에이전트를 시작합니다."
        }
        "Conflict resolution" => "충돌 해결",
        "Start an agent for local or hosted-review merge conflicts." => {
            "로컬 또는 호스팅 리뷰의 병합 충돌에 에이전트를 시작합니다."
        }
        "Review comment resolution" => "리뷰 댓글 처리",
        "Start an agent from selected unresolved PR or MR comments." => {
            "선택한 미해결 PR 또는 MR 댓글에서 에이전트를 시작합니다."
        }
        // Shortcut names
        "Copy file path" => "파일 경로 복사",
        "Copy relative file path" => "상대 파일 경로 복사",
        "Find in Browser" => "브라우저에서 찾기",
        "Go Back in Browser" => "브라우저에서 뒤로 가기",
        "Go Forward in Browser" => "브라우저에서 앞으로 가기",
        "Maximize Floating Workspace Panel" => "플로팅 워크스페이스 패널 최대화",
        "Minimize Floating Workspace Panel" => "플로팅 워크스페이스 패널 최소화",
        "New browser tab" => "새 브라우저 탭",
        "Reload Browser Page" => "브라우저 페이지 새로고침",
        "Rename worktree" => "워크트리 이름 바꾸기",
        "Toggle Agent Dashboard" => "에이전트 대시보드 전환",
        "Toggle Floating Terminal" => "플로팅 터미널 전환",
        "Toggle Word Wrap" => "자동 줄바꿈 전환",
        // Usage
        "tokens" => "토큰",
        "estimated" => "예상",
        "active days" => "활성 일수",
        "cached" => "캐시",
        "events" => "이벤트",
        "Cost excludes" => "비용 제외",
        "Reads ~/.claude/projects transcripts and ~/.claude usage limits." => {
            "~/.claude/projects 대화 기록과 ~/.claude 사용 한도를 읽습니다."
        }
        // Privacy and usage
        "Account sign-in, diagnostics, and sharing." => "계정 로그인, 진단, 공유입니다.",
        "Share work instantly and reach your desktop from Lumen Mobile wherever you are." => {
            "작업을 바로 공유하고, 어디서나 Lumen Mobile로 데스크톱에 접속하세요."
        }
        _ => return None,
    })
}
