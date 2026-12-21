//! Korean text for the panes added/extended in this pass (terminal, browser, mobile, tasks,
//! share skills, plugins). Looked up after the existing tables.

pub(in crate::view) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        // Terminal
        "Terminal shell" => "터미널 셸",
        "Choose what Lumen opens for new local terminal panes." => {
            "새 로컬 터미널 창에서 연 셸을 선택합니다."
        }
        "Custom shell" => "사용자 지정 셸",
        "Enter a name on PATH or an executable path. Lumen launches a login shell." => {
            "PATH의 이름이나 실행 파일 경로를 입력하세요. 로그인 셸로 실행합니다."
        }
        "Rendering" => "렌더링",
        "GPU acceleration" => "GPU 가속",
        "Auto tries WebGL, with DOM fallback for unsupported or risky renderers." => {
            "자동은 WebGL을 시도하고 지원하지 않거나 위험한 렌더러는 DOM으로 대체합니다."
        }
        "Color contrast" => "색 대비",
        "Balances readability with your terminal theme. Recommended." => {
            "터미널 테마와 가독성 사이의 균형을 맞춥니다. 권장."
        }
        "Automatic" => "자동",
        "Bold text in bright colors" => "굵은 글씨를 밝은 색으로",
        "Use brighter versions of the eight base ANSI colors for bold text." => {
            "굵은 글씨에 기본 ANSI 8색의 밝은 버전을 사용합니다."
        }
        "Inline images" => "인라인 이미지",
        "Display SIXEL, iTerm2 (IIP) and Kitty graphics in terminals." => {
            "터미널에서 SIXEL, iTerm2(IIP), Kitty 그래픽을 표시합니다."
        }
        "Image previews in pane headers" => "창 헤더 이미지 미리보기",
        "Show recent local images you paste or drop." => {
            "붙여넣거나 드롭한 최근 로컬 이미지를 표시합니다."
        }
        "Terminal interaction" => "터미널 상호 작용",
        "Scroll speed" => "스크롤 속도",
        "Set wheel speed for scrollback and interactive apps." => {
            "스크롤백과 대화형 앱의 휠 속도를 설정합니다."
        }
        "Normal" => "보통",
        "Fast" => "빠르게",
        "TUI" => "TUI",
        "Scrollback wheel multiplier." => "스크롤백 휠 배율입니다.",
        "Extra multiplier while scrolling with a modifier key." => {
            "보조 키를 누른 채 스크롤할 때의 추가 배율입니다."
        }
        "Discrete wheel reports for full-screen terminal apps." => {
            "전체 화면 터미널 앱에 개별 휠 이벤트를 보냅니다."
        }
        "Scroll to bottom on input" => "입력 시 아래로 스크롤",
        "Jump to the latest output when you type in a scrolled-up terminal." => {
            "위로 스크롤한 터미널에서 입력하면 최신 출력으로 이동합니다."
        }
        "Right-click to paste" => "오른쪽 클릭으로 붙여넣기",
        "Right-click pastes the clipboard. Off opens the context menu instead." => {
            "오른쪽 클릭으로 클립보드 내용을 붙여넣습니다. 끄면 상황 메뉴를 엽니다."
        }
        "Focus follows mouse" => "마우스를 따라 포커스 이동",
        "Hovering a terminal pane activates it without a click." => {
            "터미널 창 위에 마우스를 올리면 클릭 없이 활성화됩니다."
        }
        "Copy on select" => "선택 시 복사",
        "Copy selected text in terminals as soon as you release the mouse." => {
            "터미널에서 텍스트를 선택하면 마우스를 놓는 즉시 복사합니다."
        }
        "Trim indentation on copy" => "복사 시 들여쓰기 정리",
        "Remove only the shared leading spaces when copying multiple lines. Relative indentation stays." => {
            "여러 줄을 복사할 때 공통 앞쪽 공백만 제거합니다. 상대 들여쓰기는 유지됩니다."
        }
        "Allow clipboard writes (OSC 52)" => "클립보드 쓰기 허용 (OSC 52)",
        "Let terminal apps write to your clipboard, like tmux and nvim copy commands." => {
            "tmux, nvim 복사 명령처럼 터미널 앱이 클립보드에 쓰도록 허용합니다."
        }
        "Predict typing in remote terminals" => "원격 터미널 입력 예측",
        "Disabled. Every keystroke waits for the remote host to echo it." => {
            "사용 안 함. 모든 키 입력이 원격 호스트의 에코를 기다립니다."
        }
        "Predicted text style" => "예측 텍스트 스타일",
        "Style typed text until the remote host confirms it." => {
            "원격 호스트가 확인할 때까지 입력한 텍스트의 스타일을 정합니다."
        }
        "Underline" => "밑줄",
        "Dim" => "흐리게",
        "None" => "없음",
        "Manage sessions" => "세션 관리",
        "Sessions" => "세션",
        "No sessions. Stop sessions or restart the desktop app to apply changes." => {
            "세션이 없습니다. 세션을 중지하거나 데스크톱 앱을 다시 시작하면 변경이 적용됩니다."
        }
        "Advanced" => "고급",
        "Maximum running terminals" => "최대 실행 터미널 수",
        "Limits your running terminals while keeping the most recently used ones alive." => {
            "최근 사용한 터미널을 유지하며 실행 중인 터미널 수를 제한합니다."
        }
        "Save shell history by workspace" => "워크스페이스별 셸 기록 저장",
        "Applies to new Bash, zsh and fish sessions in this workspace." => {
            "이 워크스페이스의 새 Bash, zsh, fish 세션에 적용됩니다."
        }
        "Option as Alt" => "Option을 Alt로",
        "Auto detects the macOS keyboard layout. Off keeps Option for special characters." => {
            "자동은 macOS 키보드 배열을 감지합니다. 끄면 Option은 특수 문자 입력에 사용됩니다."
        }
        "JIS Yen (¥) to Backslash (\\)" => "JIS 엔화(¥)를 백슬래시(\\)로",
        "Pressing the JIS Yen key sends a backslash instead." => {
            "JIS 엔화 키를 누르면 백슬래시를 보냅니다."
        }
        // Browser & computer use
        "Browser & computer use" => "브라우저 및 컴퓨터 사용",
        "Computer use" | "Computer Use" => "컴퓨터 사용",
        "Let agents take desktop screenshots and control apps through platform helpers. Off by default." => {
            "에이전트가 플랫폼 도우미를 통해 데스크톱 스크린샷을 찍고 앱을 제어하도록 허용합니다. 기본값은 꺼짐입니다."
        }
        "Agents can take desktop screenshots and send pointer and keyboard input. Screenshots can contain passwords and private data; redaction is not automatic." => {
            "에이전트가 데스크톱 스크린샷을 찍고 포인터와 키보드 입력을 보낼 수 있습니다. 스크린샷에는 비밀번호와 개인 정보가 포함될 수 있으며 자동으로 가려지지 않습니다."
        }
        "Ask before each action" => "작업마다 확인",
        "Show an approval card naming the action, its target or text, and wait for your answer." => {
            "작업 이름과 대상 또는 텍스트를 보여 주는 승인 카드를 표시하고 답을 기다립니다."
        }
        "Open System Settings" => "시스템 설정 열기",
        "Reset command" => "초기화 명령",
        "Helper programs" => "도우미 프로그램",
        "Kill switch" => "비상 정지",
        "Stop computer use" => "컴퓨터 사용 정지",
        "Release" => "해제",
        "Screenshots are not redacted" => "스크린샷은 자동으로 가려지지 않습니다",
        "Screenshots capture every visible window and can contain passwords, tokens or private messages. Redaction is not automatic; review before sending to a model." => {
            "스크린샷은 보이는 모든 창을 캡처하므로 비밀번호, 토큰 또는 비공개 메시지가 포함될 수 있습니다. 자동으로 가려지지 않으니 모델에 보내기 전에 확인하세요."
        }
        "Accessibility" => "손쉬운 사용",
        "Lets the computer-use helper send clicks and keystrokes through System Events and cliclick." => {
            "컴퓨터 사용 도우미가 System Events와 cliclick을 통해 클릭과 키 입력을 보내게 합니다."
        }
        "Screen Recording" => "화면 기록",
        "Lets screenshots capture window contents instead of an empty desktop." => {
            "스크린샷이 빈 데스크톱 대신 창 내용을 캡처하게 합니다."
        }
        "Display server" => "디스플레이 서버",
        "X11 uses xdotool with import; Wayland uses grim and ydotool with the ydotoold daemon running." => {
            "X11은 import와 xdotool을, Wayland는 ydotoold 데몬과 함께 grim과 ydotool을 사용합니다."
        }
        "Input access" => "입력 접근",
        "ydotool needs /dev/uinput access (input group); some Wayland sessions also need a portal grant for screenshots." => {
            "ydotool에는 /dev/uinput 접근(input 그룹)이 필요하며, 일부 Wayland 세션은 스크린샷을 위해 포털 권한도 필요합니다."
        }
        "Desktop capture and input" => "데스크톱 캡처 및 입력",
        "PowerShell drives SendKeys and SendInput. Some managed desktops disable screen capture by policy." => {
            "PowerShell이 SendKeys와 SendInput을 구동합니다. 일부 관리되는 데스크톱은 정책으로 화면 캡처를 비활성화합니다."
        }
        // Browser
        "Agent browser use" => "에이전트 브라우저 사용",
        "Let coding agents drive this browser. Uses your local browser session and the Browser Use skill." => {
            "코딩 에이전트가 이 브라우저를 조작하도록 허용합니다. 로컬 브라우저 세션과 Browser Use 스킬을 사용합니다."
        }
        "Use an existing browser session" => "기존 브라우저 세션 사용",
        "Maps your browser into a new Lumen browser tab so agents share its cookies and logins." => {
            "브라우저를 새 Lumen 탭에 연결해 에이전트가 쿠키와 로그인을 공유하게 합니다."
        }
        "Open browser" => "브라우저 열기",
        "1 · Browser Use skill" => "1 · Browser Use 스킬",
        "Enables agents to navigate and test pages in this browser." => {
            "에이전트가 이 브라우저에서 페이지를 탐색하고 테스트하게 합니다."
        }
        "Check failed" => "확인 실패",
        "Re-check" => "다시 확인",
        "2 · Import browser cookies" => "2 · 브라우저 쿠키 가져오기",
        "Import logins into Default so agents can use sites you are signed in to." => {
            "로그인 정보를 Default 프로필로 가져와 에이전트가 로그인된 사이트를 쓰게 합니다."
        }
        "Import" => "가져오기",
        "Try it — prompt starters" => "추천 프롬프트",
        "Paste any of these into a chat with the Browser Use skill." => {
            "Browser Use 스킬이 있는 채팅에 붙여넣어 보세요."
        }
        "Default home page" => "기본 홈페이지",
        "Leave blank to open an empty tab on startup." => "비워 두면 시작할 때 빈 탭을 엽니다.",
        "Save" => "저장",
        "Open" => "열기",
        "Default search engine" => "기본 검색 엔진",
        "Used for searches in the address bar." => "주소 표시줄 검색에 사용합니다.",
        "Default zoom" => "기본 확대/축소",
        "Zoom for sites you haven't zoomed yourself. Pages you zoom keep their own level." => {
            "직접 확대/축소하지 않은 사이트의 배율입니다. 직접 바꾼 페이지는 그 값을 유지합니다."
        }
        "Memory Saver" => "메모리 절약",
        "Unload inactive tabs to free memory. Reloading restores the page where you left it." => {
            "비활성 탭을 내려 메모리를 확보합니다. 다시 불러오면 이전 위치가 복원됩니다."
        }
        "Unviewed for" => "보지 않은 시간",
        "Unload tabs after this much time without being viewed." => {
            "탭을 보지 않은 채 이 시간이 지나면 내립니다."
        }
        "Browser identity" => "브라우저 신원",
        "Set the user agent for pages rendered in Lumen's browser. Native keeps client hints intact." => {
            "Lumen 브라우저의 페이지에 보낼 사용자 에이전트를 설정합니다. Native는 클라이언트 힌트를 유지합니다."
        }
        "Site permissions" => "사이트 권한",
        "Review site permissions for your profiles. No sites have been allowed or blocked yet." => {
            "프로필의 사이트 권한을 검토합니다. 아직 허용하거나 차단한 사이트가 없습니다."
        }
        "Link routing" => "링크 라우팅",
        "Open web links in Lumen. Sign-in and OAuth flows still open in your system browser." => {
            "웹 링크를 Lumen에서 엽니다. 로그인과 OAuth 흐름은 시스템 브라우저에서 엽니다."
        }
        "Hold Shift to open in Lumen" => "Shift를 누르면 Lumen에서 열기",
        "Use Shift plus click to open a link in Lumen when links go to your system browser." => {
            "링크가 시스템 브라우저로 열릴 때 Shift+클릭으로 Lumen에서 엽니다."
        }
        "Open links in the background" => "링크를 백그라운드에서 열기",
        "Open links from terminals, chat links and documents in the background without switching to them." => {
            "터미널, 채팅, 문서의 링크를 전환하지 않고 백그라운드에서 엽니다."
        }
        "Open links as" => "링크 여는 방식",
        "Split opens beside the current tab; a tab opens in the same browser pane." => {
            "분할은 현재 탭 옆에, 탭은 같은 브라우저 창에 엽니다."
        }
        "Plain click" => "일반 클릭",
        "Choose what a click does. Cmd/Ctrl-click and Shift-click keep their usual system behavior." => {
            "클릭 동작을 선택합니다. Cmd/Ctrl 클릭과 Shift 클릭은 시스템 기본 동작을 유지합니다."
        }
        "Middle click" => "중간 클릭",
        "Choose what a mouse-wheel click does on a link." => {
            "링크에서 마우스 휠 클릭의 동작을 선택합니다."
        }
        "Localhost worktree labels" => "로컬호스트 워크트리 이름표",
        "Give each worktree its own localhost label so parallel dev servers are easy to tell apart." => {
            "워크트리마다 로컬호스트 이름표를 주어 여러 개발 서버를 구분하기 쉽게 합니다."
        }
        "Profile for new tabs" => "새 탭의 프로필",
        "Share the Default profile or keep each worktree's cookies and logins separate." => {
            "Default 프로필을 공유하거나 워크트리별로 쿠키와 로그인을 분리합니다."
        }
        "Remote server workspaces" => "원격 서버 워크스페이스",
        "Applies to new pages. Traffic from remote workspaces can stay on this computer." => {
            "새 페이지에 적용됩니다. 원격 워크스페이스의 트래픽이 이 컴퓨터에 머무를 수 있습니다."
        }
        "SSH workspaces" => "SSH 워크스페이스",
        "Where browser traffic leaves for workspaces opened over SSH." => {
            "SSH로 연 워크스페이스의 브라우저 트래픽이 나가는 곳입니다."
        }
        "Stored data" => "저장된 데이터",
        "Clear browsing data" => "브라우징 데이터 지우기",
        "Removes cookies, cache or site storage from the browser Lumen drives." => {
            "Lumen이 사용하는 브라우저에서 쿠키, 캐시, 사이트 저장소를 지웁니다."
        }
        "Cookies" => "쿠키",
        "Cache" => "캐시",
        "Everything" => "전체",
        // Mobile
        "Install Lumen Mobile from the App Store or Google Play" => {
            "App Store 또는 Google Play에서 Lumen Mobile 설치"
        }
        "Lumen Mobile is in beta. Pair it with this computer to read sessions and answer approvals." => {
            "Lumen Mobile은 베타입니다. 이 컴퓨터와 페어링해 세션을 읽고 승인을 처리합니다."
        }
        "Show Lumen Mobile button" => "Lumen Mobile 버튼 표시",
        "Show the Lumen Mobile shortcut in the sidebar." => {
            "사이드바에 Lumen Mobile 바로가기를 표시합니다."
        }
        "Machine name" => "컴퓨터 이름",
        "Other devices and hosts see this name in the pairing list." => {
            "페어링 목록에서 다른 기기와 호스트에 표시되는 이름입니다."
        }
        "Pair a phone" => "휴대폰 페어링",
        "Generate a QR code, then scan it with Lumen Mobile. The phone must be on this Wi-Fi or reachable over Tailscale." => {
            "QR 코드를 만든 뒤 Lumen Mobile로 스캔하세요. 휴대폰이 같은 Wi-Fi이거나 Tailscale로 연결되어야 합니다."
        }
        "Generate QR code" => "QR 코드 만들기",
        "Terminal size after leaving mobile" => "모바일을 나간 뒤 터미널 크기",
        "Keep the phone size to avoid reflowing the terminal when you disconnect." => {
            "연결을 끊을 때 터미널이 다시 흐르지 않도록 휴대폰 크기를 유지합니다."
        }
        "Keep at phone size (default)" => "휴대폰 크기 유지 (기본)",
        "Connection" => "연결",
        "Mobile emulator" => "모바일 에뮬레이터",
        "Configure mobile emulator support. Pair this web client with a Lumen server first to run emulators." => {
            "모바일 에뮬레이터 지원을 설정합니다. 에뮬레이터를 실행하려면 먼저 Lumen 서버와 페어링하세요."
        }
        "Enable mobile emulator" => "모바일 에뮬레이터 사용",
        "Show New Mobile Emulator and let agents drive it." => {
            "새 모바일 에뮬레이터를 표시하고 에이전트가 조작하게 합니다."
        }
        "When opening" => "열 때",
        "Only new emulator tabs on this computer use the selected mode." => {
            "이 컴퓨터의 새 에뮬레이터 탭에만 선택한 모드를 사용합니다."
        }
        "Copy from Android to this computer" => "Android에서 이 컴퓨터로 복사",
        "Sync copied Android text to the computer clipboard." => {
            "Android에서 복사한 텍스트를 컴퓨터 클립보드로 동기화합니다."
        }
        "Agent mobile emulator control" => "에이전트 모바일 에뮬레이터 제어",
        "Enables agents to use Android emulator tools through the Lumen CLI. Requires an installed Android SDK." => {
            "에이전트가 Lumen CLI로 Android 에뮬레이터 도구를 쓰게 합니다. Android SDK가 필요합니다."
        }
        // Tasks
        "Task management setup" => "작업 관리 설정",
        "Connect providers and keep at least one visible in Tasks. Install the Linear skill for agents to read and update tickets." => {
            "제공자를 연결하고 Tasks에 하나 이상 표시합니다. 에이전트가 티켓을 읽고 수정하려면 Linear 스킬을 설치하세요."
        }
        "GitHub" => "GitHub",
        "Browse GitHub issues and start workspaces from them." => {
            "GitHub 이슈를 보고 이슈에서 워크스페이스를 시작합니다."
        }
        "Connect required" => "연결 필요",
        "Connect GitHub" => "GitHub 연결",
        "Install and authenticate the CLI under Tasks so Lumen can load issues." => {
            "Lumen이 이슈를 불러오도록 Tasks에서 CLI를 설치하고 인증합니다."
        }
        "Open Tasks" => "Tasks 열기",
        "Show in tasks" => "Tasks에 표시",
        "Include this provider in the Tasks source picker and sidebar shortcuts." => {
            "이 제공자를 Tasks 소스 선택기와 사이드바 바로가기에 포함합니다."
        }
        "Hide" => "숨기기",
        "GitLab" => "GitLab",
        "Browse GitLab issues and start workspaces from them." => {
            "GitLab 이슈를 보고 이슈에서 워크스페이스를 시작합니다."
        }
        "Linear" => "Linear",
        "Connect Linear, install the agent skill, and show it in Tasks." => {
            "Linear를 연결하고 에이전트 스킬을 설치한 뒤 Tasks에 표시합니다."
        }
        "Jira" => "Jira",
        "Connect Jira Cloud or self-hosted Jira and show it in Tasks." => {
            "Jira Cloud 또는 자체 서버 Jira를 연결하고 Tasks에 표시합니다."
        }
        "Task sources" => "작업 소스",
        "Default task source" => "기본 작업 소스",
        "Where the Tasks page loads items from when it first opens." => {
            "Tasks 페이지를 처음 열 때 어디서 항목을 불러올지 정합니다."
        }
        "Default task type" => "기본 작업 유형",
        "Issues, pull requests or both." => "이슈, 풀 리퀘스트 또는 둘 다.",
        "Default task state" => "기본 작업 상태",
        "Open items only, or every state." => "열린 항목만, 또는 모든 상태.",
        "Merge method" => "병합 방식",
        "Strategy a pull request page starts on; the page can still change it." => {
            "풀 리퀘스트 페이지의 기본 병합 방식입니다. 페이지에서 바꿀 수 있습니다."
        }
        // Share skills
        "Share skills" => "스킬 공유",
        "Share your skills with an unlisted link. Anyone who has it can install them." => {
            "비공개 링크로 스킬을 공유합니다. 링크를 가진 사람은 누구나 설치할 수 있습니다."
        }
        "Unlisted skill links" => "비공개 스킬 링크",
        "Bundles are unlisted. Anyone with the link has access, so share it only with people you trust." => {
            "번들은 비공개입니다. 링크를 가진 사람은 누구나 접근하므로 신뢰하는 사람에게만 공유하세요."
        }
        "Allow agents and the Lumen CLI to publish skill links" => {
            "에이전트와 Lumen CLI가 스킬 링크를 게시하도록 허용"
        }
        "Let commands publish named skills. Off by default because folders may contain scripts, settings or secrets." => {
            "명령이 지정한 스킬을 게시하게 합니다. 폴더에 스크립트, 설정, 비밀이 있을 수 있어 기본은 꺼짐입니다."
        }
        "Show Skills button" => "Skills 버튼 표시",
        "Show the Skills shortcut in the sidebar." => "사이드바에 Skills 바로가기를 표시합니다.",
        "Sign in to share skills" => "스킬을 공유하려면 로그인",
        "Use your Lumen account to publish bundles and manage their links. Recipients do not need an account." => {
            "Lumen 계정으로 번들을 게시하고 링크를 관리합니다. 받는 사람은 계정이 필요 없습니다."
        }
        "Sign in to Lumen" => "Lumen 로그인",
        "How to share skills" => "스킬 공유 방법",
        "Select one or more skills" => "스킬 하나 이상 선택",
        "Open Skills, choose Share skills, and select the skills to bundle behind one link." => {
            "Skills를 열고 스킬 공유를 선택한 뒤 하나의 링크로 묶을 스킬을 고릅니다."
        }
        "Review and publish" => "검토 후 게시",
        "Review included files, scripts, and executables before uploading the immutable bundle." => {
            "변경할 수 없는 번들을 올리기 전에 포함된 파일, 스크립트, 실행 파일을 검토합니다."
        }
        "Copy the unlisted link" => "비공개 링크 복사",
        "Anyone with the link can inspect and install all or selected skills without signing in." => {
            "링크를 가진 사람은 로그인 없이 전체 또는 선택한 스킬을 보고 설치할 수 있습니다."
        }
        "Manage or revoke links" => "링크 관리 및 취소",
        "Revoking blocks future access. Skills already installed on another machine remain there." => {
            "취소하면 이후 접근을 막습니다. 다른 기기에 이미 설치된 스킬은 남아 있습니다."
        }
        "Open skills" => "스킬 열기",
        "Installed skills" => "설치된 스킬",
        // Sharing pane and skill import
        "Sharing" => "공유",
        "Share sessions, artifacts and skills, or export a bundle." => {
            "세션, 산출물, 스킬을 공유하거나 번들로 내보냅니다."
        }
        "Share HTML, Markdown, sessions and skills with your team and manage their links." => {
            "HTML, Markdown, 세션, 스킬을 팀과 공유하고 링크를 관리합니다."
        }
        "Allow publishing public artifact links" => "공개 산출물 링크 게시 허용",
        "Anyone with the link can view or install what you publish. Links stay active until revoked." => {
            "링크를 가진 사람은 게시한 내용을 보고 설치할 수 있습니다. 링크는 폐기할 때까지 유지됩니다."
        }
        "Show artifacts button" => "산출물 버튼 표시",
        "Show the Artifacts shortcut in the sidebar." => "사이드바에 산출물 바로가기를 표시합니다.",
        "Share destination" => "공유 대상",
        "Where new links and exported bundles go. No Lumen account is needed." => {
            "새 링크와 내보낸 번들이 저장될 위치입니다. Lumen 계정은 필요 없습니다."
        }
        "Where new skill links go. No Lumen account is needed." => {
            "새 스킬 링크가 저장될 위치입니다. Lumen 계정은 필요 없습니다."
        }
        "File export (.lumenshare)" => "파일 내보내기 (.lumenshare)",
        "This computer (unlisted link)" => "이 컴퓨터 (비공개 링크)",
        "GitHub secret gist" => "GitHub 비공개 gist",
        "S3-compatible bucket" => "S3 호환 버킷",
        "Files the agent created or changed, with a Share button in the preview." => {
            "에이전트가 만들거나 바꾼 파일입니다. 미리보기에 공유 버튼이 있습니다."
        }
        "Bundles are written to the Lumen data folder as private .lumenshare files." => {
            "번들은 Lumen 데이터 폴더에 비공개 .lumenshare 파일로 저장됩니다."
        }
        "Links are served by the companion server with an expiring token. Start the companion in Mobile settings first." => {
            "링크는 만료되는 토큰과 함께 컴패니언 서버가 제공합니다. 먼저 모바일 설정에서 컴패니언을 시작하세요."
        }
        "Uses sharing.json (gist token) or the gh CLI to create secret gists." => {
            "sharing.json(gist 토큰) 또는 gh CLI로 비공개 gist를 만듭니다."
        }
        "Uses the bucket, endpoint, region and credentials stored in sharing.json." => {
            "sharing.json에 저장된 버킷, 엔드포인트, 리전, 자격 증명을 사용합니다."
        }
        "Sharing targets" => "공유 대상",
        "Share session or artifact" => "세션 또는 산출물 공유",
        "Session export dialog and the Artifacts preview carry a Share button. Settings → Skills imports skills from a link or bundle." => {
            "세션 내보내기 대화상자와 산출물 미리보기에 공유 버튼이 있습니다. 설정 → 스킬에서 링크나 번들로 스킬을 가져옵니다."
        }
        "How to use Artifacts" => "산출물 사용 방법",
        "Export a bundle or publish an unlisted link, then share the path or URL." => {
            "번들을 내보내거나 비공개 링크를 게시한 뒤 경로나 URL을 공유합니다."
        }
        "Choose a destination" => "대상 선택",
        "Pick file export, this computer, a GitHub secret gist or an S3-compatible bucket above." => {
            "위에서 파일 내보내기, 이 컴퓨터, GitHub 비공개 gist 또는 S3 호환 버킷을 고릅니다."
        }
        "Choose a file or session to share" => "공유할 파일 또는 세션 선택",
        "Use Share in the Artifacts preview or the session export dialog, or Share skills on a skill row." => {
            "산출물 미리보기나 세션 내보내기 대화상자의 공유를 쓰거나 스킬 행의 스킬 공유를 누릅니다."
        }
        "Review and redact" => "검토 및 가리기",
        "Secrets and absolute home paths are replaced before packing; scripts and executables are listed in skills." => {
            "묶기 전에 비밀과 절대 홈 경로를 바꿉니다. 스킬에서는 스크립트와 실행 파일을 표시합니다."
        }
        "Copy the link or path" => "링크 또는 경로 복사",
        "Revoke from Shared links below or on the shelf; revoked links stop working immediately." => {
            "아래 공유 링크에서 폐기하면 즉시 작동을 멈춥니다."
        }
        "Shared links" => "공유 링크",
        "Links you've published." => "게시한 링크입니다.",
        "No shared links yet" => "아직 공유 링크가 없습니다",
        "Share a session, artifact or skill and it will appear here with Copy and Revoke." => {
            "세션, 산출물, 스킬을 공유하면 복사와 폐기 버튼과 함께 여기에 나타납니다."
        }
        "More links" => "더 많은 링크",
        "older links are kept in the share index." => "오래된 링크도 공유 색인에 보관됩니다.",
        "Revoked" => "폐기됨",
        "Expired" => "만료됨",
        "Import skills from a link or bundle" => "링크나 번들에서 스킬 가져오기",
        "Import skills" => "스킬 가져오기",
        "Import skills from link" => "링크에서 스킬 가져오기",
        "Inspect files, scripts and executables before trusting and installing." => {
            "신뢰하고 설치하기 전에 파일, 스크립트, 실행 파일을 검사합니다."
        }
        "Installed from links" => "링크에서 설치됨",
        "Skills installed from bundles, URLs or git, with their source and digest." => {
            "번들, URL, git에서 설치한 스킬과 출처 및 다이제스트입니다."
        }
        "No imported skills" => "가져온 스킬 없음",
        "Skills you install from a link or bundle appear here with provenance." => {
            "링크나 번들에서 설치한 스킬이 출처 정보와 함께 여기에 나타납니다."
        }
        "Skill import preview" => "스킬 가져오기 미리보기",
        "Trust and install" => "신뢰하고 설치",
        "Scripts" => "스크립트",
        "Executables" => "실행 파일",
        "Secrets detected" => "비밀 감지됨",
        "Freshness" => "최신성",
        "No scripts or executables" => "스크립트나 실행 파일 없음",
        "Review every file before trusting this source." => {
            "이 출처를 신뢰하기 전에 모든 파일을 검토하세요."
        }
        "This source includes scripts or executables. Install it only if you trust where it came from." => {
            "이 출처에는 스크립트나 실행 파일이 있습니다. 신뢰하는 곳에서 온 경우에만 설치하세요."
        }
        "Files" => "파일",
        "Share" => "공유",
        "Share artifact" => "산출물 공유",
        "Share session" => "세션 공유",
        "Share ready" => "공유 준비됨",
        // Plugins
        "Plugins" => "플러그인",
        "Install and manage plugins." => "플러그인을 설치하고 관리합니다.",
        "All" => "전체",
        "Installed" => "설치됨",
        "Not installed" => "설치 안 됨",
        "Search plugins" => "플러그인 검색",
        "Refresh" => "새로고침",
        "Sort" => "정렬",
        "Most installed" => "설치 많은 순",
        "Name" => "이름",
        "No plugins found" => "플러그인을 찾을 수 없습니다",
        "Themes, languages, commands, and more. Use Add plugin to install one." => {
            "테마, 언어, 명령 등입니다. 플러그인 추가로 설치하세요."
        }
        "No plugin matches this search." => "검색과 일치하는 플러그인이 없습니다.",
        "Home page, link routing, and session cookies." => "홈페이지, 링크 라우팅, 세션 쿠키.",
        "Servers your agents can use. Changes apply to new sessions." => {
            "에이전트가 사용할 서버입니다. 변경 사항은 새 세션에 적용됩니다."
        }
        "Connect providers, install the Linear skill, and choose what appears in Tasks." => {
            "제공자를 연결하고 Linear 스킬을 설치하며 Tasks에 표시할 항목을 선택합니다."
        }
        "Credentials for all providers also live under Tasks. After Linear is connected, usage details stay under Settings → Linear." => {
            "모든 제공자의 자격 증명은 Tasks에도 있습니다. Linear 연결 후 사용 안내는 설정 → Linear에 있습니다."
        }
        "Create, edit and search them on the Skills page." => {
            "Skills 페이지에서 만들고 편집하고 검색합니다."
        }
        "Nothing in .claude, .agents or .lumen for this workspace or your home folder." => {
            "이 워크스페이스나 홈 폴더의 .claude, .agents, .lumen에 아무것도 없습니다."
        }
        "\"Using the browser, open https://docs.invalid and summarise the page.\"" => {
            "\"브라우저로 https://docs.invalid를 열고 페이지를 요약해 줘.\""
        }
        "\"Take a screenshot of my open browser tabs.\"" => {
            "\"열린 브라우저 탭의 스크린샷을 찍어 줘.\""
        }
        "\"With the browser, go to our staging site and check the sign-in form.\"" => {
            "\"브라우저로 스테이징 사이트에 가서 로그인 양식을 확인해 줘.\""
        }
        "Saving" => "저장",
        "Diffs" => "차이",
        "Markdown" => "마크다운",
        "Line endings" => "줄 끝",
        "Auto keeps existing line endings; LF or CRLF rewrites them on save." => {
            "기존 줄 끝을 유지합니다. LF나 CRLF는 저장할 때 다시 씁니다."
        }
        "Auto save delay" => "자동 저장 지연",
        "How long the editor waits after your last edit before saving automatically." => {
            "마지막 편집 후 자동 저장까지 기다리는 시간입니다."
        }
        "Editor font family" => "편집기 글꼴 패밀리",
        "Applies to editors and diffs. Empty follows the terminal font." => {
            "편집기와 차이에 적용합니다. 비어 있으면 터미널 글꼴을 따릅니다."
        }
        "Same as terminal font" => "터미널 글꼴과 같음",
        "Editor font weight" => "편집기 글꼴 굵기",
        "100 to 900. 400 is regular." => "100~900. 400이 보통입니다.",
        "Editor line height" => "편집기 줄 높이",
        "A font size multiplier, pixels from 8 up, or Auto." => {
            "글꼴 크기 배율, 8 이상은 픽셀, 또는 자동."
        }
        "Editor font ligatures" => "편집기 글꼴 합자",
        "Shape ligatures such as => and !== in editors and diffs." => {
            "편집기와 차이에서 => 같은 합자를 표시합니다."
        }
        "Wrap lines in the editor" => "편집기에서 줄 바꿈",
        "Wrap long lines in file editors instead of requiring horizontal scrolling." => {
            "가로 스크롤 대신 편집기에서 긴 줄을 감쌉니다."
        }
        "By language" => "언어별",
        "Default diff view" => "기본 차이 보기",
        "Layout new diffs open in. The diff header toggle still switches the open file." => {
            "새 차이를 여는 배치입니다. 현재 파일은 머리글 단추로 바꿉니다."
        }
        "Inline" => "인라인",
        "Side-by-side" => "나란히",
        "Wrap lines in diffs" => "차이에서 줄 바꿈",
        "Wrap long lines in new diffs instead of scrolling sideways." => {
            "새 차이에서 옆으로 스크롤하지 않고 긴 줄을 감쌉니다."
        }
        "Collapse unchanged lines" => "변경 없는 줄 접기",
        "Show the whole file with unchanged regions folded in new diffs." => {
            "새 차이에서 전체 파일을 보여 주고 변경 없는 부분을 접습니다."
        }
        "Default Markdown view" => "기본 마크다운 보기",
        "How Markdown files open in the viewer. The header toggle still switches the open file." => {
            "뷰어에서 마크다운 파일을 여는 방식입니다. 현재 파일은 머리글 단추로 바꿉니다."
        }
        "Source" => "소스",
        "Preview" => "미리 보기",
        "Split" => "분할",
        "Git username" => "Git 사용자 이름",
        "Custom" => "사용자 지정",
        "Use your Git username, a custom prefix or no prefix for /worktree new." => {
            "/worktree new에 Git 사용자 이름, 사용자 지정 접두사 또는 접두사 없음을 씁니다."
        }
        "Custom branch prefix" => "사용자 지정 브랜치 접두사",
        "Put before the name when /worktree new is given no branch." => {
            "/worktree new에 브랜치를 안 주면 이름 앞에 붙입니다."
        }
        "Delete branch on workspace removal" => "작업 공간 제거 시 브랜치 삭제",
        "Delete the merged worktree branch with git branch -d when its workspace is removed." => {
            "작업 공간을 제거할 때 병합된 워크트리 브랜치를 git branch -d로 삭제합니다."
        }
        "Draft by default" => "기본으로 초안",
        "Create pull requests as drafts in the PR composer and with /git pr." => {
            "PR 작성기와 /git pr에서 풀 리퀘스트를 초안으로 만듭니다."
        }
        "Generate details when opening Create PR" => "Create PR 열 때 세부 정보 생성",
        "Fill the PR title and description from the branch commits when the composer opens." => {
            "작성기를 열 때 브랜치 커밋으로 PR 제목과 설명을 채웁니다."
        }
        "Commit message prompt" => "커밋 메시지 프롬프트",
        "Agent instructions for the commit message; {diff} inserts the staged diff. Empty uses the built-in prompt." => {
            "커밋 메시지용 에이전트 지침입니다. {diff}는 스테이징 차이를 넣습니다. 비어 있으면 기본 프롬프트를 씁니다."
        }
        "Write a short commit message" => "짧은 커밋 메시지 작성",
        "Window & sidebar" => "창 및 사이드바",
        "Match terminal palette to app theme" => "터미널 팔레트를 앱 테마에 맞추기",
        "Use Paper on light themes and Midnight on dark themes, whichever palette is chosen." => {
            "선택한 팔레트와 관계없이 밝은 테마에는 Paper, 어두운 테마에는 Midnight를 씁니다."
        }
        "Sidebar width" => "사이드바 너비",
        "Width of the left sidebar in pixels. Drag its edge or focus it for arrow keys." => {
            "왼쪽 사이드바 너비(픽셀)입니다. 가장자리를 끌거나 포커스 후 화살표 키로 조절합니다."
        }
        "Mute while focused" => "포커스 중 음소거",
        "Skip desktop banners when the window is focused. The inbox still records events." => {
            "창에 포커스가 있을 때 데스크톱 배너를 건너뜁니다. 받은편지함은 계속 기록합니다."
        }
        "Quiet hours start" => "방해 금지 시작 시간",
        "Quiet hours end" => "방해 금지 종료 시간",
        "Local time the do-not-disturb schedule starts." => {
            "방해 금지 일정이 시작되는 현지 시간입니다."
        }
        "Local time the do-not-disturb schedule ends." => {
            "방해 금지 일정이 끝나는 현지 시간입니다."
        }
        "Agent permissions" => "에이전트 권한",
        "Where an agent opens by default. Chat uses the agent’s structured protocol; other agents open in a terminal tab." => {
            "에이전트가 기본으로 열리는 위치입니다. 채팅은 에이전트의 구조화된 프로토콜을 쓰고, 다른 에이전트는 터미널 탭에서 열립니다."
        }
        "Automatically trust folders" => "폴더 자동 신뢰",
        "Put idle agents to sleep" => "유휴 에이전트 절전",
        "Sleep after" => "절전까지 대기 시간",
        "Install Lumen’s hook in each agent CLI config after one consent dialog. Feeds sidebar dots, notifications and the attention pill." => {
            "동의 대화상자 한 번 뒤 각 에이전트 CLI 설정에 Lumen 훅을 설치합니다. 사이드바 점, 알림, 주의 표시를 채웁니다."
        }
        "Mark the folder as trusted before an agent with a trust prompt starts (Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi, Antigravity), so it cannot swallow the prompt. Lumen edits that agent’s config file and keeps a .lumen-backup copy of it." => {
            "신뢰 확인이 있는 에이전트(Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi, Antigravity)를 시작하기 전에 폴더를 신뢰 폴더로 표시해 프롬프트가 묻히지 않게 합니다. Lumen이 해당 에이전트의 설정 파일을 수정하며 .lumen-backup 사본을 남깁니다."
        }
        _ => return None,
    })
}
