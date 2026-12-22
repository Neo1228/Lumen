//! Interface language of the Settings page: English source strings, one Korean table, one lookup.
//!
//! The page is built single-threaded on every frame, so the language is set once at the top of
//! `settings_page` and every row builder asks [`tr`] without carrying it around. A string with no
//! Korean entry stays English (what the user typed, paths, counts and tool output are never
//! translated); the table below covers every fixed label and description on the page.

use crate::state::Language;

/// Set the language the following [`tr`] calls translate to.
pub(in crate::view) fn set_lang(lang: Language) {
    crate::view::i18n::set_lang(lang);
}

pub(in crate::view) fn lang() -> Language {
    crate::view::i18n::lang()
}

/// `text` (a catalog id or an English source from state metadata) in the page language.
pub(in crate::view) fn tr(text: &str) -> String {
    if lumen_state::i18n::lookup(text).is_some() {
        return crate::view::i18n::tr(text);
    }
    if let Some(id) = lumen_state::i18n::id_for_source(text) {
        return crate::view::i18n::tr(id);
    }
    if lang() == Language::Ko {
        return ko(text).unwrap_or(text).to_owned();
    }
    text.to_owned()
}

/// The Korean text for a source string, if the table has one.
pub(in crate::view) fn ko(text: &str) -> Option<&'static str> {
    if let Some(message) = lumen_state::i18n::catalog()
        .iter()
        .find(|message| message.source == text)
    {
        return Language::Ko.translation(message.id);
    }
    if let Some(text) = super::ko_integrations::ko(text) {
        return Some(text);
    }
    Some(match text {
        // Navigation and groups
        "Back to app" => "앱으로 돌아가기",
        "Search settings" => "설정 검색",
        "Clear search" => "검색어 지우기",
        "Settings" => "설정",
        "Close settings" => "설정 닫기",
        "Close menu" => "메뉴 닫기",
        "No shortcuts match those filters." => "조건에 맞는 단축키가 없습니다.",
        "Find a shortcut" => "단축키 찾기",
        "Filter shortcuts" => "단축키 필터",
        "All" => "전체",
        "Modified" => "변경됨",
        "Unassigned" => "미지정",
        "Provider and model that new chats start with." => "새 채팅이 시작할 제공자와 모델입니다.",
        "How much the model reasons before it answers." => {
            "모델이 답하기 전에 얼마나 추론할지 정합니다."
        }
        "Show settings navigation" => "설정 목록 보기",
        "Agents" => "에이전트",
        "Workspace" => "워크스페이스",
        "App" => "앱",
        "General" => "일반",
        "Appearance" => "화면",
        "Chat & agent" => "채팅 및 에이전트",
        "MCP servers" => "MCP 서버",
        "Plugins" => "플러그인",
        "Automations" => "자동화",
        "Editor" => "편집기",
        "Terminal" => "터미널",
        "Git" => "Git",
        "Git & source control" => "Git 및 소스 제어",
        "Shared links" => "공유 링크",
        "Remote Lumen servers" => "원격 Lumen 서버",
        "Run on another Mac or Linux machine, or over SSH." => {
            "다른 Mac 또는 Linux 컴퓨터 또는 SSH로 실행합니다."
        }
        "Lumen Account" => "Lumen 계정",
        "Theme, zoom, app and terminal appearance, sidebars, and status bar." => {
            "테마, 확대/축소, 앱 및 터미널 모양, 사이드바 및 상태 표시줄."
        }
        "Account, analytics, session history and provider rate limits." => {
            "계정, 분석, 세션 기록 및 제공자 사용 한도입니다."
        }
        "Projects" => "프로젝트",
        "Repository" => "저장소",
        "Notifications" => "알림",
        "Shortcuts" => "단축키",
        "Mobile" => "모바일",
        "Privacy" => "개인정보",
        "Advanced" => "고급",
        "About" => "정보",
        "No settings match" => "일치하는 설정이 없습니다",
        "more · keep typing to narrow" => "개 더 있음 · 계속 입력해 좁히세요",
        // General
        "Preferences" => "기본 설정",
        "Language" => "언어",
        "System" => "시스템",
        "Language of the Settings page." => "설정 화면에 쓰는 언어입니다.",
        "Language of the app. System follows your locale." => {
            "앱 전체에 쓰는 언어입니다. 시스템은 로캘을 따릅니다."
        }
        "Keep computer awake" => "컴퓨터 깨어 있게 유지",
        "Agent mode prevents idle sleep while agents work. Keep the lid open." => {
            "에이전트 모드는 작업 중 유휴 절전을 막습니다. 덮개는 열어 두세요."
        }
        "On" => "켜짐",
        "Agent" => "에이전트",
        "Off" => "꺼짐",
        "Working directory" => "작업 디렉터리",
        "Menu bar" => "메뉴 막대",
        "Show the File, Edit, View, Go, Window and Help menus in the window." => {
            "창 안에 파일, 편집, 보기, 이동, 창, 도움말 메뉴를 표시합니다."
        }
        "Checkpoint" => "체크포인트",
        // Appearance
        "Theme" => "테마",
        "Dark or light workspace palette." => "어둡거나 밝은 워크스페이스 색상입니다.",
        "Dark" => "다크",
        "Light" => "라이트",
        "Layout" => "레이아웃",
        "Sidebar" => "사이드바",
        "Sessions, agents and activity on the left." => "왼쪽의 세션, 에이전트, 활동 목록입니다.",
        "Inspector" => "인스펙터",
        "Files, diffs and the open file on the right." => {
            "오른쪽의 파일, 변경 내용, 열린 파일입니다."
        }
        "Wide inspector" => "넓은 인스펙터",
        "Give the inspector more room next to the chat." => "채팅 옆 인스펙터를 더 넓게 씁니다.",
        "UI zoom" => "화면 확대",
        "Scale of the whole interface. Cmd+= / Cmd+- / Cmd+0." => {
            "전체 화면 배율입니다. Cmd+= / Cmd+- / Cmd+0."
        }
        "Zoom in" => "확대",
        "Zoom out" => "축소",
        "Reset" => "초기화",
        "Density" => "밀도",
        "Comfortable" => "여유",
        "Compact" => "조밀",
        "Spacing in the Settings page." => "설정 화면의 행 간격입니다.",
        // Chat & agent
        "Defaults" => "기본값",
        "Model" => "모델",
        "Model new messages are sent to." => "새 메시지를 보내는 모델입니다.",
        "Change" => "변경",
        "Reasoning effort" => "추론 강도",
        "How much the model thinks before it answers." => {
            "답하기 전에 모델이 얼마나 생각할지 정합니다."
        }
        "Mode" => "모드",
        "Plan reads, Build edits with approval, Full runs without a pause." => {
            "Plan은 읽기만, Build는 승인 후 편집, Full은 멈춤 없이 실행합니다."
        }
        "Approval policy" => "승인 정책",
        "How mutating Build-mode tools are approved." => {
            "Build 모드에서 변경 도구를 승인하는 방식입니다."
        }
        "Auto" => "자동",
        "Ask" => "묻기",
        "Deny" => "거부",
        "Plan" => "Plan",
        "Build" => "Build",
        "Full" => "Full",
        // Editor
        "Editing" => "편집",
        "Editor keybindings" => "편집기 키 입력",
        "Use Vim motions and commands in editable files and diffs." => {
            "편집 가능한 파일과 변경 내용에서 Vim 이동과 명령을 씁니다."
        }
        "Default" => "기본",
        "Vim" => "Vim",
        "Format on save" => "저장 시 포맷",
        "Run the project formatter on manual and automatic saves. Off by default." => {
            "수동 저장과 자동 저장 때 프로젝트 포매터를 실행합니다. 기본값은 꺼짐입니다."
        }
        "Default indentation" => "기본 들여쓰기",
        "Width for files that show none. Files keep the indentation they already use." => {
            "들여쓰기가 없는 파일에 쓰는 너비입니다. 기존 파일은 쓰던 들여쓰기를 유지합니다."
        }
        "By language" => "언어별",
        "Typography" => "글꼴",
        "Editor font size" => "편집기 글꼴 크기",
        "Text size of the file viewer and editor." => "파일 뷰어와 편집기의 글꼴 크기입니다.",
        "Word wrap" => "줄 바꿈",
        "Wrap long lines. Off scrolls wide lines sideways." => {
            "긴 줄을 다음 줄로 넘깁니다. 끄면 긴 줄을 가로로 스크롤합니다."
        }
        "Decrease font size" => "글꼴 크기 줄이기",
        "Increase font size" => "글꼴 크기 늘리기",
        // Terminal
        "Shell" => "셸",
        "Program the terminal starts. Empty uses your account's shell." => {
            "터미널이 시작하는 프로그램입니다. 비우면 계정의 셸을 씁니다."
        }
        "Apply" => "적용",
        "Terminal session" => "터미널 세션",
        "Runs an interactive shell in the current workspace." => {
            "현재 워크스페이스에서 대화형 셸을 실행합니다."
        }
        "Open" => "열기",
        "Restart" => "다시 시작",
        "Scrollback" => "스크롤백",
        "Terminal font size" => "터미널 글꼴 크기",
        "Text size of the terminal grid." => "터미널 격자의 글꼴 크기입니다.",
        "Rows of history kept for each terminal." => "터미널마다 보관하는 기록 행 수입니다.",
        "Color scheme" => "색 구성",
        "Named terminal palette for background, text and the sixteen ANSI colours." => {
            "배경, 글자, 16개 ANSI 색의 이름 있는 터미널 팔레트입니다."
        }
        "Midnight" => "미드나이트",
        "Paper" => "페이퍼",
        "Tundra" => "툰드라",
        "Ember" => "엠버",
        "Slate" => "슬레이트",
        "Orchid" => "오키드",
        // Git / Repository
        "Repository root" => "저장소 루트",
        "Not inside a git repository" => "git 저장소가 아닙니다",
        "Remote" => "원격",
        "No origin remote" => "origin 원격 없음",
        "Git identity" => "Git 신원",
        "user.name and user.email as git sees them here." => {
            "여기서 git이 보는 user.name과 user.email입니다."
        }
        "Not set" => "설정되지 않음",
        "Worktrees" => "워크트리",
        "Branch" => "브랜치",
        "Default base branch" => "기본 베이스 브랜치",
        "Setup script" => "설정 스크립트",
        "Setup timeout" => "설정 제한 시간",
        "Include globs" => "포함 글롭",
        "Repository settings file" => "저장소 설정 파일",
        "Repository settings trust" => "저장소 설정 신뢰",
        "Workspace hooks" => "워크스페이스 훅",
        "Commands in .lumen/hooks.json run on events only after you trust them." => {
            ".lumen/hooks.json의 명령은 신뢰한 뒤에만 이벤트에서 실행됩니다."
        }
        "Workspace MCP trust" => "워크스페이스 MCP 신뢰",
        "Mute this workspace" => "이 워크스페이스 알림 끄기",
        "No desktop notifications from this workspace." => {
            "이 워크스페이스에서는 데스크톱 알림을 보내지 않습니다."
        }
        "Worktree include file" => "워크트리 포함 파일",
        "Trust" => "신뢰",
        "Untrust" => "신뢰 해제",
        "Refresh" => "새로 고침",
        // MCP
        "Servers" => "서버",
        "Add MCP server" => "MCP 서버 추가",
        "Command or URL" => "명령 또는 URL",
        "Arguments" => "인자",
        "Environment or headers" => "환경 변수 또는 헤더",
        "Name" => "이름",
        "Save" => "저장",
        "Cancel" => "취소",
        "Add" => "추가",
        "Edit" => "편집",
        "Enable" => "켜기",
        "Disable" => "끄기",
        "Remove" => "삭제",
        "Confirm" => "확인",
        "Workspace MCP servers" => "워크스페이스 MCP 서버",
        "Servers this workspace's own mcp.json defines. They start only after you trust them." => {
            "이 워크스페이스의 mcp.json이 정의한 서버입니다. 신뢰한 뒤에만 시작합니다."
        }
        // Plugins / automations / projects
        "Active" => "사용 중",
        "Use" => "사용",
        "Run" => "실행",
        // Notifications
        "Delivery" => "알림 방식",
        "Desktop notifications" => "데스크톱 알림",
        "Desktop notifications when turns or agents finish." => {
            "턴이나 에이전트가 끝나면 데스크톱 알림을 보냅니다."
        }
        "Notification sounds" => "알림 소리",
        "Play a system sound with desktop notifications (macOS)." => {
            "데스크톱 알림과 함께 시스템 소리를 냅니다(macOS)."
        }
        "Events" => "이벤트",
        "Turn complete" => "턴 완료",
        "When a reply finishes." => "답변이 끝났을 때입니다.",
        "Agent complete" => "에이전트 완료",
        "When a scout, reviewer, worker or tester finishes." => {
            "탐색, 리뷰, 작업, 테스트 에이전트가 끝났을 때입니다."
        }
        "Test" => "테스트",
        "Send a test notification" => "테스트 알림 보내기",
        "Adds an inbox entry and shows a banner when desktop notifications are on." => {
            "받은 알림에 항목을 추가하고, 데스크톱 알림이 켜져 있으면 배너도 띄웁니다."
        }
        "Send" => "보내기",
        "Muted workspaces" => "알림을 끈 워크스페이스",
        "Unmute" => "해제",
        // Mobile
        "Mobile companion" => "모바일 컴패니언",
        "Pair a phone to read sessions and answer approvals. Nothing leaves this machine unless you allow the network." => {
            "휴대폰을 연결해 세션을 보고 승인에 응답합니다. 네트워크를 허용하지 않으면 이 컴퓨터 밖으로 나가지 않습니다."
        }
        "Start" => "시작",
        "Stop" => "중지",
        "Pairing code" => "페어링 코드",
        "Type this code on the phone. It works once." => {
            "휴대폰에 이 코드를 입력하세요. 한 번만 쓸 수 있습니다."
        }
        "New code" => "새 코드",
        "Paired devices" => "연결된 기기",
        "Pairing QR code" => "페어링 QR 코드",
        "Scan with the phone to open the pairing address." => {
            "휴대폰으로 스캔해 연결 주소를 엽니다."
        }
        "Revoke" => "해제",
        "Network access" => "네트워크 접근",
        "This machine only" => "이 컴퓨터만",
        "Local network" => "로컬 네트워크",
        // Privacy
        "Telemetry" => "원격 측정",
        "Lumen sends no telemetry, analytics or crash reports." => {
            "Lumen은 원격 측정, 분석, 충돌 보고를 보내지 않습니다."
        }
        "Data" => "데이터",
        "Data directory" => "데이터 디렉터리",
        "Clear data" => "데이터 지우기",
        "Clear session history" => "세션 기록 지우기",
        "Deletes every session and leaves one empty one." => {
            "모든 세션을 지우고 빈 세션 하나를 남깁니다."
        }
        "Clear notifications" => "알림 지우기",
        "Empties the notification inbox." => "받은 알림을 비웁니다.",
        "Clear recent files" => "최근 항목 지우기",
        "Forgets recent files and workspaces." => "최근 파일과 워크스페이스를 잊습니다.",
        "Forget workspace trust" => "워크스페이스 신뢰 지우기",
        "Hooks and MCP servers must be trusted again in every workspace." => {
            "모든 워크스페이스에서 훅과 MCP 서버를 다시 신뢰해야 합니다."
        }
        "Clear" => "지우기",
        "Press again to confirm" => "한 번 더 눌러 확인",
        // Advanced / About
        "Diagnostics" => "진단",
        "Environment doctor" => "환경 점검",
        "Tools Lumen relies on, found the way a new terminal finds them." => {
            "Lumen이 쓰는 도구를 새 터미널과 같은 방식으로 찾습니다."
        }
        "Check" => "점검",
        "Checking…" => "점검 중…",
        "Not run" => "실행 안 함",
        "Version" => "버전",
        "License" => "라이선스",
        "Not found" => "찾을 수 없음",
        "Found" => "찾음",
        "Pending approval" => "승인 대기",
        "Changed since trusted" => "신뢰 후 변경됨",
        "Trusted" => "신뢰함",
        "No file" => "파일 없음",
        // Added with the panes
        "Keyboard shortcuts" => "키보드 단축키",
        "No workspace is muted." => "알림을 끈 워크스페이스가 없습니다.",
        "Mute a workspace from its Repository settings." => {
            "워크스페이스 알림은 저장소 설정에서 끌 수 있습니다."
        }
        "Identity" => "신원",
        "This workspace" => "이 워크스페이스",
        "runs on the events it names" => "지정한 이벤트에서 실행됩니다",
        "servers start when a tool needs them" => "도구가 필요할 때 서버가 시작됩니다",
        "No .lumen/hooks.json in this workspace" => {
            "이 워크스페이스에 .lumen/hooks.json이 없습니다"
        }
        "No mcp.json in this workspace" => "이 워크스페이스에 mcp.json이 없습니다",
        "Account default" => "계정 기본값",
        "Network use" => "네트워크 사용",
        "Workspaces cleanup, projects and input behavior." => {
            "워크스페이스 정리, 프로젝트 및 입력 동작입니다."
        }
        "Stored data, provider endpoints, secrets, permissions and what leaves this computer." => {
            "저장된 데이터, 제공자 엔드포인트, 비밀 정보, 권한 및 컴퓨터를 떠나는 정보입니다."
        }
        "Only the model provider you choose and the tools you run are contacted." => {
            "선택한 모델 제공자와 직접 실행한 도구에만 연결합니다."
        }
        "OpenGateway" => "OpenGateway",
        "Anthropic API" => "Anthropic API",
        "Gemini API" => "Gemini API",
        "Ollama (local)" => "Ollama (로컬)",
        "Codex CLI" => "Codex CLI",
        "Claude CLI" => "Claude CLI",
        "Dictation" => "받아쓰기",
        "No MCP servers configured" => "설정된 MCP 서버가 없습니다",
        "Edit MCP server" => "MCP 서버 편집",
        "How the server appears in tool names." => "도구 이름에 표시되는 서버 이름입니다.",
        "A program to run or an https:// address." => "실행할 프로그램 또는 https:// 주소입니다.",
        "Space-separated; quote ones with spaces." => {
            "공백으로 구분, 공백이 있으면 따옴표로 감싸세요."
        }
        "KEY=VALUE pairs (headers for a URL)." => "KEY=VALUE 쌍 (URL이면 헤더)",
        "Save changes" => "변경 사항 저장",
        "Add server" => "서버 추가",
        "Run a local command or connect to a URL." => "로컬 명령을 실행하거나 URL에 연결합니다.",
        "Saved to your mcp.json; used on the next tool call." => {
            "mcp.json에 저장되며 다음 도구 호출부터 쓰입니다."
        }
        "enabled" => "사용 중",
        "disabled" => "꺼짐",
        "untrusted" => "신뢰 안 함",
        "active" => "활성",
        "Local network serves plain HTTP; use it on a network you trust." => {
            "로컬 네트워크는 일반 HTTP를 씁니다. 신뢰하는 네트워크에서만 쓰세요."
        }
        "Start the companion to get a code." => "코드를 받으려면 컴패니언을 시작하세요.",
        "Pairing address" => "페어링 주소",
        "Colour theme" => "색상 테마",
        "Built-in palette or a custom JSON theme from the themes folder." => {
            "기본 팔레트 또는 themes 폴더의 사용자 JSON 테마입니다."
        }
        "Previous colour theme" => "이전 색상 테마",
        "Next colour theme" => "다음 색상 테마",
        "Reduce motion" => "모션 줄이기",
        "Stop caret blink, pet animation and animated transitions. System follows the OS." => {
            "커서 깜빡임, 펫 애니메이션, 전환 애니메이션을 끕니다. 시스템은 OS 설정을 따릅니다."
        }
        "Reduced" => "줄임",
        "Row spacing across lists and the Settings page." => {
            "목록과 설정 화면 전반의 행 간격입니다."
        }
        "Turn complete sound" => "턴 완료 소리",
        "Agent complete sound" => "에이전트 완료 소리",
        "Sound played for this event." => "이 이벤트에 재생할 소리입니다.",
        "None" => "없음",
        "Terminal palette" => "터미널 팔레트",
        "Terminal theme library" => "터미널 테마 라이브러리",
        "ANSI colours used by terminal programs." => "터미널 프로그램이 쓰는 ANSI 색상입니다.",
        "Import colour scheme" => "색상 구성 가져오기",
        "Path to an iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty or Lumen JSON file." => {
            "iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty 또는 Lumen JSON 파일 경로입니다."
        }
        "Colour-scheme file path" => "색상 구성 파일 경로",
        "Lumen" => "Lumen",
        "Platform" => "플랫폼",
        "Tailscale" => "Tailscale",
        "Not checked yet." => "아직 확인하지 않았습니다.",
        "Tailscale is not running" => "Tailscale이 실행 중이 아닙니다",
        "tailscale CLI not found. Install Tailscale to use a MagicDNS name." => {
            "tailscale CLI를 찾을 수 없습니다. MagicDNS 이름을 쓰려면 Tailscale을 설치하세요."
        }
        "No MagicDNS name for this machine. Enable MagicDNS and HTTPS certificates in the tailnet admin console." => {
            "이 기기의 MagicDNS 이름이 없습니다. 테일넷 관리 콘솔에서 MagicDNS와 HTTPS 인증서를 켜세요."
        }
        "Connected as" => "연결된 이름",
        "Serving on the tailnet:" => "테일넷에서 제공 중:",
        "Serving with a tailscale certificate:" => "tailscale 인증서로 제공 중:",
        "MagicDNS gives the companion a real certificate so phones need no CA profile." => {
            "MagicDNS를 쓰면 컴패니언이 신뢰할 수 있는 인증서를 받아 휴대폰에 CA 프로필이 필요 없습니다."
        }
        "Tailscale access" => "Tailscale 연결",
        "Serve on tailnet" => "테일넷에서 제공",
        "Stop serving" => "제공 중지",
        "Get certificate" => "인증서 받기",
        "Remove certificate" => "인증서 제거",
        "Serve runs tailscale serve in front of the loopback listener; Get certificate fetches a certificate with tailscale cert and serves it directly." => {
            "제공은 루프백 리스너 앞에 tailscale serve를 두고, 인증서 받기는 tailscale cert로 받은 인증서를 직접 제공합니다."
        }
        "Tailscale address" => "Tailscale 주소",
        "Tailscale certificate" => "Tailscale 인증서",
        "Local discovery" => "로컬 검색",
        "mDNS service" => "mDNS 서비스",
        "Not advertised" => "광고하지 않음",
        "No mDNS publisher found (dns-sd on macOS, avahi-publish-service on Linux)." => {
            "mDNS 게시자를 찾을 수 없습니다 (macOS는 dns-sd, Linux는 avahi-publish-service)."
        }
        "Advertised as _lumen._tcp on local while the companion runs, so the phone app and CLI can find it." => {
            "컴패니언이 실행되는 동안 로컬 네트워크에 _lumen._tcp로 광고되어 휴대폰 앱과 CLI가 찾을 수 있습니다."
        }
        "Disconnect" => "연결 끊기",
        "Reconnect" => "다시 연결",
        "Session" => "세션",
        "SSH forward" => "SSH 포워드",
        "Forward" => "포워드",
        "Reload" => "새로고침",
        "Remote workspace" => "원격 워크스페이스",
        "Remote file tree" => "원격 파일 트리",
        "Remote agent" => "원격 에이전트",
        "Prompt" => "프롬프트",
        "Remote status" => "원격 상태",
        "Expand" => "펼치기",
        "Collapse" => "접기",
        "No entries loaded." => "불러온 항목이 없습니다.",
        "Disconnected" => "연결 끊김",
        "Connected" => "연결됨",
        "Connecting…" => "연결 중…",
        "Reconnecting…" => "다시 연결 중…",
        "Connection failed" => "연결 실패",
        "Forward the remote companion port 7341 to a local loopback port with ssh -L." => {
            "ssh -L로 원격 컴패니언 포트 7341을 로컬 루프백 포트로 포워드합니다."
        }
        "Runs on the remote host through lumen remote; only the remote REPL commands are allowed." => {
            "lumen remote를 통해 원격 호스트에서 실행되며, 원격 REPL 명령만 허용됩니다."
        }
        "Usage & sessions" => "사용량 및 세션",
        "External agent session history, token usage, cost and provider rate limits." => {
            "외부 에이전트 세션 기록, 토큰 사용량, 비용 및 제공자 속도 제한."
        }
        "Usage and session history sources" => "사용량 및 세션 기록 소스",
        "Agent session sources" => "에이전트 세션 소스",
        "Read-only local history from coding agents. Off by default; nothing is uploaded." => {
            "코딩 에이전트의 로컬 기록을 읽기 전용으로 가져옵니다. 기본값은 꺼짐이며 아무것도 업로드하지 않습니다."
        }
        "Claude Code" => "Claude Code",
        "Codex" => "Codex",
        "OpenCode" => "OpenCode",
        "Gemini CLI" => "Gemini CLI",
        "GitHub Copilot CLI" => "GitHub Copilot CLI",
        "Cursor Agent" => "Cursor Agent",
        "Reads ~/.claude/projects transcripts and ~/.claude usage limits." => {
            "~/.claude/projects 기록과 ~/.claude 사용 한도를 읽습니다."
        }
        "Reads ~/.codex/sessions, archived sessions and the threads database." => {
            "~/.codex/sessions, 보관된 세션 및 스레드 데이터베이스를 읽습니다."
        }
        "Reads ~/.local/share/opencode SQLite databases (read-only)." => {
            "~/.local/share/opencode SQLite 데이터베이스를 읽기 전용으로 읽습니다."
        }
        "Reads ~/.gemini/tmp chat files." => "~/.gemini/tmp 채팅 파일을 읽습니다.",
        "Reads ~/.copilot/session-state event logs." => {
            "~/.copilot/session-state 이벤트 로그를 읽습니다."
        }
        "Reads ~/.cursor/projects agent transcripts." => {
            "~/.cursor/projects 에이전트 기록을 읽습니다."
        }
        "Provider rate limits" => "제공자 속도 제한",
        "Reads the CLIs' own sign-in files and polls each provider's usage endpoint." => {
            "CLI 자체 로그인 파일을 읽고 각 제공자의 사용량 엔드포인트를 조회합니다."
        }
        "Poll provider rate limits" => "제공자 속도 제한 조회",
        "Uses existing Claude Code and Codex logins read-only. Tokens stay on this computer and are never logged." => {
            "기존 Claude Code와 Codex 로그인을 읽기 전용으로 사용합니다. 토큰은 이 컴퓨터에만 남고 기록되지 않습니다."
        }
        "Refresh usage" => "사용량 새로고침",
        "Rescan enabled sources and refresh provider rate limits now." => {
            "활성화된 소스를 다시 스캔하고 제공자 속도 제한을 지금 새로고침합니다."
        }
        "Provider rate limit" => "제공자 속도 제한",
        "Token usage and cost" => "토큰 사용량 및 비용",
        "Totals from enabled external agents, priced per model where a price is known." => {
            "활성화된 외부 에이전트의 합계이며, 가격이 알려진 모델은 모델별로 비용을 계산합니다."
        }
        "Total usage" => "전체 사용량",
        "Unpriced models" => "가격 미정 모델",
        "Provider usage" => "제공자 사용량",
        "Session history" => "세션 기록",
        "Recent sessions from enabled agents. Resume runs the CLI in a terminal tab; Import copies the transcript into a new chat." => {
            "활성화된 에이전트의 최근 세션입니다. 재개는 터미널 탭에서 CLI를 실행하고, 가져오기는 기록을 새 채팅으로 복사합니다."
        }
        "Last action" => "마지막 작업",
        "No sessions yet" => "아직 세션이 없습니다",
        "Enable a source above to list its sessions here." => {
            "위에서 소스를 활성화하면 여기에 세션이 표시됩니다."
        }
        "More sessions" => "세션 더보기",
        "Resume" => "재개",
        _ => {
            return super::group_desc_ko::ko(text)
                .or_else(|| super::i18n_general::ko(text))
                .or_else(|| super::i18n_workflow::ko(text))
                .or_else(|| super::panes_b_ko::ko(text))
                .or_else(|| super::ko_shortcuts::ko(text))
                .or_else(|| super::ko_set_a::ko(text))
                .or_else(|| super::ko_gaps::ko(text));
        }
    })
}
