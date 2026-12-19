//! Korean text for the one-line group descriptions and the row copy aligned with the
//! reference in this pass. Looked up before the pane tables.

/// The Korean text for a group description or aligned row string, if there is one.
pub(in crate::view) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        // General / About
        "Language, sleep, menu bar and onboarding for this app." => {
            "이 앱의 언어, 절전, 메뉴 바, 둘러보기 설정입니다."
        }
        "Workspaces whose notifications are turned off." => "알림을 끈 워크스페이스입니다.",
        "Saving, editor, diff and Markdown options" => "저장, 편집기, diff, Markdown 옵션",
        "Its run history is deleted too." => "실행 기록도 함께 삭제됩니다.",
        "App version, build platform and release channel." => {
            "앱 버전, 빌드 플랫폼, 릴리스 채널입니다."
        }
        "Check for app updates and install a newer version." => {
            "앱 업데이트를 확인하고 새 버전을 설치합니다."
        }
        // Agent / Accounts / Voice
        "Defaults for new agents on this computer." => {
            "이 컴퓨터에서 새 에이전트가 쓰는 기본값입니다."
        }
        "Agent command-line tools found on PATH, and what each may do without asking." => {
            "PATH에서 찾은 에이전트 CLI와 각 도구가 묻지 않고 할 수 있는 일입니다."
        }
        "How running chats resume after a restart or usage limit." => {
            "다시 시작하거나 사용 한도에 걸린 뒤 진행 중인 채팅을 이어 가는 방식입니다."
        }
        "Model, reasoning effort, mode and approval for new chats." => {
            "새 채팅의 모델, 추론 강도, 모드, 승인 방식입니다."
        }
        "Provider profiles and the API keys and endpoints they use." => {
            "제공자 프로필과 각 프로필이 쓰는 API 키와 엔드포인트입니다."
        }
        "Add or edit a provider profile." => "제공자 프로필을 추가하거나 편집합니다.",
        "Dictation backend, language and model." => "받아쓰기 백엔드, 언어, 모델입니다.",
        // Editor / Terminal
        "Font size and wrapping for files and diffs." => "파일과 diff의 글꼴 크기와 줄 바꿈입니다.",
        "Keybindings, formatting and indentation for editable files." => {
            "편집 가능한 파일의 키 바인딩, 서식, 들여쓰기입니다."
        }
        "Restart the terminal session or open a new one when a pane stops responding." => {
            "터미널 창이 응답하지 않으면 세션을 다시 시작하거나 새로 엽니다."
        }
        "Running terminal limits, shell history and keyboard behavior." => {
            "실행 중인 터미널 제한, 셸 기록, 키보드 동작입니다."
        }
        "Shell program used for new terminal panes." => "새 터미널 창에 쓰는 셸 프로그램입니다.",
        "Font, line height, palette and imported colour schemes." => {
            "글꼴, 줄 높이, 색상표, 가져온 색 구성표입니다."
        }
        "Bell notifications and scrollback size." => "벨 알림과 스크롤백 크기입니다.",
        // Git / Repository
        "Repository root, current branch and origin remote." => {
            "저장소 루트, 현재 브랜치, origin 원격입니다."
        }
        "Git author name and email from your configuration." => {
            "Git 설정의 작성자 이름과 이메일입니다."
        }
        "How often to fetch remotes in the background." => {
            "백그라운드에서 원격을 가져오는 주기입니다."
        }
        "Base branch, branch naming and where new worktree folders go." => {
            "새 워크트리의 베이스 브랜치, 브랜치 이름, 폴더 위치입니다."
        }
        "Defaults for pull requests opened from Lumen." => {
            "Lumen에서 여는 풀 리퀘스트의 기본값입니다."
        }
        "How commit messages are written." => "커밋 메시지를 쓰는 방식입니다.",
        "Base branch, setup script and extra files for new worktrees." => {
            "새 워크트리의 베이스 브랜치, 설정 스크립트, 추가 파일입니다."
        }
        "Allow this workspace's settings, hooks and MCP servers to run." => {
            "이 워크스페이스의 설정, 훅, MCP 서버 실행을 허용합니다."
        }
        "Mute notifications and inspect files copied into worktrees." => {
            "알림을 끄고 워크트리로 복사되는 파일을 확인합니다."
        }
        // MCP
        "MCP servers configured on this computer." => "이 컴퓨터에 설정된 MCP 서버입니다.",
        "MCP servers defined in this workspace's .mcp.json." => {
            "이 워크스페이스의 .mcp.json에 정의된 MCP 서버입니다."
        }
        // Mobile / Remote
        "Configure mobile emulator support for Lumen and coding agents." => {
            "Lumen과 코딩 에이전트의 모바일 에뮬레이터 지원을 설정합니다."
        }
        "Pair a phone with this computer over LAN or Tailscale." => {
            "LAN이나 Tailscale로 휴대폰을 이 컴퓨터와 연결합니다."
        }
        "Phones that can control this computer." => "이 컴퓨터를 제어할 수 있는 휴대폰입니다.",
        "Serve the companion over Tailscale with a trusted certificate." => {
            "Tailscale로 컴패니언을 제공하고 신뢰할 인증서를 받습니다."
        }
        "Advertise this computer on the local network so the app and CLI can find it." => {
            "앱과 CLI가 찾을 수 있도록 이 컴퓨터를 로컬 네트워크에 광고합니다."
        }
        "Hosts running lumen remote that you can connect to." => {
            "연결할 수 있는 lumen remote 호스트입니다."
        }
        "Save a machine's address to open SSH workspaces." => {
            "SSH 워크스페이스를 열 컴퓨터 주소를 저장합니다."
        }
        "Send prompts to the connected remote host and read its replies." => {
            "연결된 원격 호스트에 프롬프트를 보내고 응답을 읽습니다."
        }
        // Workspaces / cleanup / quick commands
        "Worktrees hidden from the sidebar. Show one to bring it back." => {
            "사이드바에서 숨긴 워크트리입니다. 표시를 누르면 다시 나타납니다."
        }
        "Delete old workspaces after reviewing unsaved work first." => {
            "저장하지 않은 작업을 먼저 확인한 뒤 오래된 워크스페이스를 삭제합니다."
        }
        "Projects registered on this computer and their checkouts." => {
            "이 컴퓨터에 등록된 프로젝트와 체크아웃입니다."
        }
        "Terminal snippets you can type into a pane in one press." => {
            "한 번에 터미널 창에 입력할 수 있는 명령 조각입니다."
        }
        "Save a label, command and Enter behavior for a new snippet." => {
            "새 명령 조각의 이름, 명령, Enter 동작을 저장합니다."
        }
        // Artifacts / Automations / Browser / Experimental
        "Files agents produced, how many are listed and how much previews." => {
            "에이전트가 만든 파일, 목록에 표시할 개수, 미리보기 크기입니다."
        }
        "How Automations work" => "자동화 작동 방식",
        "Schedule agent runs and review their results together." => {
            "에이전트 실행을 예약하고 결과를 함께 검토합니다."
        }
        "Cookies, cache and site storage used by the built-in browser." => {
            "내장 브라우저가 쓰는 쿠키, 캐시, 사이트 저장소입니다."
        }
        "Opt-in features that are still taking shape." => "아직 다듬는 중인 선택 기능입니다.",
        "Restore all experimental flags to their defaults." => {
            "모든 실험 플래그를 기본값으로 되돌립니다."
        }
        // Skills / Tasks
        "Publish one skill or a bundle of skills behind one link." => {
            "스킬 하나 또는 여러 스킬 묶음을 링크 하나로 게시합니다."
        }
        "Publish a bundle, install from a link, or manage installed and shared skills." => {
            "묶음을 게시하거나 링크로 설치하고, 설치 및 공유한 스킬을 관리합니다."
        }
        "Skills found on this computer and how many are enabled." => {
            "이 컴퓨터에서 찾은 스킬과 사용 중인 개수입니다."
        }
        "Connect providers and keep at least one visible in Tasks. Install the Linear skill for agents to read and update tickets." => {
            "제공자를 연결하고 Tasks에 하나 이상 표시하세요. 에이전트가 티켓을 읽고 업데이트하도록 Linear 스킬을 설치하세요."
        }
        "Provider credentials also live under Accounts in Chat & agent. After Linear is connected, usage examples stay under Settings → Linear." => {
            "제공자 자격 증명은 채팅 및 에이전트의 계정에서도 관리합니다. Linear를 연결하면 사용 예시는 설정 → Linear에 남습니다."
        }
        "Defaults for the source, type and state the Tasks page shows." => {
            "Tasks 페이지가 처음 열 때 보여 줄 소스, 유형, 상태 기본값입니다."
        }
        "Default merge method for pull requests opened in Tasks." => {
            "Tasks에서 여는 풀 리퀘스트의 기본 병합 방식입니다."
        }
        // Privacy / Advanced
        "Usage data sharing and what leaves this computer." => {
            "사용 데이터 공유와 이 컴퓨터를 떠나는 정보입니다."
        }
        "Provider endpoints that can leave this computer." => {
            "이 컴퓨터를 떠날 수 있는 제공자 엔드포인트입니다."
        }
        "Where API keys and account files are stored, and who can read them." => {
            "API 키와 계정 파일의 저장 위치와 읽을 수 있는 사용자입니다."
        }
        "System permissions for notifications and the microphone." => {
            "알림과 마이크에 대한 시스템 권한입니다."
        }
        "Where Lumen keeps your settings, sessions and files." => {
            "Lumen이 설정, 세션, 파일을 보관하는 위치입니다."
        }
        "Delete history and trust data from this computer." => {
            "이 컴퓨터의 기록과 신뢰 데이터를 삭제합니다."
        }
        "Run checks on the files Lumen reads." => "Lumen이 읽는 파일을 점검합니다.",
        "Check which tools Lumen relies on are installed." => {
            "Lumen이 쓰는 도구가 설치되어 있는지 확인합니다."
        }
        _ => return None,
    })
}
