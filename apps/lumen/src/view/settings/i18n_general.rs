//! Korean text of the General pane's sub-pages.

/// The Korean text for a source string of those pages, if there is one.
pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        "Workspace folder" => "워크스페이스 폴더",
        "Worktrees from other tools" => "다른 도구의 워크트리",
        "Open in" => "열기 앱",
        "Editor and diffs" => "편집기와 diff",
        "Claude Code, GSD and other locations" => "Claude Code, GSD 및 기타 위치",
        "Apps in a workspace’s Open in menu" => "워크스페이스의 ‘열기’ 메뉴에 나오는 앱",
        "Saving, editor, diff and Markdown options" => "저장, 편집기, diff, Markdown 옵션",
        "Browse" => "찾아보기",
        "Workspace directory" => "워크스페이스 디렉터리",
        "Next to the repository" => "저장소 옆",
        "Use a relative path like .lumen/worktrees per project or an absolute path for a shared folder. Leave it empty to put each worktree next to its repository." => {
            "프로젝트별로는 .lumen/worktrees 같은 상대 경로를, 공유 폴더에는 절대 경로를 쓰세요. 비워 두면 각 워크트리가 저장소 옆에 만들어집니다."
        }
        "Folder per project" => "프로젝트별 폴더",
        "Create workspaces inside a repo-named subfolder (an absolute folder only)." => {
            "저장소 이름의 하위 폴더 안에 워크스페이스를 만듭니다(절대 경로 폴더에만 적용)."
        }
        "One folder" => "폴더 하나",
        "Sources" => "소스",
        "Shown sources include current and future worktrees in the sidebar." => {
            "표시로 둔 소스의 현재 및 앞으로 생길 워크트리가 사이드바에 나타납니다."
        }
        "Other locations" => "기타 위치",
        "Outside listed sources" => "목록에 없는 위치",
        "Add folder…" => "폴더 추가…",
        "Add" => "추가",
        "Show" => "표시",
        "Hidden worktrees" => "숨겨진 워크트리",
        "Remove folder" => "폴더 제거",
        "Open in apps" => "열기 앱",
        "Choose apps for the workspace’s Open in menu." => {
            "워크스페이스의 ‘열기’ 메뉴에 둘 앱을 고르세요."
        }
        "Add app" => "앱 추가",
        "Added" => "추가됨",
        "Not installed" => "설치되지 않음",
        "Custom app" => "사용자 앱",
        "Default" => "기본",
        "Default app" => "기본 앱",
        "Make default" => "기본으로 지정",
        "New app" => "새 앱",
        "Set command" => "명령 설정",
        "Opens with the system" => "시스템으로 열기",
        "Collapse app details" => "앱 세부 정보 접기",
        "Edit app" => "앱 편집",
        "Remove app" => "앱 제거",
        "Menu label" => "메뉴 이름",
        "Terminal command" => "터미널 명령",
        "Command to open this app from a terminal." => "터미널에서 이 앱을 여는 명령입니다.",
        "App name" => "앱 이름",
        "Move up" => "위로 이동",
        "Move down" => "아래로 이동",
        "Back" => "뒤로",
        "No apps added" => "추가된 앱 없음",
        "Shown by default" => "기본으로 표시",
        "All hidden" => "모두 숨김",
        "Custom rules" => "사용자 규칙",
        "Theme, zoom, density, motion and the layout of the sidebar and inspector." => {
            "테마, 확대, 밀도, 모션, 사이드바와 인스펙터 배치입니다."
        }
        "Default model, effort and approval for chat and agents, and provider accounts." => {
            "채팅과 에이전트의 기본 모델, 추론 강도, 승인 방식과 제공자 계정입니다."
        }
        "MCP servers that give agents extra tools." => {
            "에이전트에 도구를 더해 주는 MCP 서버입니다."
        }
        "Plugins add commands, hooks and skills." => "플러그인은 명령, 훅, 스킬을 더합니다.",
        "Prompts that run on a schedule." => "일정에 따라 실행되는 프롬프트입니다.",
        "Font, wrapping, keybindings and formatting for files and diffs." => {
            "파일과 diff의 글꼴, 줄 바꿈, 키 바인딩, 서식입니다."
        }
        "Shells, renderer, sessions, and terminal behavior." => {
            "셸, 렌더러, 세션, 터미널 동작입니다."
        }
        "Branch naming, base refs, and commit message style." => {
            "브랜치 이름, 기준 ref, 커밋 메시지 스타일입니다."
        }
        "Projects group the repositories that share tasks." => {
            "프로젝트는 작업을 공유하는 저장소를 묶습니다."
        }
        "Base branch, setup script and file copies for this repository." => {
            "이 저장소의 기준 브랜치, 설정 스크립트, 파일 복사입니다."
        }
        "Native desktop notifications for agent and terminal events." => {
            "에이전트와 터미널 이벤트의 데스크톱 알림입니다."
        }
        "Keyboard shortcuts for common actions." => "자주 쓰는 동작의 키보드 단축키입니다.",
        "Control terminals and agents from your phone." => {
            "휴대폰에서 터미널과 에이전트를 제어합니다."
        }
        "Stored data, trusted folders and what leaves this computer." => {
            "저장된 데이터, 신뢰한 폴더, 이 컴퓨터를 떠나는 정보입니다."
        }
        "Diagnostics, the data folder and low-level options." => {
            "진단, 데이터 폴더, 저수준 옵션입니다."
        }
        "Version, build and licences." => "버전, 빌드, 라이선스입니다.",
        "Skills and commands the agent can load." => "에이전트가 불러올 수 있는 스킬과 명령입니다.",
        "Files agents produced and how they preview." => {
            "에이전트가 만든 파일과 미리보기 방식입니다."
        }
        "Saved terminal commands you can run in one click." => {
            "한 번에 실행하는 저장된 터미널 명령입니다."
        }
        "Defaults for the Tasks and pull request pages." => {
            "작업 및 풀 리퀘스트 페이지의 기본값입니다."
        }
        "Home page, search engine, and browsing data." => {
            "홈 페이지, 검색 엔진, 브라우징 데이터입니다."
        }
        "Dictation backend and model." => "받아쓰기 백엔드와 모델입니다.",
        "Remote hosts Lumen can open workspaces on." => {
            "Lumen이 워크스페이스를 열 수 있는 원격 호스트입니다."
        }
        "Features that are still taking shape." => "아직 다듬는 중인 기능입니다.",
        "Interface" => "인터페이스",
        _ => return None,
    })
}
