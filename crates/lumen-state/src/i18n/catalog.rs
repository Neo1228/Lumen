//! The message catalog: stable ids, English source text and Korean translations.
//!
//! Entries are sorted by id (the test checks it) and looked up by binary search. To add a
//! language, add a variant to [`Language`], add its column here and extend [`Message::template`];
//! the catalog test then requires that column to be filled for every entry.

use super::Language;

/// One message: a stable id, the English source template and its Korean translation.
#[derive(Clone, Copy, Debug)]
pub struct Message {
    pub id: &'static str,
    pub source: &'static str,
    pub ko: &'static str,
}

impl Message {
    /// The template for `language`, falling back to the English source.
    pub const fn template(&self, language: Language) -> &'static str {
        match language {
            Language::En => self.source,
            Language::Ko => self.ko,
        }
    }
}

/// All messages, sorted by id.
pub static CATALOG: &[Message] = &[
    Message {
        id: "about.about_settings",
        source: "About settings",
        ko: "정보 설정",
    },
    Message {
        id: "about.check_updates",
        source: "Check for updates",
        ko: "업데이트 확인",
    },
    Message {
        id: "about.checking",
        source: "Checking for updates…",
        ko: "업데이트 확인 중…",
    },
    Message {
        id: "about.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "about.close_dialog",
        source: "Close dialog",
        ko: "대화상자 닫기",
    },
    Message {
        id: "about.idle_hint",
        source: "Check the configured release feed for a newer version.",
        ko: "설정된 릴리스 피드에서 새 버전을 확인합니다.",
    },
    Message {
        id: "about.no_channel",
        source: "no update channel configured",
        ko: "업데이트 채널이 설정되지 않았습니다",
    },
    Message {
        id: "about.platform",
        source: "Platform",
        ko: "플랫폼",
    },
    Message {
        id: "about.release_feed",
        source: "Release feed",
        ko: "릴리스 피드",
    },
    Message {
        id: "about.title",
        source: "About Lumen",
        ko: "Lumen 정보",
    },
    Message {
        id: "about.up_to_date",
        source: "Up to date · newest release {latest}",
        ko: "최신 버전입니다 · 최신 릴리스 {latest}",
    },
    Message {
        id: "about.update_available",
        source: "Update available: {latest}",
        ko: "업데이트 있음: {latest}",
    },
    Message {
        id: "about.update_available_url",
        source: "Update available: {latest} · {url}",
        ko: "업데이트 있음: {latest} · {url}",
    },
    Message {
        id: "about.update_channel",
        source: "Update channel",
        ko: "업데이트 채널",
    },
    Message {
        id: "about.version",
        source: "Version",
        ko: "버전",
    },
    Message {
        id: "about.version_line",
        source: "{version} {app_version} · {build}",
        ko: "{version} {app_version} · {build}",
    },
    Message {
        id: "access.approval_needed",
        source: "Approval needed: {detail}",
        ko: "승인 필요: {detail}",
    },
    Message {
        id: "access.assistant_responding",
        source: "Assistant is responding",
        ko: "어시스턴트가 응답 중",
    },
    Message {
        id: "access.response_complete",
        source: "Response complete",
        ko: "응답 완료",
    },
    Message {
        id: "access.streaming",
        source: "Streaming: …{tail}",
        ko: "스트리밍: …{tail}",
    },
    Message {
        id: "addrepo.added",
        source: "Added {path}",
        ko: "프로젝트 추가됨: {path}",
    },
    Message {
        id: "addrepo.back",
        source: "Back",
        ko: "뒤로",
    },
    Message {
        id: "addrepo.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "addrepo.clone.button",
        source: "Clone",
        ko: "복제",
    },
    Message {
        id: "addrepo.clone.desc",
        source: "Download a repository with git.",
        ko: "git으로 저장소를 내려받습니다.",
    },
    Message {
        id: "addrepo.clone.hint",
        source: "Enter the Git URL and choose where to clone it.",
        ko: "Git URL을 입력하고 복제할 위치를 선택하세요.",
    },
    Message {
        id: "addrepo.clone.title",
        source: "Clone from URL",
        ko: "URL에서 복제",
    },
    Message {
        id: "addrepo.cloning",
        source: "Cloning…",
        ko: "복제 중…",
    },
    Message {
        id: "addrepo.create.button",
        source: "Create",
        ko: "만들기",
    },
    Message {
        id: "addrepo.create.desc",
        source: "Make a folder and run git init in it.",
        ko: "폴더를 만들고 git init을 실행합니다.",
    },
    Message {
        id: "addrepo.create.hint",
        source: "Lumen makes the folder and runs git init in it.",
        ko: "Lumen이 폴더를 만들고 git init을 실행합니다.",
    },
    Message {
        id: "addrepo.create.title",
        source: "Create a new project",
        ko: "새 프로젝트 만들기",
    },
    Message {
        id: "addrepo.err.auth",
        source: "Git could not sign in. Check the URL and your credentials (SSH key or credential helper).",
        ko: "Git이 로그인하지 못했습니다. URL과 자격 증명(SSH 키 또는 자격 증명 도우미)을 확인하세요.",
    },
    Message {
        id: "addrepo.err.cancelled",
        source: "Clone cancelled.",
        ko: "복제를 취소했습니다.",
    },
    Message {
        id: "addrepo.err.exists",
        source: "That folder already exists and is not empty.",
        ko: "해당 폴더가 이미 있고 비어 있지 않습니다.",
    },
    Message {
        id: "addrepo.err.failed",
        source: "Git failed without a message.",
        ko: "Git이 메시지 없이 실패했습니다.",
    },
    Message {
        id: "addrepo.err.name_empty",
        source: "Enter a name for the project.",
        ko: "프로젝트 이름을 입력하세요.",
    },
    Message {
        id: "addrepo.err.name_invalid",
        source: "A name cannot contain slashes or start with a dash.",
        ko: "이름에는 슬래시를 넣거나 대시로 시작할 수 없습니다.",
    },
    Message {
        id: "addrepo.err.network",
        source: "Could not reach the host. Check the network and the URL.",
        ko: "호스트에 연결할 수 없습니다. 네트워크와 URL을 확인하세요.",
    },
    Message {
        id: "addrepo.err.not_a_folder",
        source: "That path is not a folder.",
        ko: "해당 경로는 폴더가 아닙니다.",
    },
    Message {
        id: "addrepo.err.not_found",
        source: "Repository not found. Check the URL.",
        ko: "저장소를 찾을 수 없습니다. URL을 확인하세요.",
    },
    Message {
        id: "addrepo.err.parent_create",
        source: "Could not create the folder: {reason}",
        ko: "폴더를 만들 수 없습니다: {reason}",
    },
    Message {
        id: "addrepo.err.parent_empty",
        source: "Choose a parent folder.",
        ko: "상위 폴더를 선택하세요.",
    },
    Message {
        id: "addrepo.err.parent_file",
        source: "The parent folder is a file.",
        ko: "상위 폴더가 파일입니다.",
    },
    Message {
        id: "addrepo.err.path_empty",
        source: "Enter the folder to open.",
        ko: "열 폴더 경로를 입력하세요.",
    },
    Message {
        id: "addrepo.err.url_empty",
        source: "Enter a Git URL.",
        ko: "Git URL을 입력하세요.",
    },
    Message {
        id: "addrepo.err.url_invalid",
        source: "That does not look like a Git URL.",
        ko: "Git URL 형식이 아닙니다.",
    },
    Message {
        id: "addrepo.host",
        source: "Host",
        ko: "호스트",
    },
    Message {
        id: "addrepo.host_local",
        source: "This computer",
        ko: "이 컴퓨터",
    },
    Message {
        id: "addrepo.host_local_mac",
        source: "Local Mac",
        ko: "로컬 Mac",
    },
    Message {
        id: "addrepo.host_menu",
        source: "Choose host",
        ko: "호스트 선택",
    },
    Message {
        id: "addrepo.name",
        source: "Project name",
        ko: "프로젝트 이름",
    },
    Message {
        id: "addrepo.name.placeholder",
        source: "my-project",
        ko: "my-project",
    },
    Message {
        id: "addrepo.open.button",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "addrepo.open.desc",
        source: "Use a Git repository or folder already on this computer.",
        ko: "이 컴퓨터에 있는 Git 저장소나 폴더를 사용합니다.",
    },
    Message {
        id: "addrepo.open.hint",
        source: "Enter the path of the folder.",
        ko: "폴더 경로를 입력하세요.",
    },
    Message {
        id: "addrepo.open.title",
        source: "Open a folder",
        ko: "폴더 열기",
    },
    Message {
        id: "addrepo.other",
        source: "Other ways to add",
        ko: "다른 추가 방법",
    },
    Message {
        id: "addrepo.parent",
        source: "Parent folder",
        ko: "상위 폴더",
    },
    Message {
        id: "addrepo.parent.placeholder",
        source: "/path/to/projects",
        ko: "/path/to/projects",
    },
    Message {
        id: "addrepo.path",
        source: "Folder path",
        ko: "폴더 경로",
    },
    Message {
        id: "addrepo.preparing",
        source: "Preparing…",
        ko: "준비 중…",
    },
    Message {
        id: "addrepo.subtitle_empty",
        source: "Add a project to get started with Lumen.",
        ko: "Lumen을 시작하려면 프로젝트를 추가하세요.",
    },
    Message {
        id: "addrepo.target",
        source: "Will be created at {path}",
        ko: "{path}에 만들어집니다",
    },
    Message {
        id: "addrepo.title",
        source: "Add a project",
        ko: "프로젝트 추가",
    },
    Message {
        id: "addrepo.url",
        source: "Git URL",
        ko: "Git URL",
    },
    Message {
        id: "addrepo.url.placeholder",
        source: "https://github.com/user/repo.git",
        ko: "https://github.com/user/repo.git",
    },
    Message {
        id: "agents.agents",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "agents.all_installed",
        source: "Every catalog agent is installed.",
        ko: "모든 목록 에이전트가 설치되었습니다.",
    },
    Message {
        id: "agents.available",
        source: "Available to install",
        ko: "설치 가능",
    },
    Message {
        id: "agents.checking",
        source: "Checking…",
        ko: "확인 중…",
    },
    Message {
        id: "agents.close_catalog",
        source: "Close agent catalog",
        ko: "에이전트 목록 닫기",
    },
    Message {
        id: "agents.continue_hint",
        source: "Claude and Codex sessions for this workspace",
        ko: "이 워크스페이스의 Claude 및 Codex 세션",
    },
    Message {
        id: "agents.continue_session",
        source: "Continue a session",
        ko: "세션 이어하기",
    },
    Message {
        id: "agents.copy",
        source: "Copy",
        ko: "복사",
    },
    Message {
        id: "agents.detected_n",
        source: "{n} detected",
        ko: "{n}개 감지",
    },
    Message {
        id: "agents.detecting",
        source: "Detecting…",
        ko: "감지 중…",
    },
    Message {
        id: "agents.detecting_installed",
        source: "Detecting installed agents…",
        ko: "설치된 에이전트 감지 중…",
    },
    Message {
        id: "agents.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "agents.failed",
        source: "{name} failed",
        ko: "{name} 실패",
    },
    Message {
        id: "agents.hide",
        source: "Hide",
        ko: "숨기기",
    },
    Message {
        id: "agents.install_note",
        source: "Install {cli} to launch it here, then Refresh.",
        ko: "여기서 실행하려면 {cli, josa, 을, 를} 설치한 뒤 새로고침하세요.",
    },
    Message {
        id: "agents.installed",
        source: "Installed",
        ko: "설치됨",
    },
    Message {
        id: "agents.launch",
        source: "Launch",
        ko: "실행",
    },
    Message {
        id: "agents.launch_subtitle",
        source: "Launch an installed CLI agent in a terminal tab for this workspace.",
        ko: "이 워크스페이스에서 설치된 CLI 에이전트를 터미널 탭으로 실행합니다.",
    },
    Message {
        id: "agents.loading_sessions",
        source: "Loading sessions…",
        ko: "세션 불러오는 중…",
    },
    Message {
        id: "agents.model",
        source: "Model",
        ko: "모델",
    },
    Message {
        id: "agents.model_chip",
        source: "{cli} model {label}",
        ko: "{cli} 모델 {label}",
    },
    Message {
        id: "agents.no_agents",
        source: "No agents detected. Install one below or refresh detection.",
        ko: "감지된 에이전트가 없습니다. 아래에서 설치하거나 감지를 새로고침하세요.",
    },
    Message {
        id: "agents.no_default_prompt",
        source: "No default prompt",
        ko: "기본 프롬프트 없음",
    },
    Message {
        id: "agents.no_sessions",
        source: "No Claude or Codex sessions for this workspace.",
        ko: "이 워크스페이스의 Claude 또는 Codex 세션이 없습니다.",
    },
    Message {
        id: "agents.not_installed",
        source: "Not installed",
        ko: "설치 안 됨",
    },
    Message {
        id: "agents.open_page",
        source: "Open page",
        ko: "페이지 열기",
    },
    Message {
        id: "agents.others_n",
        source: "{n} agents",
        ko: "에이전트 {n}개",
    },
    Message {
        id: "agents.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "agents.resume",
        source: "Resume",
        ko: "이어하기",
    },
    Message {
        id: "agents.retry",
        source: "Retry",
        ko: "다시 시도",
    },
    Message {
        id: "agents.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "agents.tokens_n",
        source: "{n} tokens",
        ko: "토큰 {n}",
    },
    Message {
        id: "agents.untitled",
        source: "Untitled session",
        ko: "제목 없는 세션",
    },
    Message {
        id: "agents.version_path",
        source: "v{version} · {path}",
        ko: "v{version} · {path}",
    },
    Message {
        id: "appmenu.application",
        source: "Application menu",
        ko: "애플리케이션 메뉴",
    },
    Message {
        id: "appmenu.close",
        source: "Close menu",
        ko: "메뉴 닫기",
    },
    Message {
        id: "appmenu.menu",
        source: "{title} menu",
        ko: "{title} 메뉴",
    },
    Message {
        id: "appmenu.submenu",
        source: "{title} submenu",
        ko: "{title} 하위 메뉴",
    },
    Message {
        id: "artifacts.action.all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "artifacts.action.created",
        source: "Created",
        ko: "생성됨",
    },
    Message {
        id: "artifacts.action.edited",
        source: "Edited",
        ko: "수정됨",
    },
    Message {
        id: "artifacts.action.written",
        source: "Written",
        ko: "작성됨",
    },
    Message {
        id: "artifacts.all_sessions",
        source: "All sessions",
        ko: "모든 세션",
    },
    Message {
        id: "artifacts.binary",
        source: "Binary file",
        ko: "바이너리 파일",
    },
    Message {
        id: "artifacts.binary_unavailable",
        source: "{size} — text preview is unavailable",
        ko: "{size} — 텍스트 미리보기를 쓸 수 없습니다",
    },
    Message {
        id: "artifacts.check_aria",
        source: "Select {path}",
        ko: "{path} 선택",
    },
    Message {
        id: "artifacts.column.action",
        source: "Action",
        ko: "작업",
    },
    Message {
        id: "artifacts.column.name",
        source: "Name",
        ko: "이름",
    },
    Message {
        id: "artifacts.column.session",
        source: "Session",
        ko: "세션",
    },
    Message {
        id: "artifacts.copy_content",
        source: "Copy content",
        ko: "내용 복사",
    },
    Message {
        id: "artifacts.copy_path",
        source: "Copy path",
        ko: "경로 복사",
    },
    Message {
        id: "artifacts.empty_hint",
        source: "Files the agent writes or edits with its edit tools appear here per session.",
        ko: "에이전트가 편집 도구로 쓰거나 고친 파일이 세션별로 여기에 나타납니다.",
    },
    Message {
        id: "artifacts.empty_title",
        source: "No artifacts yet",
        ko: "아티팩트가 없습니다",
    },
    Message {
        id: "artifacts.file_count",
        source: "{n, plural, one {# file} other {# files}}",
        ko: "파일 {n}개",
    },
    Message {
        id: "artifacts.filter_session",
        source: "Session: {name}",
        ko: "세션: {name}",
    },
    Message {
        id: "artifacts.more_not_shown",
        source: "{n, plural, one {# more artifact not shown} other {# more artifacts not shown}}",
        ko: "표시하지 않은 아티팩트 {n}개",
    },
    Message {
        id: "artifacts.no_selected",
        source: "No artifact selected",
        ko: "선택한 아티팩트 없음",
    },
    Message {
        id: "artifacts.preview_bounded",
        source: "The preview is bounded; open the file for the rest.",
        ko: "미리보기는 일부만 보여 줍니다. 나머지는 파일을 여세요.",
    },
    Message {
        id: "artifacts.preview_meta",
        source: "{size} · {lines} lines",
        ko: "{size} · {lines}줄",
    },
    Message {
        id: "artifacts.preview_partial",
        source: "Showing part of {size} ({lines} lines). Copy content copies the loaded preview.",
        ko: "{size} 중 일부({lines}줄)를 표시합니다. 내용 복사는 불러온 부분만 복사합니다.",
    },
    Message {
        id: "artifacts.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "artifacts.reveal",
        source: "Reveal",
        ko: "보기",
    },
    Message {
        id: "artifacts.reveal_hint",
        source: "Reveal opens the file in the inspector when it exists.",
        ko: "보기는 파일이 있으면 인스펙터에서 엽니다.",
    },
    Message {
        id: "artifacts.search_clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "artifacts.search_placeholder",
        source: "Search artifacts by path, session or tool",
        ko: "경로, 세션 또는 도구로 결과물 검색",
    },
    Message {
        id: "artifacts.select_hint",
        source: "Select a file to preview it.",
        ko: "미리 볼 파일을 선택하세요.",
    },
    Message {
        id: "artifacts.selection_all",
        source: "Select all",
        ko: "모두 선택",
    },
    Message {
        id: "artifacts.selection_clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "artifacts.selection_count",
        source: "{n} selected",
        ko: "{n}개 선택됨",
    },
    Message {
        id: "artifacts.session",
        source: "Session",
        ko: "세션",
    },
    Message {
        id: "artifacts.title",
        source: "Artifacts",
        ko: "아티팩트",
    },
    Message {
        id: "automations.count_summary",
        source: "{total} automations · {active} active",
        ko: "자동화 {total}개 · 활성 {active}개",
    },
    Message {
        id: "automations.delete.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "automations.delete.confirm",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "automations.delete.detail",
        source: "{name} will stop running and its schedule will be removed.",
        ko: "{name} 자동화가 중지되고 예약이 삭제됩니다.",
    },
    Message {
        id: "automations.delete.title",
        source: "Delete automation?",
        ko: "자동화를 삭제할까요?",
    },
    Message {
        id: "automations.disable",
        source: "Disable",
        ko: "비활성화",
    },
    Message {
        id: "automations.editor.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "automations.editor.catchup",
        source: "Missed runs",
        ko: "놓친 실행",
    },
    Message {
        id: "automations.editor.catchup.all",
        source: "All",
        ko: "모두",
    },
    Message {
        id: "automations.editor.catchup.all_hint",
        source: "Run every missed slot, oldest first, up to 24 runs.",
        ko: "놓친 슬롯을 모두 오래된 순으로 최대 24회 실행합니다.",
    },
    Message {
        id: "automations.editor.catchup.once",
        source: "Once",
        ko: "한 번",
    },
    Message {
        id: "automations.editor.catchup.once_hint",
        source: "Run one catch-up for slots missed in the last 7 days.",
        ko: "지난 7일 안에 놓친 슬롯을 한 번 따라잡습니다.",
    },
    Message {
        id: "automations.editor.catchup.skip",
        source: "Skip",
        ko: "건너뛰기",
    },
    Message {
        id: "automations.editor.catchup.skip_hint",
        source: "Run a missed slot only while it is at most 5 minutes late.",
        ko: "5분 이내로 늦은 슬롯만 실행합니다.",
    },
    Message {
        id: "automations.editor.close",
        source: "Close editor",
        ko: "편집기 닫기",
    },
    Message {
        id: "automations.editor.cron",
        source: "Cron expression",
        ko: "Cron 표현식",
    },
    Message {
        id: "automations.editor.cron_placeholder",
        source: "minute hour day month weekday",
        ko: "분 시 일 월 요일",
    },
    Message {
        id: "automations.editor.footer_note",
        source: "Once saved, this automation runs automatically until paused.",
        ko: "저장하면 일시 중지할 때까지 자동으로 실행됩니다.",
    },
    Message {
        id: "automations.editor.fresh_worktree",
        source: "Fresh worktree per run",
        ko: "실행마다 새 워크트리",
    },
    Message {
        id: "automations.editor.fresh_worktree_hint",
        source: "Each run branches a clean sibling worktree and leaves the original workspace untouched.",
        ko: "각 실행이 깨끗한 형제 워크트리를 만들고 원래 작업 공간은 그대로 둡니다.",
    },
    Message {
        id: "automations.editor.fresh_worktree_option",
        source: "Create a new git worktree for every run",
        ko: "실행할 때마다 새 git 워크트리 만들기",
    },
    Message {
        id: "automations.editor.minute",
        source: "Minute",
        ko: "분",
    },
    Message {
        id: "automations.editor.mode.existing",
        source: "Existing",
        ko: "기존",
    },
    Message {
        id: "automations.editor.mode.new_run",
        source: "New run",
        ko: "새 실행",
    },
    Message {
        id: "automations.editor.name",
        source: "Name",
        ko: "이름",
    },
    Message {
        id: "automations.editor.name_placeholder",
        source: "Nightly dependency audit",
        ko: "야간 의존성 점검",
    },
    Message {
        id: "automations.editor.precheck",
        source: "Precheck command",
        ko: "사전 검사 명령",
    },
    Message {
        id: "automations.editor.precheck_hint",
        source: "Optional shell command run before each prompt; a failed precheck skips the run.",
        ko: "각 프롬프트 전에 실행할 셸 명령(선택). 실패하면 실행을 건너뜁니다.",
    },
    Message {
        id: "automations.editor.precheck_placeholder",
        source: "test -x ./scripts/check.sh",
        ko: "test -x ./scripts/check.sh",
    },
    Message {
        id: "automations.editor.prompt",
        source: "Prompt",
        ko: "프롬프트",
    },
    Message {
        id: "automations.editor.prompt_placeholder",
        source: "Describe what the agent should do on each run…",
        ko: "각 실행에서 에이전트가 할 일을 적으세요…",
    },
    Message {
        id: "automations.editor.save",
        source: "Save Changes",
        ko: "변경 저장",
    },
    Message {
        id: "automations.editor.schedule",
        source: "Schedule",
        ko: "일정",
    },
    Message {
        id: "automations.editor.time",
        source: "Time",
        ko: "시간",
    },
    Message {
        id: "automations.editor.time.minus",
        source: "Earlier",
        ko: "이전",
    },
    Message {
        id: "automations.editor.time.plus",
        source: "Later",
        ko: "다음",
    },
    Message {
        id: "automations.editor.time_placeholder",
        source: "09:00",
        ko: "09:00",
    },
    Message {
        id: "automations.editor.timezone",
        source: "Time zone",
        ko: "시간대",
    },
    Message {
        id: "automations.editor.timezone.next",
        source: "Next time zone",
        ko: "다음 시간대",
    },
    Message {
        id: "automations.editor.timezone.prev",
        source: "Previous time zone",
        ko: "이전 시간대",
    },
    Message {
        id: "automations.editor.timezone_aria",
        source: "Time zone {zone}",
        ko: "시간대 {zone}",
    },
    Message {
        id: "automations.editor.title_edit",
        source: "Edit automation",
        ko: "자동화 편집",
    },
    Message {
        id: "automations.editor.title_new",
        source: "New automation",
        ko: "새 자동화",
    },
    Message {
        id: "automations.editor.weekday",
        source: "Day",
        ko: "요일",
    },
    Message {
        id: "automations.editor.weekday.next",
        source: "Next day",
        ko: "다음 요일",
    },
    Message {
        id: "automations.editor.weekday.prev",
        source: "Previous day",
        ko: "이전 요일",
    },
    Message {
        id: "automations.editor.workspace",
        source: "Workspace",
        ko: "작업 공간",
    },
    Message {
        id: "automations.editor.workspace_mode",
        source: "Workspace mode",
        ko: "작업 공간 모드",
    },
    Message {
        id: "automations.editor.workspace_placeholder",
        source: "/path/to/repository",
        ko: "/저장소/경로",
    },
    Message {
        id: "automations.empty_detail",
        source: "Create one to run a prompt on a schedule, in this workspace or a fresh worktree.",
        ko: "예약에 따라 이 작업 공간이나 새 워크트리에서 프롬프트를 실행할 자동화를 만드세요.",
    },
    Message {
        id: "automations.empty_title",
        source: "No automations yet",
        ko: "아직 자동화가 없습니다",
    },
    Message {
        id: "automations.enable",
        source: "Enable",
        ko: "활성화",
    },
    Message {
        id: "automations.group.active",
        source: "Active",
        ko: "활성",
    },
    Message {
        id: "automations.group.paused",
        source: "Paused",
        ko: "일시 중지",
    },
    Message {
        id: "automations.group_count",
        source: "{label} · {n}",
        ko: "{label} · {n}",
    },
    Message {
        id: "automations.never_run",
        source: "Never",
        ko: "없음",
    },
    Message {
        id: "automations.new",
        source: "New Automation",
        ko: "새 자동화",
    },
    Message {
        id: "automations.preset.custom",
        source: "Custom cron",
        ko: "사용자 지정 cron",
    },
    Message {
        id: "automations.preset.daily",
        source: "Daily",
        ko: "매일",
    },
    Message {
        id: "automations.preset.hourly",
        source: "Hourly",
        ko: "매시간",
    },
    Message {
        id: "automations.preset.weekdays",
        source: "Weekdays",
        ko: "평일",
    },
    Message {
        id: "automations.preset.weekly",
        source: "Weekly",
        ko: "매주",
    },
    Message {
        id: "automations.refresh",
        source: "Refresh automations",
        ko: "자동화 새로 고침",
    },
    Message {
        id: "automations.row.delete_aria",
        source: "Delete {name}",
        ko: "{name} 삭제",
    },
    Message {
        id: "automations.row.edit_aria",
        source: "Edit {name}",
        ko: "{name} 편집",
    },
    Message {
        id: "automations.row.toggle_aria",
        source: "{action} {name}",
        ko: "{name} {action}",
    },
    Message {
        id: "automations.run.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "automations.run.status.failed",
        source: "Failed",
        ko: "실패",
    },
    Message {
        id: "automations.run.status.other",
        source: "Recorded",
        ko: "기록됨",
    },
    Message {
        id: "automations.run.status.ready",
        source: "Ready",
        ko: "준비됨",
    },
    Message {
        id: "automations.run.status.skipped_archived",
        source: "Skipped · archived",
        ko: "건너뜀 · 보관됨",
    },
    Message {
        id: "automations.run.status.skipped_precheck",
        source: "Skipped · precheck",
        ko: "건너뜀 · 사전 검사",
    },
    Message {
        id: "automations.run.status.skipped_sleeping",
        source: "Skipped · sleeping",
        ko: "건너뜀 · 절전",
    },
    Message {
        id: "automations.run_now",
        source: "Run now",
        ko: "지금 실행",
    },
    Message {
        id: "automations.runs.count",
        source: "{n} recorded runs",
        ko: "기록된 실행 {n}개",
    },
    Message {
        id: "automations.runs.empty_detail",
        source: "Runs appear here with their status after an automation fires.",
        ko: "자동화가 실행되면 상태와 함께 여기에 기록됩니다.",
    },
    Message {
        id: "automations.runs.empty_title",
        source: "No runs yet",
        ko: "아직 실행 기록이 없습니다",
    },
    Message {
        id: "automations.schedule.daily",
        source: "Daily at {time}",
        ko: "매일 {time}",
    },
    Message {
        id: "automations.schedule.hourly",
        source: "Hourly at minute {minute}",
        ko: "매시 {minute}분",
    },
    Message {
        id: "automations.schedule.weekdays",
        source: "Weekdays at {time}",
        ko: "평일 {time}",
    },
    Message {
        id: "automations.schedule.weekly",
        source: "Day {dow} at {time}",
        ko: "요일 {dow} {time}",
    },
    Message {
        id: "automations.schedule.with_catchup",
        source: "{schedule} · catch-up {catchup}",
        ko: "{schedule} · 따라잡기 {catchup}",
    },
    Message {
        id: "automations.schedule.with_zone",
        source: "{schedule} · {zone}",
        ko: "{schedule} · {zone}",
    },
    Message {
        id: "automations.schedule.with_zone_catchup",
        source: "{schedule} · {zone} · catch-up {catchup}",
        ko: "{schedule} · {zone} · 따라잡기 {catchup}",
    },
    Message {
        id: "automations.state.off",
        source: "Off",
        ko: "끔",
    },
    Message {
        id: "automations.state.on",
        source: "On",
        ko: "켬",
    },
    Message {
        id: "automations.tab.automations",
        source: "Automations",
        ko: "자동화",
    },
    Message {
        id: "automations.tab.runs",
        source: "Runs",
        ko: "실행",
    },
    Message {
        id: "automations.title",
        source: "Automations",
        ko: "자동화",
    },
    Message {
        id: "automations.weekday.friday",
        source: "Friday",
        ko: "금요일",
    },
    Message {
        id: "automations.weekday.monday",
        source: "Monday",
        ko: "월요일",
    },
    Message {
        id: "automations.weekday.saturday",
        source: "Saturday",
        ko: "토요일",
    },
    Message {
        id: "automations.weekday.sunday",
        source: "Sunday",
        ko: "일요일",
    },
    Message {
        id: "automations.weekday.thursday",
        source: "Thursday",
        ko: "목요일",
    },
    Message {
        id: "automations.weekday.tuesday",
        source: "Tuesday",
        ko: "화요일",
    },
    Message {
        id: "automations.weekday.wednesday",
        source: "Wednesday",
        ko: "수요일",
    },
    Message {
        id: "board.archived",
        source: "archived",
        ko: "보관됨",
    },
    Message {
        id: "board.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "board.close_board",
        source: "Close workspace board",
        ko: "워크스페이스 보드 닫기",
    },
    Message {
        id: "board.current",
        source: "current",
        ko: "현재",
    },
    Message {
        id: "board.description",
        source: "{n} workspaces · agent, branch, PR and CI, last activity · Enter opens, Tab switches to rows",
        ko: "워크스페이스 {n}개 · 에이전트, 브랜치, PR, CI, 최근 활동 · Enter 열기, Tab 행 전환",
    },
    Message {
        id: "board.detached",
        source: "detached HEAD",
        ko: "분리된 HEAD",
    },
    Message {
        id: "board.main",
        source: "main",
        ko: "메인",
    },
    Message {
        id: "board.no_pr",
        source: "no PR",
        ko: "PR 없음",
    },
    Message {
        id: "board.no_workspaces",
        source: "No workspaces to show",
        ko: "표시할 워크스페이스가 없습니다",
    },
    Message {
        id: "board.none_yet",
        source: "No workspaces yet · open a git repository to start",
        ko: "아직 워크스페이스가 없습니다 · git 저장소를 열어 시작하세요",
    },
    Message {
        id: "board.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "board.prompt",
        source: "Prompt",
        ko: "프롬프트",
    },
    Message {
        id: "board.prompt_aria",
        source: "Prompt for the selected workspace",
        ko: "선택한 워크스페이스에 프롬프트",
    },
    Message {
        id: "board.prompt_placeholder",
        source: "Ask the selected workspace to do something",
        ko: "선택한 워크스페이스에 할 일을 요청하세요",
    },
    Message {
        id: "board.restore",
        source: "Restore",
        ko: "복원",
    },
    Message {
        id: "board.run_prompt",
        source: "Run prompt",
        ko: "프롬프트 실행",
    },
    Message {
        id: "board.scanning",
        source: "Scanning workspaces…",
        ko: "워크스페이스 검사 중…",
    },
    Message {
        id: "board.sleep",
        source: "Sleep",
        ko: "절전",
    },
    Message {
        id: "board.sleeping",
        source: "sleeping",
        ko: "절전 중",
    },
    Message {
        id: "board.title",
        source: "Workspace board",
        ko: "워크스페이스 보드",
    },
    Message {
        id: "board.wake",
        source: "Wake",
        ko: "깨우기",
    },
    Message {
        id: "browser.back",
        source: "Back",
        ko: "뒤로",
    },
    Message {
        id: "browser.bookmark.add",
        source: "Bookmark this page",
        ko: "이 페이지 북마크",
    },
    Message {
        id: "browser.bookmark.remove",
        source: "Remove bookmark",
        ko: "북마크 삭제",
    },
    Message {
        id: "browser.bookmarks.empty",
        source: "No bookmarks yet. Press the star next to the address bar to save a page.",
        ko: "아직 북마크가 없습니다. 주소창 옆 별을 눌러 페이지를 저장하세요.",
    },
    Message {
        id: "browser.browser_page",
        source: "Browser page",
        ko: "브라우저 페이지",
    },
    Message {
        id: "browser.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "browser.clear_cache",
        source: "Clear cache",
        ko: "캐시 지우기",
    },
    Message {
        id: "browser.clear_cookies",
        source: "Clear cookies",
        ko: "쿠키 지우기",
    },
    Message {
        id: "browser.clear_storage",
        source: "Clear storage",
        ko: "저장소 지우기",
    },
    Message {
        id: "browser.close_find",
        source: "Close find",
        ko: "찾기 닫기",
    },
    Message {
        id: "browser.close_panel",
        source: "Close browser panel",
        ko: "브라우저 패널 닫기",
    },
    Message {
        id: "browser.composition",
        source: "Composition: {text}",
        ko: "구성 중: {text}",
    },
    Message {
        id: "browser.console_count",
        source: "Console · {n}",
        ko: "콘솔 · {n}",
    },
    Message {
        id: "browser.copy_png",
        source: "Copy PNG",
        ko: "PNG 복사",
    },
    Message {
        id: "browser.desktop",
        source: "Desktop",
        ko: "데스크톱",
    },
    Message {
        id: "browser.device",
        source: "Device: {id}",
        ko: "기기: {id}",
    },
    Message {
        id: "browser.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "browser.downloads.empty",
        source: "No downloads in this session",
        ko: "이번 세션에는 다운로드가 없습니다",
    },
    Message {
        id: "browser.drawer.close",
        source: "Close panel",
        ko: "패널 닫기",
    },
    Message {
        id: "browser.emulate",
        source: "Emulate {label}",
        ko: "{label} 에뮬레이션",
    },
    Message {
        id: "browser.enter_url",
        source: "Enter URL",
        ko: "URL 입력",
    },
    Message {
        id: "browser.err",
        source: "ERR",
        ko: "오류",
    },
    Message {
        id: "browser.find_in_page",
        source: "Find in page",
        ko: "페이지에서 찾기",
    },
    Message {
        id: "browser.forward",
        source: "Forward",
        ko: "앞으로",
    },
    Message {
        id: "browser.go",
        source: "Go",
        ko: "이동",
    },
    Message {
        id: "browser.history.empty",
        source: "No pages match this view",
        ko: "이 보기에 맞는 페이지가 없습니다",
    },
    Message {
        id: "browser.history.search",
        source: "Search history",
        ko: "방문 기록 검색",
    },
    Message {
        id: "browser.load_hint",
        source: "Use the address bar or /browser open <url> to load a page",
        ko: "주소 표시줄이나 /browser open <url>로 페이지를 여세요",
    },
    Message {
        id: "browser.loading",
        source: "Loading…",
        ko: "불러오는 중…",
    },
    Message {
        id: "browser.loading_pct",
        source: "Loading… {percent}%",
        ko: "불러오는 중… {percent}%",
    },
    Message {
        id: "browser.logs_aria",
        source: "Browser console and network log",
        ko: "브라우저 콘솔 및 네트워크 로그",
    },
    Message {
        id: "browser.match_case",
        source: "Match case",
        ko: "대소문자 구분",
    },
    Message {
        id: "browser.menu.bookmarks",
        source: "Bookmarks",
        ko: "북마크",
    },
    Message {
        id: "browser.menu.devtools",
        source: "Console & network",
        ko: "콘솔 및 네트워크",
    },
    Message {
        id: "browser.menu.downloads",
        source: "Downloads",
        ko: "다운로드",
    },
    Message {
        id: "browser.menu.external",
        source: "Open in default browser",
        ko: "기본 브라우저에서 열기",
    },
    Message {
        id: "browser.menu.find",
        source: "Find on page",
        ko: "페이지에서 찾기",
    },
    Message {
        id: "browser.menu.history",
        source: "History",
        ko: "방문 기록",
    },
    Message {
        id: "browser.menu.reload",
        source: "Reload",
        ko: "새로고침",
    },
    Message {
        id: "browser.menu.settings",
        source: "Browser settings…",
        ko: "브라우저 설정…",
    },
    Message {
        id: "browser.menu.title",
        source: "Browser menu",
        ko: "브라우저 메뉴",
    },
    Message {
        id: "browser.menu.zoom",
        source: "Zoom",
        ko: "확대/축소",
    },
    Message {
        id: "browser.menu.zoom_reset",
        source: "Reset zoom",
        ko: "확대/축소 초기화",
    },
    Message {
        id: "browser.network_count",
        source: "Network · {n}",
        ko: "네트워크 · {n}",
    },
    Message {
        id: "browser.new_tab",
        source: "New tab",
        ko: "새 탭",
    },
    Message {
        id: "browser.newtab.empty",
        source: "Pages you bookmark and visit will show up here.",
        ko: "북마크하거나 방문한 페이지가 여기에 표시됩니다.",
    },
    Message {
        id: "browser.newtab.hint",
        source: "Type a URL in the address bar, or pick a saved page below.",
        ko: "주소창에 URL을 입력하거나 아래 저장된 페이지를 고르세요.",
    },
    Message {
        id: "browser.newtab.recent",
        source: "Recent",
        ko: "최근",
    },
    Message {
        id: "browser.next",
        source: "Next",
        ko: "다음",
    },
    Message {
        id: "browser.no_console",
        source: "No console events captured yet",
        ko: "아직 기록된 콘솔 이벤트가 없습니다",
    },
    Message {
        id: "browser.no_network",
        source: "No network requests captured yet",
        ko: "아직 기록된 네트워크 요청이 없습니다",
    },
    Message {
        id: "browser.no_open_pages",
        source: "No open pages",
        ko: "열린 페이지가 없습니다",
    },
    Message {
        id: "browser.open_pages",
        source: "Open pages",
        ko: "열린 페이지",
    },
    Message {
        id: "browser.page_unavailable",
        source: "Page unavailable",
        ko: "페이지를 열 수 없습니다",
    },
    Message {
        id: "browser.pages_count",
        source: "Pages · {n}",
        ko: "페이지 · {n}",
    },
    Message {
        id: "browser.panel_title",
        source: "Browser · {page}",
        ko: "브라우저 · {page}",
    },
    Message {
        id: "browser.prev",
        source: "Prev",
        ko: "이전",
    },
    Message {
        id: "browser.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "browser.refresh_logs",
        source: "Refresh logs",
        ko: "로그 새로고침",
    },
    Message {
        id: "browser.refresh_pages",
        source: "Refresh pages",
        ko: "페이지 새로고침",
    },
    Message {
        id: "browser.row.open",
        source: "Open {name}",
        ko: "{name} 열기",
    },
    Message {
        id: "browser.screenshot",
        source: "Screenshot",
        ko: "스크린샷",
    },
    Message {
        id: "browser.switch_page",
        source: "Switch to page {title}",
        ko: "{title} 페이지로 전환",
    },
    Message {
        id: "chat.approval.allow",
        source: "Allow",
        ko: "허용",
    },
    Message {
        id: "chat.approval.allow_file",
        source: "Allow file",
        ko: "파일 허용",
    },
    Message {
        id: "chat.approval.allow_tool",
        source: "Allow {tool}?",
        ko: "{tool, josa, 을, 를} 허용할까요?",
    },
    Message {
        id: "chat.approval.approve_plan",
        source: "Approve plan",
        ko: "계획 승인",
    },
    Message {
        id: "chat.approval.approve_selected",
        source: "Approve selected",
        ko: "선택 항목 승인",
    },
    Message {
        id: "chat.approval.changed",
        source: "changed",
        ko: "변경됨",
    },
    Message {
        id: "chat.approval.decline",
        source: "Decline",
        ko: "거절",
    },
    Message {
        id: "chat.approval.deleted",
        source: "deleted",
        ko: "삭제됨",
    },
    Message {
        id: "chat.approval.deny",
        source: "Deny",
        ko: "거부",
    },
    Message {
        id: "chat.approval.deny_file",
        source: "Deny file",
        ko: "파일 거부",
    },
    Message {
        id: "chat.approval.inline",
        source: "Inline",
        ko: "인라인",
    },
    Message {
        id: "chat.approval.inline_diff",
        source: "inline diff",
        ko: "인라인 diff",
    },
    Message {
        id: "chat.approval.keep_planning",
        source: "Keep planning",
        ko: "계획 계속하기",
    },
    Message {
        id: "chat.approval.kind_stats",
        source: "{kind} {path} +{added} -{removed}",
        ko: "{kind} {path} +{added} -{removed}",
    },
    Message {
        id: "chat.approval.lines_hidden",
        source: "… more lines hidden",
        ko: "… 줄 숨겨짐",
    },
    Message {
        id: "chat.approval.more_files",
        source: "{count, plural, one {… # more file} other {… # more files}}",
        ko: "… 파일 {count}개 더 있음",
    },
    Message {
        id: "chat.approval.more_lines",
        source: "{count, plural, one {… # more line} other {… # more lines}}",
        ko: "… {count}줄 더 있음",
    },
    Message {
        id: "chat.approval.more_waiting",
        source: "{n} more waiting",
        ko: "{n}개 더 대기 중",
    },
    Message {
        id: "chat.approval.needs_answer",
        source: "{tool} needs an answer",
        ko: "{tool}에 답이 필요합니다",
    },
    Message {
        id: "chat.approval.new_file",
        source: "new file",
        ko: "새 파일",
    },
    Message {
        id: "chat.approval.open_sign_in",
        source: "Open sign-in page",
        ko: "로그인 페이지 열기",
    },
    Message {
        id: "chat.approval.preview_truncated",
        source: "Preview truncated · approve or deny the whole patch",
        ko: "미리보기 잘림 · 전체 패치를 승인하거나 거부하세요",
    },
    Message {
        id: "chat.approval.review_plan",
        source: "Review proposed plan",
        ko: "제안된 계획 검토",
    },
    Message {
        id: "chat.approval.sign_in_requested",
        source: "Sign-in requested",
        ko: "로그인 요청됨",
    },
    Message {
        id: "chat.approval.skip",
        source: "Skip",
        ko: "건너뛰기",
    },
    Message {
        id: "chat.approval.split",
        source: "Split",
        ko: "분할",
    },
    Message {
        id: "chat.approval.split_diff",
        source: "split diff",
        ko: "나란히 diff",
    },
    Message {
        id: "chat.approval.terminal_choice",
        source: "{tool} is waiting for a choice in the terminal",
        ko: "{tool, josa, 이, 가} 터미널에서 선택을 기다리는 중입니다",
    },
    Message {
        id: "chat.approval.tool_prefix",
        source: "Tool: ",
        ko: "도구: ",
    },
    Message {
        id: "chat.assistant_message",
        source: "Assistant message",
        ko: "어시스턴트 메시지",
    },
    Message {
        id: "chat.background_summary",
        source: "{active} running · {total} total",
        ko: "{active}개 실행 중 · 전체 {total}개",
    },
    Message {
        id: "chat.background_tasks",
        source: "Background tasks",
        ko: "백그라운드 작업",
    },
    Message {
        id: "chat.cancel_restore",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "chat.code.copy",
        source: "Copy code",
        ko: "코드 복사",
    },
    Message {
        id: "chat.code.disable_wrap",
        source: "Disable line wrap",
        ko: "줄 바꿈 끄기",
    },
    Message {
        id: "chat.code.plain_text",
        source: "Plain text",
        ko: "일반 텍스트",
    },
    Message {
        id: "chat.code.wrap",
        source: "Wrap lines",
        ko: "줄 바꿈",
    },
    Message {
        id: "chat.composer.aria",
        source: "Message composer",
        ko: "메시지 입력창",
    },
    Message {
        id: "chat.composer.attach",
        source: "Attach file",
        ko: "파일 첨부",
    },
    Message {
        id: "chat.composer.attached_images",
        source: "Attached images",
        ko: "첨부된 이미지",
    },
    Message {
        id: "chat.composer.commit_not_branch",
        source: "Commit {label} (not a branch)",
        ko: "커밋 {label} (브랜치 아님)",
    },
    Message {
        id: "chat.composer.context_usage",
        source: "Context usage: {used} of {total} tokens, {percent}% of window ({kind})",
        ko: "컨텍스트 사용량: {total} 토큰 중 {used} 사용 · 컨텍스트 창의 {percent}% ({kind})",
    },
    Message {
        id: "chat.composer.copy",
        source: "Copy {value}",
        ko: "{value} 복사",
    },
    Message {
        id: "chat.composer.dictate",
        source: "Dictate (Ctrl+Shift+M)",
        ko: "받아쓰기 (Ctrl+Shift+M)",
    },
    Message {
        id: "chat.composer.dictating",
        source: "Recording {time}",
        ko: "녹음 중 {time}",
    },
    Message {
        id: "chat.composer.dictation_cancel",
        source: "Cancel dictation",
        ko: "받아쓰기 취소",
    },
    Message {
        id: "chat.composer.dictation_stop",
        source: "Stop recording",
        ko: "녹음 중지",
    },
    Message {
        id: "chat.composer.draft",
        source: "Draft · Enter queues",
        ko: "초안 · Enter로 대기열에 추가",
    },
    Message {
        id: "chat.composer.draft_not_saved",
        source: "This draft couldn't be saved yet. Lumen keeps trying.",
        ko: "이 초안을 아직 저장하지 못했습니다. 계속 시도합니다.",
    },
    Message {
        id: "chat.composer.effort",
        source: "Reasoning effort: {effort}",
        ko: "추론 강도: {effort}",
    },
    Message {
        id: "chat.composer.exit_goal",
        source: "Exit goal mode",
        ko: "목표 모드 종료",
    },
    Message {
        id: "chat.composer.exit_plan",
        source: "Exit plan mode",
        ko: "계획 모드 종료",
    },
    Message {
        id: "chat.composer.goal",
        source: "Goal",
        ko: "목표",
    },
    Message {
        id: "chat.composer.image_aria",
        source: "Image {name} ({size})",
        ko: "이미지 {name} ({size})",
    },
    Message {
        id: "chat.composer.image_kb",
        source: "{size} KB",
        ko: "{size} KB",
    },
    Message {
        id: "chat.composer.image_mb",
        source: "{size} MB",
        ko: "{size} MB",
    },
    Message {
        id: "chat.composer.mode",
        source: "Harness mode: {mode}",
        ko: "하네스 모드: {mode}",
    },
    Message {
        id: "chat.composer.model",
        source: "Model: {model}",
        ko: "모델: {model}",
    },
    Message {
        id: "chat.composer.open_image",
        source: "Preview {name}",
        ko: "{name} 미리보기",
    },
    Message {
        id: "chat.composer.placeholder",
        source: "Ask anything, @ to mention files, / for commands",
        ko: "무엇이든 물어보세요. @로 파일 언급, /로 명령 실행",
    },
    Message {
        id: "chat.composer.plan",
        source: "Plan",
        ko: "계획",
    },
    Message {
        id: "chat.composer.queue",
        source: "Queue message",
        ko: "메시지 대기열에 추가",
    },
    Message {
        id: "chat.composer.queue_hint",
        source: "Enter queues · ⌘Enter steers",
        ko: "Enter 대기열 · ⌘Enter 즉시 전송",
    },
    Message {
        id: "chat.composer.queued_n",
        source: "{queued} queued · {preview}",
        ko: "{queued}개 대기 중 · {preview}",
    },
    Message {
        id: "chat.composer.queued_one",
        source: "1 queued · {preview}",
        ko: "1개 대기 중 · {preview}",
    },
    Message {
        id: "chat.composer.remove_image",
        source: "Remove image {name}",
        ko: "이미지 {name} 삭제",
    },
    Message {
        id: "chat.composer.send",
        source: "Send",
        ko: "보내기",
    },
    Message {
        id: "chat.composer.stop_agent",
        source: "Stop the agent",
        ko: "에이전트 중지",
    },
    Message {
        id: "chat.composer.transcribing",
        source: "Transcribing {time}",
        ko: "전사 중 {time}",
    },
    Message {
        id: "chat.confirm_restore",
        source: "Confirm restore",
        ko: "복원 확인",
    },
    Message {
        id: "chat.copy_message",
        source: "Copy message",
        ko: "메시지 복사",
    },
    Message {
        id: "chat.edit_resend",
        source: "Edit and resend",
        ko: "편집 후 다시 보내기",
    },
    Message {
        id: "chat.empty.heading",
        source: "Start a chat with Lumen",
        ko: "Lumen과 채팅 시작",
    },
    Message {
        id: "chat.empty.hint",
        source: "Ask Lumen to inspect code, explain output, or make a change.",
        ko: "Lumen에게 코드를 살펴보거나 출력을 설명하거나 변경을 요청하세요.",
    },
    Message {
        id: "chat.find_close",
        source: "Close find",
        ko: "찾기 닫기",
    },
    Message {
        id: "chat.find_in",
        source: "Find in chat",
        ko: "채팅에서 찾기",
    },
    Message {
        id: "chat.find_next",
        source: "Next match",
        ko: "다음 일치 항목",
    },
    Message {
        id: "chat.find_prev",
        source: "Previous match",
        ko: "이전 일치 항목",
    },
    Message {
        id: "chat.find_title",
        source: "Chat find",
        ko: "채팅 찾기",
    },
    Message {
        id: "chat.fork",
        source: "Fork from this response",
        ko: "이 응답에서 포크",
    },
    Message {
        id: "chat.inline.open_file",
        source: "Open file {path}",
        ko: "파일 열기 {path}",
    },
    Message {
        id: "chat.inline.open_link",
        source: "Open link {target}",
        ko: "링크 열기 {target}",
    },
    Message {
        id: "chat.jump_latest",
        source: "Jump to latest",
        ko: "최신으로 이동",
    },
    Message {
        id: "chat.jump_latest_unread",
        source: "Jump to latest ({n} unread)",
        ko: "최신으로 이동 ({n}개 읽지 않음)",
    },
    Message {
        id: "chat.lightbox.close",
        source: "Close image",
        ko: "이미지 닫기",
    },
    Message {
        id: "chat.lightbox.next",
        source: "Next image",
        ko: "다음 이미지",
    },
    Message {
        id: "chat.lightbox.position",
        source: "{n} of {total}",
        ko: "{n}/{total}",
    },
    Message {
        id: "chat.lightbox.prev",
        source: "Previous image",
        ko: "이전 이미지",
    },
    Message {
        id: "chat.lightbox.title",
        source: "Image preview",
        ko: "이미지 미리보기",
    },
    Message {
        id: "chat.lightbox.unreadable",
        source: "This image can no longer be read.",
        ko: "이미지를 더 이상 읽을 수 없습니다.",
    },
    Message {
        id: "chat.mention.aria",
        source: "File suggestions, {n} matches. Use Up and Down to select, Tab or Enter to insert, Escape to dismiss.",
        ko: "파일 제안 {n}개. 위/아래 키로 선택하고 Tab 또는 Enter로 삽입, Esc로 닫습니다.",
    },
    Message {
        id: "chat.mention.loading",
        source: "Indexing workspace files…",
        ko: "워크스페이스 파일 색인 중…",
    },
    Message {
        id: "chat.queue.count",
        source: "{n} queued",
        ko: "{n}개 대기 중",
    },
    Message {
        id: "chat.queue.down",
        source: "Move down",
        ko: "아래로 이동",
    },
    Message {
        id: "chat.queue.edit",
        source: "Edit queued message",
        ko: "대기 중인 메시지 편집",
    },
    Message {
        id: "chat.queue.fold",
        source: "Show or hide queued messages",
        ko: "대기 중인 메시지 접기/펼치기",
    },
    Message {
        id: "chat.queue.header",
        source: "Queued · {n}",
        ko: "대기 중 · {n}",
    },
    Message {
        id: "chat.queue.list",
        source: "Queued messages",
        ko: "대기 중인 메시지",
    },
    Message {
        id: "chat.queue.more",
        source: "+{n} more",
        ko: "+{n}개 더",
    },
    Message {
        id: "chat.queue.more_lines",
        source: "+{n} lines",
        ko: "+{n}줄",
    },
    Message {
        id: "chat.queue.remove",
        source: "Remove from queue",
        ko: "대기열에서 삭제",
    },
    Message {
        id: "chat.queue.row_aria",
        source: "Queued message {n} of {total}: {text}",
        ko: "대기 중인 메시지 {n}/{total}: {text}",
    },
    Message {
        id: "chat.queue.send_now",
        source: "Send now (stops the current reply)",
        ko: "지금 보내기 (현재 응답 중단)",
    },
    Message {
        id: "chat.queue.steer",
        source: "Steer",
        ko: "바로 보내기",
    },
    Message {
        id: "chat.queue.title",
        source: "Queued",
        ko: "대기 중",
    },
    Message {
        id: "chat.queue.up",
        source: "Move up",
        ko: "위로 이동",
    },
    Message {
        id: "chat.reasoning",
        source: "Reasoning",
        ko: "추론 중",
    },
    Message {
        id: "chat.reply",
        source: "Reply",
        ko: "답장",
    },
    Message {
        id: "chat.restore_confirm",
        source: "Restore these files to this turn?",
        ko: "이 파일들을 이 턴으로 복원할까요?",
    },
    Message {
        id: "chat.restore_files",
        source: "Restore files",
        ko: "파일 복원",
    },
    Message {
        id: "chat.retry",
        source: "Retry",
        ko: "다시 시도",
    },
    Message {
        id: "chat.retry_failed",
        source: "Retry the failed turn",
        ko: "실패한 턴 다시 시도",
    },
    Message {
        id: "chat.retry_response",
        source: "Retry from this response",
        ko: "이 응답부터 다시 시도",
    },
    Message {
        id: "chat.rewind_here",
        source: "Rewind to here",
        ko: "여기로 되돌리기",
    },
    Message {
        id: "chat.scroll_to_top",
        source: "Scroll this message to top",
        ko: "이 메시지를 맨 위로 스크롤",
    },
    Message {
        id: "chat.thought",
        source: "Thought",
        ko: "생각",
    },
    Message {
        id: "chat.thought_for",
        source: "Thought for {duration}",
        ko: "{duration} 동안 생각함",
    },
    Message {
        id: "chat.tool.card_aria",
        source: "Tool output, {status}",
        ko: "도구 출력, {status}",
    },
    Message {
        id: "chat.tool.copy_command",
        source: "Copy command",
        ko: "명령 복사",
    },
    Message {
        id: "chat.tool.copy_output",
        source: "Copy output",
        ko: "출력 복사",
    },
    Message {
        id: "chat.tool.earlier",
        source: "{n} earlier lines",
        ko: "이전 {n}줄",
    },
    Message {
        id: "chat.tool.exit_code",
        source: "Exit {code}",
        ko: "종료 {code}",
    },
    Message {
        id: "chat.tool.exit_ok",
        source: "Exit 0",
        ko: "종료 0",
    },
    Message {
        id: "chat.tool.more",
        source: "{n} more lines",
        ko: "{n}줄 더 있음",
    },
    Message {
        id: "chat.tool.output",
        source: "Output",
        ko: "출력",
    },
    Message {
        id: "chat.tools.agent.past",
        source: "{n, plural, one {Ran # agent} other {Ran # agents}}",
        ko: "{n, plural, one {에이전트 #개 실행함} other {에이전트 #개 실행함}}",
    },
    Message {
        id: "chat.tools.agent.present",
        source: "{n, plural, one {Running # agent} other {Running # agents}}",
        ko: "{n, plural, one {에이전트 #개 실행 중} other {에이전트 #개 실행 중}}",
    },
    Message {
        id: "chat.tools.command.past",
        source: "{n, plural, one {Ran # command} other {Ran # commands}}",
        ko: "{n, plural, one {명령 #개 실행함} other {명령 #개 실행함}}",
    },
    Message {
        id: "chat.tools.command.present",
        source: "{n, plural, one {Running # command} other {Running # commands}}",
        ko: "{n, plural, one {명령 #개 실행 중} other {명령 #개 실행 중}}",
    },
    Message {
        id: "chat.tools.connector.and",
        source: "{first} and {second}",
        ko: "{first} 및 {second}",
    },
    Message {
        id: "chat.tools.connector.and_list",
        source: "{leading}, and {last}",
        ko: "{leading}, {last}",
    },
    Message {
        id: "chat.tools.edit.past",
        source: "{n, plural, one {Edited # file} other {Edited # files}}",
        ko: "{n, plural, one {파일 #개 편집함} other {파일 #개 편집함}}",
    },
    Message {
        id: "chat.tools.edit.present",
        source: "{n, plural, one {Editing # file} other {Editing # files}}",
        ko: "{n, plural, one {파일 #개 편집 중} other {파일 #개 편집 중}}",
    },
    Message {
        id: "chat.tools.list.past",
        source: "{n, plural, one {Listed # directory} other {Listed # directories}}",
        ko: "{n, plural, one {디렉터리 #개 나열함} other {디렉터리 #개 나열함}}",
    },
    Message {
        id: "chat.tools.list.present",
        source: "{n, plural, one {Listing # directory} other {Listing # directories}}",
        ko: "{n, plural, one {디렉터리 #개 나열 중} other {디렉터리 #개 나열 중}}",
    },
    Message {
        id: "chat.tools.mcp.past",
        source: "{n, plural, one {Used # integration} other {Used # integrations}}",
        ko: "{n, plural, one {통합 #개 사용함} other {통합 #개 사용함}}",
    },
    Message {
        id: "chat.tools.mcp.present",
        source: "{n, plural, one {Using # integration} other {Using # integrations}}",
        ko: "{n, plural, one {통합 #개 사용 중} other {통합 #개 사용 중}}",
    },
    Message {
        id: "chat.tools.other.past",
        source: "{n, plural, one {Used # tool} other {Used # tools}}",
        ko: "{n, plural, one {도구 #개 사용함} other {도구 #개 사용함}}",
    },
    Message {
        id: "chat.tools.other.present",
        source: "{n, plural, one {Using # tool} other {Using # tools}}",
        ko: "{n, plural, one {도구 #개 사용 중} other {도구 #개 사용 중}}",
    },
    Message {
        id: "chat.tools.read.past",
        source: "{n, plural, one {Read # file} other {Read # files}}",
        ko: "{n, plural, one {파일 #개 읽음} other {파일 #개 읽음}}",
    },
    Message {
        id: "chat.tools.read.present",
        source: "{n, plural, one {Reading # file} other {Reading # files}}",
        ko: "{n, plural, one {파일 #개 읽는 중} other {파일 #개 읽는 중}}",
    },
    Message {
        id: "chat.tools.search.past",
        source: "{n, plural, one {Searched # time} other {Searched # times}}",
        ko: "{n, plural, one {#번 검색함} other {#번 검색함}}",
    },
    Message {
        id: "chat.tools.search.present",
        source: "{n, plural, one {Searching # time} other {Searching # times}}",
        ko: "{n, plural, one {#번 검색 중} other {#번 검색 중}}",
    },
    Message {
        id: "chat.tools.todo.many.past",
        source: "Updated the plan {n} times",
        ko: "계획을 {n}번 업데이트함",
    },
    Message {
        id: "chat.tools.todo.many.present",
        source: "Updating the plan {n} times",
        ko: "계획을 {n}번 업데이트하는 중",
    },
    Message {
        id: "chat.tools.todo.one.past",
        source: "Updated the plan",
        ko: "계획을 업데이트함",
    },
    Message {
        id: "chat.tools.todo.one.present",
        source: "Updating the plan",
        ko: "계획을 업데이트하는 중",
    },
    Message {
        id: "chat.tools.verb.command.completed",
        source: "Ran",
        ko: "실행함",
    },
    Message {
        id: "chat.tools.verb.command.failed",
        source: "Ran",
        ko: "실행함",
    },
    Message {
        id: "chat.tools.verb.command.running",
        source: "Running",
        ko: "실행 중",
    },
    Message {
        id: "chat.tools.verb.edit.completed",
        source: "Edited",
        ko: "편집함",
    },
    Message {
        id: "chat.tools.verb.edit.failed",
        source: "Tried to edit",
        ko: "편집 시도",
    },
    Message {
        id: "chat.tools.verb.edit.running",
        source: "Editing",
        ko: "편집 중",
    },
    Message {
        id: "chat.tools.verb.fetch.completed",
        source: "Fetched",
        ko: "가져옴",
    },
    Message {
        id: "chat.tools.verb.fetch.failed",
        source: "Tried to fetch",
        ko: "가져오기 시도",
    },
    Message {
        id: "chat.tools.verb.fetch.running",
        source: "Fetching",
        ko: "가져오는 중",
    },
    Message {
        id: "chat.tools.verb.list.completed",
        source: "Listed",
        ko: "나열함",
    },
    Message {
        id: "chat.tools.verb.list.failed",
        source: "Tried to list",
        ko: "나열 시도",
    },
    Message {
        id: "chat.tools.verb.list.running",
        source: "Listing",
        ko: "나열 중",
    },
    Message {
        id: "chat.tools.verb.read.completed",
        source: "Read",
        ko: "읽음",
    },
    Message {
        id: "chat.tools.verb.read.failed",
        source: "Tried to read",
        ko: "읽기 시도",
    },
    Message {
        id: "chat.tools.verb.read.running",
        source: "Reading",
        ko: "읽는 중",
    },
    Message {
        id: "chat.tools.verb.search.completed",
        source: "Searched",
        ko: "검색함",
    },
    Message {
        id: "chat.tools.verb.search.failed",
        source: "Tried to search",
        ko: "검색 시도",
    },
    Message {
        id: "chat.tools.verb.search.running",
        source: "Searching",
        ko: "검색 중",
    },
    Message {
        id: "chat.tools.verb.subagent.completed",
        source: "Subagent",
        ko: "서브에이전트",
    },
    Message {
        id: "chat.tools.verb.subagent.failed",
        source: "Subagent",
        ko: "서브에이전트",
    },
    Message {
        id: "chat.tools.verb.subagent.running",
        source: "Subagent",
        ko: "서브에이전트",
    },
    Message {
        id: "chat.tools.verb.web.completed",
        source: "Searched the web",
        ko: "웹 검색함",
    },
    Message {
        id: "chat.tools.verb.web.failed",
        source: "Tried to search the web",
        ko: "웹 검색 시도",
    },
    Message {
        id: "chat.tools.verb.web.running",
        source: "Searching the web",
        ko: "웹 검색 중",
    },
    Message {
        id: "chat.tools.web.past",
        source: "{n, plural, one {Searched the web # time} other {Searched the web # times}}",
        ko: "{n, plural, one {웹 #번 검색함} other {웹 #번 검색함}}",
    },
    Message {
        id: "chat.tools.web.present",
        source: "{n, plural, one {Searching the web # time} other {Searching the web # times}}",
        ko: "{n, plural, one {웹 #번 검색 중} other {웹 #번 검색 중}}",
    },
    Message {
        id: "chat.transcript",
        source: "Chat transcript",
        ko: "채팅 기록",
    },
    Message {
        id: "chat.turn_diff.changed_files",
        source: "{files, plural, one {# changed file} other {# changed files}}",
        ko: "변경된 파일 {files}개",
    },
    Message {
        id: "chat.turn_diff.created",
        source: "Created",
        ko: "생성함",
    },
    Message {
        id: "chat.turn_diff.deleted",
        source: "Deleted",
        ko: "삭제됨",
    },
    Message {
        id: "chat.turn_diff.deleted_verb",
        source: "Deleted",
        ko: "삭제함",
    },
    Message {
        id: "chat.turn_diff.edited",
        source: "Edited",
        ko: "수정함",
    },
    Message {
        id: "chat.turn_diff.more_lines",
        source: "… {n, plural, one {1 more line} other {# more lines}}",
        ko: "… {n}줄 더",
    },
    Message {
        id: "chat.turn_diff.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "chat.turn_diff.review",
        source: "Review",
        ko: "검토",
    },
    Message {
        id: "chat.turn_diff.show_diff",
        source: "Show diff: {path}",
        ko: "변경 내용 보기: {path}",
    },
    Message {
        id: "chat.turn_diff.show_more",
        source: "Show {n} more",
        ko: "{n}개 더 보기",
    },
    Message {
        id: "chat.turn_diff.unavailable",
        source: "No text diff is stored for this file.",
        ko: "이 파일의 텍스트 변경 내용이 저장되어 있지 않습니다.",
    },
    Message {
        id: "chat.usage_limit.auto_off",
        source: "Don't continue automatically",
        ko: "자동으로 계속하지 않음",
    },
    Message {
        id: "chat.usage_limit.auto_on",
        source: "Continue automatically when the limit lifts",
        ko: "한도가 풀리면 자동으로 계속",
    },
    Message {
        id: "chat.usage_limit.back_at",
        source: "Back at {time}",
        ko: "{time}에 복귀",
    },
    Message {
        id: "chat.usage_limit.back_on",
        source: "Back on {date} at {time}",
        ko: "{date} {time}에 복귀",
    },
    Message {
        id: "chat.usage_limit.banner",
        source: "{title}. {status}",
        ko: "{title}. {status}",
    },
    Message {
        id: "chat.usage_limit.continue",
        source: "Continue",
        ko: "계속",
    },
    Message {
        id: "chat.usage_limit.continue_prompt",
        source: "Continue",
        ko: "계속",
    },
    Message {
        id: "chat.usage_limit.copy_error",
        source: "Copy error",
        ko: "오류 복사",
    },
    Message {
        id: "chat.usage_limit.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "chat.usage_limit.more",
        source: "More",
        ko: "더 보기",
    },
    Message {
        id: "chat.usage_limit.ready",
        source: "Ready to continue",
        ko: "계속할 수 있습니다",
    },
    Message {
        id: "chat.usage_limit.title_rate",
        source: "{agent} rate limit hit",
        ko: "{agent} 요청 한도 도달",
    },
    Message {
        id: "chat.usage_limit.title_usage",
        source: "{agent} limit hit",
        ko: "{agent} 사용 한도 도달",
    },
    Message {
        id: "chat.usage_limit.used",
        source: "{percent}% of the window used",
        ko: "한도의 {percent}% 사용",
    },
    Message {
        id: "chat.user_message",
        source: "User message",
        ko: "사용자 메시지",
    },
    Message {
        id: "chat.worker.aria",
        source: "Subagent {title}",
        ko: "서브에이전트 {title}",
    },
    Message {
        id: "chat.worker.close",
        source: "Close subagent details",
        ko: "서브에이전트 세부 정보 닫기",
    },
    Message {
        id: "chat.worker.dismiss",
        source: "Dismiss subagent details",
        ko: "서브에이전트 세부 정보 닫기",
    },
    Message {
        id: "chat.worker.meta",
        source: "{state} · {duration} · {tokens} tok",
        ko: "{state} · {duration} · {tokens} 토큰",
    },
    Message {
        id: "chat.worker.meta_no_state",
        source: "{duration} · {tokens} tok",
        ko: "{duration} · {tokens} 토큰",
    },
    Message {
        id: "chat.worker.state.completed",
        source: "Completed",
        ko: "완료",
    },
    Message {
        id: "chat.worker.state.failed",
        source: "Failed",
        ko: "실패",
    },
    Message {
        id: "chat.worker.state.stopped",
        source: "Stopped",
        ko: "중지됨",
    },
    Message {
        id: "chat.worker.state.working",
        source: "Working",
        ko: "작업 중",
    },
    Message {
        id: "chat.worker.stop",
        source: "Stop",
        ko: "중지",
    },
    Message {
        id: "chat.worker.stop_subagent",
        source: "Stop subagent",
        ko: "서브에이전트 중지",
    },
    Message {
        id: "chat.working",
        source: "Working…",
        ko: "작업 중…",
    },
    Message {
        id: "cleanup.and_more",
        source: "and {n} more",
        ko: "외 {n}개",
    },
    Message {
        id: "cleanup.back",
        source: "Back",
        ko: "뒤로",
    },
    Message {
        id: "cleanup.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "cleanup.description",
        source: "Remove worktrees you no longer need. Each row shows what git knows about it.",
        ko: "더 이상 필요 없는 워크트리를 삭제합니다. 각 행은 git이 아는 정보를 보여줍니다.",
    },
    Message {
        id: "cleanup.discarding",
        source: "{n, plural, one {# has uncommitted changes that will be lost} other {# have uncommitted changes that will be lost}}",
        ko: "{n}개에 커밋되지 않은 변경 사항이 있어 사라집니다",
    },
    Message {
        id: "cleanup.done_desc",
        source: "Here is what happened.",
        ko: "결과입니다.",
    },
    Message {
        id: "cleanup.done_title",
        source: "Cleanup finished",
        ko: "정리 완료",
    },
    Message {
        id: "cleanup.filter.all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "cleanup.filter.changed",
        source: "Has changes",
        ko: "변경 있음",
    },
    Message {
        id: "cleanup.filter.clean",
        source: "No changes",
        ko: "변경 없음",
    },
    Message {
        id: "cleanup.filter.idle",
        source: "Idle",
        ko: "오래됨",
    },
    Message {
        id: "cleanup.filter.idle_days",
        source: "Idle {n}d+",
        ko: "{n}일 이상 유휴",
    },
    Message {
        id: "cleanup.filter.merged",
        source: "Merged",
        ko: "병합됨",
    },
    Message {
        id: "cleanup.looking",
        source: "Looking for removable workspaces…",
        ko: "삭제 가능한 워크스페이스를 찾는 중…",
    },
    Message {
        id: "cleanup.n_shown",
        source: "{n} shown",
        ko: "{n}개 표시",
    },
    Message {
        id: "cleanup.newest_first",
        source: "Newest first",
        ko: "최신순",
    },
    Message {
        id: "cleanup.none",
        source: "No other workspaces to clean up",
        ko: "정리할 다른 워크스페이스가 없습니다",
    },
    Message {
        id: "cleanup.oldest_first",
        source: "Oldest first",
        ko: "오래된 순",
    },
    Message {
        id: "cleanup.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "cleanup.removable_list",
        source: "Removable workspaces",
        ko: "삭제 가능한 워크스페이스",
    },
    Message {
        id: "cleanup.remove",
        source: "Remove",
        ko: "삭제",
    },
    Message {
        id: "cleanup.remove_confirm_desc",
        source: "The folders are deleted from disk. This cannot be undone.",
        ko: "폴더가 디스크에서 삭제됩니다. 되돌릴 수 없습니다.",
    },
    Message {
        id: "cleanup.remove_confirm_title",
        source: "{n, plural, one {Remove # workspace?} other {Remove # workspaces?}}",
        ko: "워크스페이스 {n}개를 삭제할까요?",
    },
    Message {
        id: "cleanup.remove_n",
        source: "Remove {n}",
        ko: "삭제 {n}",
    },
    Message {
        id: "cleanup.removing_desc",
        source: "Git is removing the selected worktrees.",
        ko: "선택한 워크트리를 git이 삭제합니다.",
    },
    Message {
        id: "cleanup.removing_title",
        source: "Removing workspaces",
        ko: "워크스페이스 삭제 중",
    },
    Message {
        id: "cleanup.safe_summary",
        source: "{safe} safe to remove · Space to select, A selects them",
        ko: "삭제 가능 {safe}개 · Space로 선택, A는 가능한 항목 모두 선택",
    },
    Message {
        id: "cleanup.scanned_ago",
        source: "Scanned {n}s ago",
        ko: "{n}초 전에 검사함",
    },
    Message {
        id: "cleanup.scanning",
        source: "Scanning worktrees…",
        ko: "워크트리 찾는 중…",
    },
    Message {
        id: "cleanup.scanning_short",
        source: "Scanning…",
        ko: "검사 중…",
    },
    Message {
        id: "cleanup.search",
        source: "Search workspaces",
        ko: "워크스페이스 검색",
    },
    Message {
        id: "cleanup.select_all",
        source: "Select all",
        ko: "모두 선택",
    },
    Message {
        id: "cleanup.select_safe",
        source: "Select safe",
        ko: "가능한 항목 선택",
    },
    Message {
        id: "cleanup.selected_summary",
        source: "{selected} selected · {safe} safe to remove",
        ko: "{selected}개 선택됨 · 삭제 가능 {safe}개",
    },
    Message {
        id: "cleanup.title",
        source: "Clean up workspaces",
        ko: "워크스페이스 정리",
    },
    Message {
        id: "cleanup.workspaces_to_remove",
        source: "Workspaces to remove",
        ko: "삭제할 워크스페이스",
    },
    Message {
        id: "common.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "common.close_dialog",
        source: "Close dialog",
        ko: "대화상자 닫기",
    },
    Message {
        id: "context.kind.estimated",
        source: "estimated",
        ko: "추정",
    },
    Message {
        id: "context.kind.exact",
        source: "exact",
        ko: "정확",
    },
    Message {
        id: "context_menu.dismiss",
        source: "Dismiss menu",
        ko: "메뉴 닫기",
    },
    Message {
        id: "context_menu.menu",
        source: "Menu",
        ko: "메뉴",
    },
    Message {
        id: "context_menu.submenu",
        source: "{title} submenu",
        ko: "{title} 하위 메뉴",
    },
    Message {
        id: "crash.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "crash.location",
        source: "Location",
        ko: "위치",
    },
    Message {
        id: "crash.message",
        source: "Message",
        ko: "메시지",
    },
    Message {
        id: "crash.no_message",
        source: "No error message",
        ko: "오류 메시지 없음",
    },
    Message {
        id: "crash.open_folder",
        source: "Open folder",
        ko: "폴더 열기",
    },
    Message {
        id: "crash.subtitle",
        source: "A local crash record was saved. Nothing was sent over the network.",
        ko: "로컬 충돌 기록을 데이터 폴더에 저장했습니다. 네트워크로 전송된 내용은 없습니다.",
    },
    Message {
        id: "crash.title",
        source: "Lumen closed unexpectedly",
        ko: "Lumen이 예기치 않게 종료되었습니다",
    },
    Message {
        id: "crash.unknown_location",
        source: "Unknown location",
        ko: "위치 정보 없음",
    },
    Message {
        id: "crash.version",
        source: "Version",
        ko: "버전",
    },
    Message {
        id: "dashboard.activity_moved",
        source: "{activity} · {moved}",
        ko: "{activity} · {moved}",
    },
    Message {
        id: "dashboard.card_aria",
        source: "{name}, {status}",
        ko: "{name}, {status}",
    },
    Message {
        id: "dashboard.empty_detail",
        source: "Open a workspace to see its agents grouped by state.",
        ko: "작업 공간을 열면 에이전트가 상태별로 묶여 표시됩니다.",
    },
    Message {
        id: "dashboard.empty_title",
        source: "No workspaces to show",
        ko: "표시할 작업 공간이 없습니다",
    },
    Message {
        id: "dashboard.lane.done",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "dashboard.lane.idle",
        source: "Idle",
        ko: "대기",
    },
    Message {
        id: "dashboard.lane.needs_you",
        source: "Needs you",
        ko: "확인 필요",
    },
    Message {
        id: "dashboard.lane.working",
        source: "Working",
        ko: "작업 중",
    },
    Message {
        id: "dashboard.lane_aria",
        source: "{lane}, {n} cards",
        ko: "{lane}, 카드 {n}개",
    },
    Message {
        id: "dashboard.lane_empty",
        source: "Nothing here",
        ko: "비어 있음",
    },
    Message {
        id: "dashboard.move_left_aria",
        source: "Move {name} to the previous bucket",
        ko: "{name, josa, 을, 를} 이전 버킷으로 이동",
    },
    Message {
        id: "dashboard.move_right_aria",
        source: "Move {name} to the next bucket",
        ko: "{name, josa, 을, 를} 다음 버킷으로 이동",
    },
    Message {
        id: "dashboard.moved",
        source: "Moved",
        ko: "이동됨",
    },
    Message {
        id: "dashboard.open_aria",
        source: "Open {name}",
        ko: "{name} 열기",
    },
    Message {
        id: "dashboard.reset",
        source: "Reset",
        ko: "초기화",
    },
    Message {
        id: "dashboard.reset_aria",
        source: "Reset the bucket for {name}",
        ko: "{name}의 버킷 초기화",
    },
    Message {
        id: "dashboard.state.archived",
        source: "Archived",
        ko: "보관됨",
    },
    Message {
        id: "dashboard.state.sleeping",
        source: "Sleeping",
        ko: "절전",
    },
    Message {
        id: "dashboard.summary",
        source: "{total} workspaces · {needs} need you · {working} working",
        ko: "작업 공간 {total}개 · 확인 필요 {needs}개 · 작업 중 {working}개",
    },
    Message {
        id: "dashboard.title",
        source: "Dashboard",
        ko: "대시보드",
    },
    Message {
        id: "feature.step.agents.lede",
        source: "Run several agents in parallel and keep track of each worker from the inbox, rail and toasts.",
        ko: "여러 에이전트를 병렬로 실행하고 받은편지함, 레일, 토스트에서 각 워커를 추적합니다.",
    },
    Message {
        id: "feature.step.agents.point1",
        source: "Launch an installed CLI agent from the agent picker.",
        ko: "에이전트 선택기에서 설치된 CLI 에이전트를 실행합니다.",
    },
    Message {
        id: "feature.step.agents.point2",
        source: "Approve tool calls in place or from the approval toast.",
        ko: "도구 호출을 대화 안이나 승인 토스트에서 승인합니다.",
    },
    Message {
        id: "feature.step.agents.point3",
        source: "Review checkpoints and restore files when a turn goes wrong.",
        ko: "체크포인트를 검토하고 턴이 잘못됐을 때 파일을 복원합니다.",
    },
    Message {
        id: "feature.step.agents.title",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "feature.step.review.lede",
        source: "Read diffs, stage hunks and leave notes before you commit or open a pull request.",
        ko: "커밋하거나 풀 리퀘스트를 열기 전에 diff를 읽고 변경 구간을 스테이징하며 노트를 남깁니다.",
    },
    Message {
        id: "feature.step.review.point1",
        source: "Stage, unstage and discard with a confirmation before anything is removed.",
        ko: "스테이징, 스테이징 해제, 버리기는 무엇이든 제거하기 전에 확인을 거칩니다.",
    },
    Message {
        id: "feature.step.review.point2",
        source: "Switch between split and inline diff layouts.",
        ko: "분할 diff와 인라인 diff 레이아웃을 전환합니다.",
    },
    Message {
        id: "feature.step.review.point3",
        source: "Ask the agent to draft the commit message.",
        ko: "에이전트에게 커밋 메시지 초안을 요청합니다.",
    },
    Message {
        id: "feature.step.review.title",
        source: "Review",
        ko: "리뷰",
    },
    Message {
        id: "feature.step.tasks.lede",
        source: "Follow pull and merge requests, task lists and check results without leaving the window.",
        ko: "창을 떠나지 않고 풀 리퀘스트와 병합 요청, 작업 목록, 검사 결과를 확인합니다.",
    },
    Message {
        id: "feature.step.tasks.point1",
        source: "Open the Tasks page from the sidebar or the command palette.",
        ko: "사이드바 또는 명령 팔레트에서 작업 페이지를 엽니다.",
    },
    Message {
        id: "feature.step.tasks.point2",
        source: "Review changed files and checks beside the conversation.",
        ko: "대화 옆에서 변경 파일과 검사를 검토합니다.",
    },
    Message {
        id: "feature.step.tasks.point3",
        source: "Jump to a request or issue from the palettes with the filter chips.",
        ko: "필터 칩으로 팔레트에서 요청이나 이슈로 이동합니다.",
    },
    Message {
        id: "feature.step.tasks.title",
        source: "Tasks and checks",
        ko: "작업 및 검사",
    },
    Message {
        id: "feature.step.workbench.lede",
        source: "Split panes for terminals, editors and the browser, and keep every tab one chord away.",
        ko: "터미널, 편집기, 브라우저를 분할하고 모든 탭을 단축키로 오갑니다.",
    },
    Message {
        id: "feature.step.workbench.point1",
        source: "Open the editor with live diagnostics and go-to-symbol.",
        ko: "실시간 진단과 기호 이동이 있는 편집기를 엽니다.",
    },
    Message {
        id: "feature.step.workbench.point2",
        source: "Search the whole workspace and replace across files.",
        ko: "전체 워크스페이스를 검색하고 여러 파일에서 바꿉니다.",
    },
    Message {
        id: "feature.step.workbench.point3",
        source: "Keep listening ports and quick commands in the header.",
        ko: "수신 포트와 빠른 명령을 헤더에 유지합니다.",
    },
    Message {
        id: "feature.step.workbench.title",
        source: "Workbench",
        ko: "워크벤치",
    },
    Message {
        id: "feature.step.workspaces.lede",
        source: "Keep each task in its own folder and branch, with its agent sessions, editor tabs and terminal side by side.",
        ko: "각 워크스페이스를 자체 폴더와 브랜치에 두고 에이전트 세션, 편집기 탭, 터미널을 나란히 사용합니다.",
    },
    Message {
        id: "feature.step.workspaces.point1",
        source: "Switch workspaces from the sidebar or jump straight to one with the jump palette.",
        ko: "사이드바에서 워크스페이스를 전환하거나 점프 팔레트로 바로 이동합니다.",
    },
    Message {
        id: "feature.step.workspaces.point2",
        source: "Sleep, archive or remove workspaces without touching your files.",
        ko: "파일을 건드리지 않고 워크스페이스를 절전, 보관 또는 제거합니다.",
    },
    Message {
        id: "feature.step.workspaces.point3",
        source: "Rename the display title and keep the branch name unchanged.",
        ko: "표시 이름을 바꾸면서 브랜치 이름은 그대로 둡니다.",
    },
    Message {
        id: "feature.step.workspaces.title",
        source: "Workspaces",
        ko: "워크스페이스",
    },
    Message {
        id: "forge.check.cancelled",
        source: "Cancelled",
        ko: "취소됨",
    },
    Message {
        id: "forge.check.failed",
        source: "Failed",
        ko: "실패",
    },
    Message {
        id: "forge.check.passed",
        source: "Passed",
        ko: "통과",
    },
    Message {
        id: "forge.check.queued",
        source: "Queued",
        ko: "대기 중",
    },
    Message {
        id: "forge.check.running",
        source: "Running",
        ko: "실행 중",
    },
    Message {
        id: "forge.check.skipped",
        source: "Skipped",
        ko: "건너뜀",
    },
    Message {
        id: "forge.checks.checks",
        source: "Checks",
        ko: "검사",
    },
    Message {
        id: "forge.checks.close",
        source: "Close checks",
        ko: "검사 닫기",
    },
    Message {
        id: "forge.checks.item_aria",
        source: "{name}: {status} {conclusion}",
        ko: "{name}: {status} {conclusion}",
    },
    Message {
        id: "forge.checks.loading",
        source: "Loading checks…",
        ko: "검사 불러오는 중…",
    },
    Message {
        id: "forge.checks.none",
        source: "No checks reported.",
        ko: "보고된 검사가 없습니다.",
    },
    Message {
        id: "forge.checks.refresh",
        source: "Refresh checks",
        ko: "검사 새로고침",
    },
    Message {
        id: "forge.checks.title",
        source: "Checks · {selector}",
        ko: "검사 · {selector}",
    },
    Message {
        id: "forge.checks.unavailable",
        source: "Checks unavailable",
        ko: "검사를 사용할 수 없음",
    },
    Message {
        id: "forge.comment_meta",
        source: "{author} · {created_at}",
        ko: "{author} · {created_at}",
    },
    Message {
        id: "forge.comment_unknown",
        source: "unknown",
        ko: "알 수 없음",
    },
    Message {
        id: "forge.loading",
        source: "Loading…",
        ko: "불러오는 중…",
    },
    Message {
        id: "forge.pr.able_to_merge",
        source: "Able to merge",
        ko: "병합 가능",
    },
    Message {
        id: "forge.pr.auto_merge.armed",
        source: "Auto-merge on ({method})",
        ko: "자동 병합 켜짐 ({method})",
    },
    Message {
        id: "forge.pr.auto_merge.enable",
        source: "Auto-merge",
        ko: "자동 병합",
    },
    Message {
        id: "forge.pr.auto_merge.tip_armed",
        source: "Turn auto-merge off",
        ko: "자동 병합 끄기",
    },
    Message {
        id: "forge.pr.auto_merge.tip_behind",
        source: "Update the branch with its base first",
        ko: "먼저 브랜치를 기준 브랜치로 갱신하세요",
    },
    Message {
        id: "forge.pr.auto_merge.tip_checks_failing",
        source: "Fix the failing checks first",
        ko: "먼저 실패한 검사를 고치세요",
    },
    Message {
        id: "forge.pr.auto_merge.tip_conflicts",
        source: "Resolve the merge conflicts first",
        ko: "먼저 병합 충돌을 해결하세요",
    },
    Message {
        id: "forge.pr.auto_merge.tip_draft",
        source: "Mark the pull request ready for review first",
        ko: "먼저 리뷰 준비 상태로 바꾸세요",
    },
    Message {
        id: "forge.pr.auto_merge.tip_enable",
        source: "Merge automatically once the blockers clear",
        ko: "차단 사유가 사라지면 자동으로 병합",
    },
    Message {
        id: "forge.pr.auto_merge_working",
        source: "Updating auto-merge…",
        ko: "자동 병합을 변경하는 중…",
    },
    Message {
        id: "forge.pr.back",
        source: "Back to Tasks",
        ko: "작업으로 돌아가기",
    },
    Message {
        id: "forge.pr.checks_heading",
        source: "Checks ({n})",
        ko: "검사 ({n})",
    },
    Message {
        id: "forge.pr.checks_panel",
        source: "Checks panel",
        ko: "검사 패널",
    },
    Message {
        id: "forge.pr.comments_heading",
        source: "Comments ({n})",
        ko: "댓글 ({n})",
    },
    Message {
        id: "forge.pr.confirm_merge",
        source: "Confirm merge #{n}",
        ko: "병합 확인 #{n}",
    },
    Message {
        id: "forge.pr.description",
        source: "Description",
        ko: "설명",
    },
    Message {
        id: "forge.pr.draft.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "forge.pr.draft.file_hint",
        source: "Write a comment on this file — Enter to send, Esc to cancel",
        ko: "이 파일에 댓글 작성 — Enter로 전송, Esc로 취소",
    },
    Message {
        id: "forge.pr.draft.reply_hint",
        source: "Write a reply — Enter to send, Esc to cancel",
        ko: "답글 작성 — Enter로 전송, Esc로 취소",
    },
    Message {
        id: "forge.pr.draft.send",
        source: "Send",
        ko: "보내기",
    },
    Message {
        id: "forge.pr.files.added",
        source: "Added",
        ko: "추가됨",
    },
    Message {
        id: "forge.pr.files.collapse",
        source: "Hide the diff of {path}",
        ko: "{path}의 변경 내용 숨기기",
    },
    Message {
        id: "forge.pr.files.comment",
        source: "Comment on {path}",
        ko: "{path}에 댓글 남기기",
    },
    Message {
        id: "forge.pr.files.copied",
        source: "Copied",
        ko: "복사됨",
    },
    Message {
        id: "forge.pr.files.expand",
        source: "Show the diff of {path}",
        ko: "{path}의 변경 내용 보기",
    },
    Message {
        id: "forge.pr.files.failed",
        source: "Could not read the changed files",
        ko: "변경된 파일을 읽지 못했습니다",
    },
    Message {
        id: "forge.pr.files.loading",
        source: "Reading the changed files…",
        ko: "변경된 파일을 읽는 중…",
    },
    Message {
        id: "forge.pr.files.mark_viewed",
        source: "Mark {path} as viewed",
        ko: "{path} 확인함으로 표시",
    },
    Message {
        id: "forge.pr.files.modified",
        source: "Modified",
        ko: "수정됨",
    },
    Message {
        id: "forge.pr.files.no_patch",
        source: "No text diff for this file",
        ko: "이 파일은 텍스트 변경 내용이 없습니다",
    },
    Message {
        id: "forge.pr.files.none",
        source: "No files changed",
        ko: "변경된 파일이 없습니다",
    },
    Message {
        id: "forge.pr.files.removed",
        source: "Removed",
        ko: "삭제됨",
    },
    Message {
        id: "forge.pr.files.renamed",
        source: "Renamed",
        ko: "이름 변경됨",
    },
    Message {
        id: "forge.pr.files.summary",
        source: "{viewed} of {total} files viewed",
        ko: "파일 {total}개 중 {viewed}개 확인함",
    },
    Message {
        id: "forge.pr.files.unmark_viewed",
        source: "Mark {path} as not viewed",
        ko: "{path} 확인 표시 해제",
    },
    Message {
        id: "forge.pr.files.viewed",
        source: "Viewed",
        ko: "확인함",
    },
    Message {
        id: "forge.pr.issue_title",
        source: "Issue #{number}",
        ko: "이슈 #{number}",
    },
    Message {
        id: "forge.pr.loading",
        source: "Loading pull request…",
        ko: "풀 리퀘스트 불러오는 중…",
    },
    Message {
        id: "forge.pr.merge",
        source: "Merge",
        ko: "병합",
    },
    Message {
        id: "forge.pr.merge.status.behind",
        source: "Behind the base branch",
        ko: "기준 브랜치보다 뒤처짐",
    },
    Message {
        id: "forge.pr.merge.status.blocked",
        source: "Merging is blocked",
        ko: "병합이 차단됨",
    },
    Message {
        id: "forge.pr.merge.status.changes_requested",
        source: "Changes requested",
        ko: "변경 요청됨",
    },
    Message {
        id: "forge.pr.merge.status.checking",
        source: "Checking mergeability…",
        ko: "병합 가능 여부 확인 중…",
    },
    Message {
        id: "forge.pr.merge.status.checks_failing",
        source: "Checks are failing",
        ko: "검사 실패",
    },
    Message {
        id: "forge.pr.merge.status.checks_running",
        source: "Checks are running",
        ko: "검사 진행 중",
    },
    Message {
        id: "forge.pr.merge.status.closed",
        source: "Closed",
        ko: "닫힘",
    },
    Message {
        id: "forge.pr.merge.status.conflicts",
        source: "Has merge conflicts",
        ko: "병합 충돌 있음",
    },
    Message {
        id: "forge.pr.merge.status.draft",
        source: "Draft",
        ko: "초안",
    },
    Message {
        id: "forge.pr.merge.status.merged",
        source: "Merged",
        ko: "병합됨",
    },
    Message {
        id: "forge.pr.merge.status.optional_failing",
        source: "Able to merge, optional checks failed",
        ko: "병합 가능, 선택 검사 실패",
    },
    Message {
        id: "forge.pr.merge.status.ready",
        source: "Able to merge",
        ko: "병합 가능",
    },
    Message {
        id: "forge.pr.merge.status.review_required",
        source: "Review required",
        ko: "리뷰 필요",
    },
    Message {
        id: "forge.pr.merge.status.unstable",
        source: "Optional checks are failing",
        ko: "선택 검사 실패",
    },
    Message {
        id: "forge.pr.merge.tip.behind",
        source: "Update the branch with its base before merging",
        ko: "병합 전에 브랜치를 기준 브랜치로 갱신하세요",
    },
    Message {
        id: "forge.pr.merge.tip.blocked",
        source: "The base branch rules block this merge",
        ko: "기준 브랜치 규칙이 병합을 막고 있음",
    },
    Message {
        id: "forge.pr.merge.tip.changes_requested",
        source: "A reviewer requested changes",
        ko: "리뷰어가 변경을 요청했음",
    },
    Message {
        id: "forge.pr.merge.tip.checking",
        source: "The host is still computing mergeability",
        ko: "호스트가 병합 가능 여부를 계산 중",
    },
    Message {
        id: "forge.pr.merge.tip.checks_failing",
        source: "Required checks are failing",
        ko: "필수 검사가 실패하고 있음",
    },
    Message {
        id: "forge.pr.merge.tip.checks_running",
        source: "Wait for the required checks to finish, or turn on auto-merge",
        ko: "필수 검사가 끝날 때까지 기다리거나 자동 병합을 켜세요",
    },
    Message {
        id: "forge.pr.merge.tip.closed",
        source: "Closed pull requests cannot be merged",
        ko: "닫힌 풀 리퀘스트는 병합할 수 없음",
    },
    Message {
        id: "forge.pr.merge.tip.conflicts",
        source: "Resolve the merge conflicts before merging",
        ko: "병합 전에 충돌을 해결하세요",
    },
    Message {
        id: "forge.pr.merge.tip.draft",
        source: "Draft pull requests cannot be merged; mark it ready for review first",
        ko: "초안은 병합할 수 없음. 먼저 리뷰 준비 상태로 바꾸세요",
    },
    Message {
        id: "forge.pr.merge.tip.merged",
        source: "Already merged",
        ko: "이미 병합됨",
    },
    Message {
        id: "forge.pr.merge.tip.optional_failing",
        source: "Optional checks failed; merging is still allowed",
        ko: "선택 검사가 실패했지만 병합은 가능",
    },
    Message {
        id: "forge.pr.merge.tip.ready",
        source: "Merge this pull request",
        ko: "이 풀 리퀘스트 병합",
    },
    Message {
        id: "forge.pr.merge.tip.review_required",
        source: "An approving review is required",
        ko: "승인 리뷰가 필요함",
    },
    Message {
        id: "forge.pr.merge.tip.unstable",
        source: "Optional checks are failing; merging is still allowed",
        ko: "선택 검사가 실패했지만 병합은 가능",
    },
    Message {
        id: "forge.pr.merge_rebase",
        source: "Rebase and merge",
        ko: "리베이스 후 병합",
    },
    Message {
        id: "forge.pr.merge_squash",
        source: "Squash and merge",
        ko: "스쿼시 후 병합",
    },
    Message {
        id: "forge.pr.meta",
        source: "{head} → {base} · {state} · {author} · mergeable:{mergeable} · checks:{checks}",
        ko: "{head} → {base} · {state} · {author} · 병합 가능:{mergeable} · 검사:{checks}",
    },
    Message {
        id: "forge.pr.method",
        source: "Method: {flag}",
        ko: "방식: {flag}",
    },
    Message {
        id: "forge.pr.no_comments",
        source: "No comments yet. Use /forge comment <text> to post one.",
        ko: "아직 댓글이 없습니다. /forge comment <text>로 올리세요.",
    },
    Message {
        id: "forge.pr.open_hint",
        source: "Open a pull request with /forge pr-view <number>",
        ko: "/forge pr-view <number>로 풀 리퀘스트를 여세요",
    },
    Message {
        id: "forge.pr.posting",
        source: "Posting…",
        ko: "게시하는 중…",
    },
    Message {
        id: "forge.pr.reactions",
        source: "{n} reactions",
        ko: "반응 {n}개",
    },
    Message {
        id: "forge.pr.repo_fallback",
        source: "Repository",
        ko: "저장소",
    },
    Message {
        id: "forge.pr.reviewers.APPROVED",
        source: "Approved",
        ko: "승인함",
    },
    Message {
        id: "forge.pr.reviewers.CHANGES_REQUESTED",
        source: "Changes requested",
        ko: "변경 요청함",
    },
    Message {
        id: "forge.pr.reviewers.COMMENTED",
        source: "Commented",
        ko: "의견 남김",
    },
    Message {
        id: "forge.pr.reviewers.DISMISSED",
        source: "Dismissed",
        ko: "기각됨",
    },
    Message {
        id: "forge.pr.reviewers.REQUESTED",
        source: "Requested",
        ko: "요청함",
    },
    Message {
        id: "forge.pr.reviewers.heading",
        source: "Reviewers",
        ko: "리뷰어",
    },
    Message {
        id: "forge.pr.reviewers.none",
        source: "No reviewers requested",
        ko: "요청된 리뷰어가 없습니다",
    },
    Message {
        id: "forge.pr.tab_checks",
        source: "Checks",
        ko: "체크",
    },
    Message {
        id: "forge.pr.tab_conversation",
        source: "Conversation",
        ko: "대화",
    },
    Message {
        id: "forge.pr.tab_files",
        source: "Files",
        ko: "파일",
    },
    Message {
        id: "forge.pr.threads.failed",
        source: "Could not read review threads",
        ko: "리뷰 스레드를 읽지 못했습니다",
    },
    Message {
        id: "forge.pr.threads.heading",
        source: "Review threads ({n})",
        ko: "리뷰 스레드 ({n})",
    },
    Message {
        id: "forge.pr.threads.hide",
        source: "Hide thread on {path}",
        ko: "{path}의 스레드 숨기기",
    },
    Message {
        id: "forge.pr.threads.line",
        source: "Line {n}",
        ko: "{n}행",
    },
    Message {
        id: "forge.pr.threads.loading",
        source: "Reading review threads…",
        ko: "리뷰 스레드를 읽는 중…",
    },
    Message {
        id: "forge.pr.threads.none",
        source: "No review threads",
        ko: "리뷰 스레드가 없습니다",
    },
    Message {
        id: "forge.pr.threads.outdated",
        source: "Outdated",
        ko: "오래됨",
    },
    Message {
        id: "forge.pr.threads.replies",
        source: "{n} replies",
        ko: "답글 {n}개",
    },
    Message {
        id: "forge.pr.threads.reply",
        source: "Reply",
        ko: "답글",
    },
    Message {
        id: "forge.pr.threads.resolve",
        source: "Resolve",
        ko: "해결",
    },
    Message {
        id: "forge.pr.threads.resolved",
        source: "Resolved",
        ko: "해결됨",
    },
    Message {
        id: "forge.pr.threads.show",
        source: "Show resolved thread on {path}",
        ko: "{path}의 해결된 스레드 보기",
    },
    Message {
        id: "forge.pr.threads.unresolve",
        source: "Unresolve",
        ko: "다시 열기",
    },
    Message {
        id: "forge.pr.threads.unresolved",
        source: "Unresolved",
        ko: "미해결",
    },
    Message {
        id: "forge.pr.unknown_author",
        source: "unknown author",
        ko: "알 수 없는 작성자",
    },
    Message {
        id: "forge.pr.working",
        source: "Working…",
        ko: "작업 중…",
    },
    Message {
        id: "forge.projects.add",
        source: "Add",
        ko: "추가",
    },
    Message {
        id: "forge.projects.choose",
        source: "Choose a project",
        ko: "프로젝트 선택",
    },
    Message {
        id: "forge.projects.choose_hint",
        source: "Choose a project to get started.",
        ko: "시작할 프로젝트를 선택하세요.",
    },
    Message {
        id: "forge.projects.choose_sub",
        source: "Use the project picker above or paste a project URL.",
        ko: "위의 프로젝트 선택기나 프로젝트 URL을 사용하세요.",
    },
    Message {
        id: "forge.projects.clear_field",
        source: "Clear field",
        ko: "필드 지우기",
    },
    Message {
        id: "forge.projects.clear_filter",
        source: "Clear filter",
        ko: "필터 지우기",
    },
    Message {
        id: "forge.projects.close_editor",
        source: "Close editor",
        ko: "편집기 닫기",
    },
    Message {
        id: "forge.projects.count",
        source: "{count} items",
        ko: "항목 {count}개",
    },
    Message {
        id: "forge.projects.filter_aria",
        source: "Filter project items",
        ko: "프로젝트 항목 필터",
    },
    Message {
        id: "forge.projects.filter_placeholder",
        source: "Filter items…",
        ko: "항목 필터…",
    },
    Message {
        id: "forge.projects.loading",
        source: "Loading project…",
        ko: "프로젝트 불러오는 중…",
    },
    Message {
        id: "forge.projects.move",
        source: "Move",
        ko: "이동",
    },
    Message {
        id: "forge.projects.no_fields",
        source: "This view has no fields to show.",
        ko: "이 보기에는 표시할 필드가 없습니다.",
    },
    Message {
        id: "forge.projects.no_items",
        source: "No items",
        ko: "항목 없음",
    },
    Message {
        id: "forge.projects.no_rows",
        source: "No items match the filter.",
        ko: "필터와 맞는 항목이 없습니다.",
    },
    Message {
        id: "forge.projects.open_github",
        source: "Open in GitHub",
        ko: "GitHub에서 열기",
    },
    Message {
        id: "forge.projects.open_item",
        source: "Open item in browser",
        ko: "브라우저에서 항목 열기",
    },
    Message {
        id: "forge.projects.paste_placeholder",
        source: "Add by URL or owner/number",
        ko: "URL 또는 owner/number 로 추가",
    },
    Message {
        id: "forge.projects.picker_close",
        source: "Close project picker",
        ko: "프로젝트 선택기 닫기",
    },
    Message {
        id: "forge.projects.picker_none",
        source: "No projects found.",
        ko: "프로젝트를 찾을 수 없습니다.",
    },
    Message {
        id: "forge.projects.picker_search",
        source: "Search projects",
        ko: "프로젝트 검색",
    },
    Message {
        id: "forge.projects.refresh",
        source: "Refresh project",
        ko: "프로젝트 새로고침",
    },
    Message {
        id: "forge.projects.retry",
        source: "Retry",
        ko: "다시 시도",
    },
    Message {
        id: "forge.projects.roadmap_no_dates",
        source: "No date or iteration fields with values to draw.",
        ko: "표시할 날짜나 반복 필드 값이 없습니다.",
    },
    Message {
        id: "forge.tasks.checks.failing",
        source: "{count} failing",
        ko: "{count}개 실패",
    },
    Message {
        id: "forge.tasks.checks.none",
        source: "No checks",
        ko: "체크 없음",
    },
    Message {
        id: "forge.tasks.checks.open",
        source: "Open PR checks",
        ko: "PR 체크 열기",
    },
    Message {
        id: "forge.tasks.checks.passing",
        source: "{passed} of {total} passing",
        ko: "{total}개 중 {passed}개 통과",
    },
    Message {
        id: "forge.tasks.checks.pending",
        source: "{count} pending",
        ko: "{count}개 대기",
    },
    Message {
        id: "forge.tasks.col.assignee",
        source: "Assignee",
        ko: "담당자",
    },
    Message {
        id: "forge.tasks.col.assignees",
        source: "Assignees",
        ko: "담당자",
    },
    Message {
        id: "forge.tasks.col.checks",
        source: "Checks",
        ko: "체크",
    },
    Message {
        id: "forge.tasks.col.id",
        source: "ID",
        ko: "ID",
    },
    Message {
        id: "forge.tasks.col.merge",
        source: "Merge",
        ko: "병합",
    },
    Message {
        id: "forge.tasks.col.reviewers",
        source: "Reviewers",
        ko: "리뷰어",
    },
    Message {
        id: "forge.tasks.col.source",
        source: "Source",
        ko: "소스",
    },
    Message {
        id: "forge.tasks.col.state",
        source: "State",
        ko: "상태",
    },
    Message {
        id: "forge.tasks.col.status",
        source: "Status",
        ko: "상태",
    },
    Message {
        id: "forge.tasks.col.title",
        source: "Title / context",
        ko: "제목 / 맥락",
    },
    Message {
        id: "forge.tasks.col.updated",
        source: "Updated",
        ko: "업데이트",
    },
    Message {
        id: "forge.tasks.copy_link",
        source: "Copy link",
        ko: "링크 복사",
    },
    Message {
        id: "forge.tasks.draft",
        source: "Draft",
        ko: "초안",
    },
    Message {
        id: "forge.tasks.filter.any",
        source: "Any",
        ko: "전체",
    },
    Message {
        id: "forge.tasks.filter.assignee",
        source: "Assignee",
        ko: "담당자",
    },
    Message {
        id: "forge.tasks.filter.author",
        source: "Author",
        ko: "작성자",
    },
    Message {
        id: "forge.tasks.filter.closed",
        source: "Closed",
        ko: "닫힘",
    },
    Message {
        id: "forge.tasks.filter.draft",
        source: "Draft",
        ko: "초안",
    },
    Message {
        id: "forge.tasks.filter.drafts",
        source: "Drafts",
        ko: "초안만",
    },
    Message {
        id: "forge.tasks.filter.label",
        source: "Label",
        ko: "레이블",
    },
    Message {
        id: "forge.tasks.filter.merged",
        source: "Merged",
        ko: "병합됨",
    },
    Message {
        id: "forge.tasks.filter.none",
        source: "None in the loaded rows",
        ko: "불러온 항목에 없음",
    },
    Message {
        id: "forge.tasks.filter.open",
        source: "Open",
        ko: "열림",
    },
    Message {
        id: "forge.tasks.filter.ready",
        source: "Ready",
        ko: "준비됨",
    },
    Message {
        id: "forge.tasks.filter.reviewer",
        source: "Reviewer",
        ko: "리뷰어",
    },
    Message {
        id: "forge.tasks.filter.state",
        source: "State",
        ko: "상태",
    },
    Message {
        id: "forge.tasks.filter_source",
        source: "Source: {value}",
        ko: "소스: {value}",
    },
    Message {
        id: "forge.tasks.filter_state",
        source: "State: {value}",
        ko: "상태: {value}",
    },
    Message {
        id: "forge.tasks.filter_type",
        source: "Type: {value}",
        ko: "유형: {value}",
    },
    Message {
        id: "forge.tasks.filters",
        source: "Filters",
        ko: "필터",
    },
    Message {
        id: "forge.tasks.filters_aria",
        source: "Filter tasks",
        ko: "작업 필터",
    },
    Message {
        id: "forge.tasks.kind.issue",
        source: "Issue",
        ko: "이슈",
    },
    Message {
        id: "forge.tasks.kind.pr",
        source: "PR",
        ko: "PR",
    },
    Message {
        id: "forge.tasks.loading",
        source: "Loading tasks…",
        ko: "작업 불러오는 중…",
    },
    Message {
        id: "forge.tasks.merge.blocked",
        source: "Blocked",
        ko: "차단됨",
    },
    Message {
        id: "forge.tasks.merge.checking",
        source: "Checking",
        ko: "확인 중",
    },
    Message {
        id: "forge.tasks.merge.closed",
        source: "Closed",
        ko: "닫힘",
    },
    Message {
        id: "forge.tasks.merge.conflicts",
        source: "Conflicts",
        ko: "충돌",
    },
    Message {
        id: "forge.tasks.merge.draft",
        source: "Draft",
        ko: "초안",
    },
    Message {
        id: "forge.tasks.merge.merged",
        source: "Merged",
        ko: "병합됨",
    },
    Message {
        id: "forge.tasks.merge.ready",
        source: "Ready",
        ko: "병합 가능",
    },
    Message {
        id: "forge.tasks.more_actions",
        source: "More actions",
        ko: "더 보기",
    },
    Message {
        id: "forge.tasks.new",
        source: "New",
        ko: "새로 만들기",
    },
    Message {
        id: "forge.tasks.new_issue_hint",
        source: "Describe the new issue as /forge create-issue <title>",
        ko: "새 이슈는 /forge create-issue <제목> 으로 만드세요",
    },
    Message {
        id: "forge.tasks.no_description",
        source: "(no description)",
        ko: "(설명 없음)",
    },
    Message {
        id: "forge.tasks.no_reviewers",
        source: "No reviewers",
        ko: "리뷰어 없음",
    },
    Message {
        id: "forge.tasks.none",
        source: "No tasks match these filters",
        ko: "이 필터에 맞는 작업이 없습니다",
    },
    Message {
        id: "forge.tasks.open_browser",
        source: "Open in browser",
        ko: "브라우저에서 열기",
    },
    Message {
        id: "forge.tasks.open_external",
        source: "Open in browser",
        ko: "브라우저에서 열기",
    },
    Message {
        id: "forge.tasks.pagination_aria",
        source: "Pagination",
        ko: "페이지 나누기",
    },
    Message {
        id: "forge.tasks.pagination_next",
        source: "Next",
        ko: "다음",
    },
    Message {
        id: "forge.tasks.pagination_page",
        source: "Page {page}",
        ko: "페이지 {page}",
    },
    Message {
        id: "forge.tasks.pagination_prev",
        source: "Previous",
        ko: "이전",
    },
    Message {
        id: "forge.tasks.project_aria",
        source: "Project: {value}",
        ko: "프로젝트: {value}",
    },
    Message {
        id: "forge.tasks.projects_failed",
        source: "{failed} of {count} projects failed to load",
        ko: "{count}개 중 {failed}개 프로젝트를 불러오지 못했습니다",
    },
    Message {
        id: "forge.tasks.projects_failed_one",
        source: "{failed} of {count} project failed to load",
        ko: "{count}개 중 {failed}개 프로젝트를 불러오지 못했습니다",
    },
    Message {
        id: "forge.tasks.provider.github",
        source: "GitHub",
        ko: "GitHub",
    },
    Message {
        id: "forge.tasks.provider.gitlab",
        source: "GitLab",
        ko: "GitLab",
    },
    Message {
        id: "forge.tasks.provider.jira",
        source: "Jira",
        ko: "Jira",
    },
    Message {
        id: "forge.tasks.provider.linear",
        source: "Linear",
        ko: "Linear",
    },
    Message {
        id: "forge.tasks.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "forge.tasks.row_aria",
        source: "{kind}: {title}",
        ko: "{kind}: {title}",
    },
    Message {
        id: "forge.tasks.scope.all",
        source: "All projects",
        ko: "모든 프로젝트",
    },
    Message {
        id: "forge.tasks.scope.count",
        source: "{count} projects",
        ko: "프로젝트 {count}개",
    },
    Message {
        id: "forge.tasks.scope.none",
        source: "No projects",
        ko: "프로젝트 없음",
    },
    Message {
        id: "forge.tasks.scope.one",
        source: "1 project",
        ko: "프로젝트 1개",
    },
    Message {
        id: "forge.tasks.scope_aria",
        source: "Repository scope: {value}",
        ko: "저장소 범위: {value}",
    },
    Message {
        id: "forge.tasks.search_aria",
        source: "Search tasks",
        ko: "작업 검색",
    },
    Message {
        id: "forge.tasks.search_clear",
        source: "Clear search",
        ko: "검색어 지우기",
    },
    Message {
        id: "forge.tasks.search_placeholder",
        source: "Search or filter, e.g. is:pr author:name",
        ko: "검색 또는 필터, 예: is:pr author:이름",
    },
    Message {
        id: "forge.tasks.source_aria",
        source: "Source: {value}",
        ko: "소스: {value}",
    },
    Message {
        id: "forge.tasks.start",
        source: "Start",
        ko: "시작",
    },
    Message {
        id: "forge.tasks.start_aria",
        source: "Start workspace from {kind}: {title}",
        ko: "{kind}에서 워크스페이스 시작: {title}",
    },
    Message {
        id: "forge.tasks.status.closed",
        source: "Closed",
        ko: "닫힘",
    },
    Message {
        id: "forge.tasks.status.done",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "forge.tasks.status.open",
        source: "Open",
        ko: "열림",
    },
    Message {
        id: "forge.tasks.tab.all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "forge.tasks.tab.issues",
        source: "Issues",
        ko: "이슈",
    },
    Message {
        id: "forge.tasks.tab.projects",
        source: "Projects",
        ko: "프로젝트",
    },
    Message {
        id: "forge.tasks.tab.prs",
        source: "PRs",
        ko: "PR",
    },
    Message {
        id: "forge.tasks.title",
        source: "Tasks",
        ko: "작업",
    },
    Message {
        id: "forge.tasks.unassigned",
        source: "Unassigned",
        ko: "담당자 없음",
    },
    Message {
        id: "forge.tasks.unavailable",
        source: "{source} source unavailable: {detail}",
        ko: "{source} 소스를 쓸 수 없습니다: {detail}",
    },
    Message {
        id: "forge.tasks.unknown_author",
        source: "unknown author",
        ko: "작성자 모름",
    },
    Message {
        id: "forge.tasks.use_hint",
        source: "Use /forge or /linear /jira, then Refresh to reload.",
        ko: "/forge 또는 /linear /jira를 쓰고 새로고침으로 다시 불러오세요.",
    },
    Message {
        id: "git.branch.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "git.branch.create",
        source: "Create",
        ko: "만들기",
    },
    Message {
        id: "git.branch.delete",
        source: "Delete branch",
        ko: "브랜치 삭제",
    },
    Message {
        id: "git.branch.delete_body",
        source: "The branch is removed. Its commits stay in the reflog for a while.",
        ko: "브랜치가 삭제됩니다. 커밋은 한동안 reflog에 남아 있습니다.",
    },
    Message {
        id: "git.branch.delete_btn",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "git.branch.delete_title",
        source: "Delete branch {name}?",
        ko: "브랜치 {name, josa, 을, 를} 삭제할까요?",
    },
    Message {
        id: "git.branch.empty",
        source: "No branches",
        ko: "브랜치가 없습니다",
    },
    Message {
        id: "git.branch.failed",
        source: "Could not read the branches",
        ko: "브랜치를 읽을 수 없습니다",
    },
    Message {
        id: "git.branch.filter",
        source: "Filter branches",
        ko: "브랜치 필터",
    },
    Message {
        id: "git.branch.force_body",
        source: "It has commits that are not merged anywhere else. Deleting it can lose that work.",
        ko: "다른 곳에 병합되지 않은 커밋이 있습니다. 삭제하면 그 작업을 잃을 수 있습니다.",
    },
    Message {
        id: "git.branch.force_btn",
        source: "Force delete",
        ko: "강제 삭제",
    },
    Message {
        id: "git.branch.force_title",
        source: "Force delete {name}?",
        ko: "{name, josa, 을, 를} 강제로 삭제할까요?",
    },
    Message {
        id: "git.branch.loading",
        source: "Reading branches…",
        ko: "브랜치를 읽는 중…",
    },
    Message {
        id: "git.branch.local",
        source: "Local",
        ko: "로컬",
    },
    Message {
        id: "git.branch.new",
        source: "New",
        ko: "새 브랜치",
    },
    Message {
        id: "git.branch.placeholder_create",
        source: "New branch name",
        ko: "새 브랜치 이름",
    },
    Message {
        id: "git.branch.placeholder_rename",
        source: "New name",
        ko: "새 이름",
    },
    Message {
        id: "git.branch.remote",
        source: "Remote",
        ko: "원격",
    },
    Message {
        id: "git.branch.rename",
        source: "Rename branch",
        ko: "브랜치 이름 변경",
    },
    Message {
        id: "git.branch.rename_do",
        source: "Rename",
        ko: "이름 변경",
    },
    Message {
        id: "git.branch.switch",
        source: "Switch to this branch",
        ko: "이 브랜치로 전환",
    },
    Message {
        id: "git.bulk.clear",
        source: "Clear selection",
        ko: "선택 해제",
    },
    Message {
        id: "git.bulk.discard",
        source: "Discard selected changes",
        ko: "선택한 변경 되돌리기",
    },
    Message {
        id: "git.bulk.discard_body",
        source: "Tracked files are restored and untracked files are deleted. This cannot be undone.",
        ko: "추적 중인 파일은 복원되고 추적하지 않는 파일은 삭제됩니다. 되돌릴 수 없습니다.",
    },
    Message {
        id: "git.bulk.discard_title",
        source: "Discard the selected files?",
        ko: "선택한 파일을 되돌릴까요?",
    },
    Message {
        id: "git.bulk.select",
        source: "Select file",
        ko: "파일 선택",
    },
    Message {
        id: "git.bulk.selected",
        source: "{n} selected",
        ko: "{n}개 선택됨",
    },
    Message {
        id: "git.bulk.stage",
        source: "Stage selected files",
        ko: "선택한 파일 스테이징",
    },
    Message {
        id: "git.bulk.unstage",
        source: "Unstage selected files",
        ko: "선택한 파일 스테이징 해제",
    },
    Message {
        id: "git.commit.by",
        source: "{author} · {when}",
        ko: "{author} · {when}",
    },
    Message {
        id: "git.commit.copied",
        source: "Copied the commit hash",
        ko: "커밋 해시를 복사했습니다",
    },
    Message {
        id: "git.commit.copy",
        source: "Copy commit hash",
        ko: "커밋 해시 복사",
    },
    Message {
        id: "git.commit.files",
        source: "Changed files ({n})",
        ko: "변경된 파일 ({n})",
    },
    Message {
        id: "git.commit.merge",
        source: "Merge commit: changes are shown against the first parent",
        ko: "병합 커밋: 첫 번째 부모와 비교한 변경 사항입니다",
    },
    Message {
        id: "git.commit.no_files",
        source: "No files changed",
        ko: "변경된 파일이 없습니다",
    },
    Message {
        id: "git.depth.branch_created",
        source: "Created and switched to the new branch",
        ko: "새 브랜치를 만들고 전환했습니다",
    },
    Message {
        id: "git.depth.branch_deleted",
        source: "Deleted the branch",
        ko: "브랜치를 삭제했습니다",
    },
    Message {
        id: "git.depth.branch_renamed",
        source: "Renamed the branch",
        ko: "브랜치 이름을 바꿨습니다",
    },
    Message {
        id: "git.depth.cannot_delete_current",
        source: "Switch to another branch before deleting this one",
        ko: "이 브랜치를 삭제하려면 먼저 다른 브랜치로 전환하세요",
    },
    Message {
        id: "git.depth.commit_undone",
        source: "Undid the last commit; its changes are staged",
        ko: "마지막 커밋을 되돌렸습니다. 변경 사항은 스테이징되어 있습니다",
    },
    Message {
        id: "git.depth.discarded_n",
        source: "Discarded {n} selected files",
        ko: "선택한 파일 {n}개를 되돌렸습니다",
    },
    Message {
        id: "git.depth.name_empty",
        source: "Enter a branch name",
        ko: "브랜치 이름을 입력하세요",
    },
    Message {
        id: "git.depth.name_invalid",
        source: "This is not a valid branch name",
        ko: "올바른 브랜치 이름이 아닙니다",
    },
    Message {
        id: "git.depth.name_taken",
        source: "A branch with this name already exists",
        ko: "같은 이름의 브랜치가 이미 있습니다",
    },
    Message {
        id: "git.depth.no_base",
        source: "There is no comparison base to rebase onto",
        ko: "리베이스할 비교 기준 브랜치가 없습니다",
    },
    Message {
        id: "git.depth.no_skip",
        source: "A merge cannot be skipped; continue or abort it",
        ko: "병합은 건너뛸 수 없습니다. 계속하거나 중단하세요",
    },
    Message {
        id: "git.depth.nothing_to_stash",
        source: "There are no changes to stash",
        ko: "보관할 변경 사항이 없습니다",
    },
    Message {
        id: "git.depth.nothing_to_undo",
        source: "There is no commit to undo",
        ko: "되돌릴 커밋이 없습니다",
    },
    Message {
        id: "git.depth.operation_aborted",
        source: "Aborted the operation",
        ko: "작업을 중단했습니다",
    },
    Message {
        id: "git.depth.operation_continued",
        source: "Continued the operation",
        ko: "작업을 계속했습니다",
    },
    Message {
        id: "git.depth.rebased",
        source: "Rebased onto {base}",
        ko: "{base} 위로 리베이스했습니다",
    },
    Message {
        id: "git.depth.resolve_first",
        source: "Resolve the conflicts first",
        ko: "먼저 충돌을 해결하세요",
    },
    Message {
        id: "git.depth.sent_to_agent",
        source: "Sent the failure to the agent",
        ko: "실패 내용을 에이전트에 보냈습니다",
    },
    Message {
        id: "git.depth.stash_applied",
        source: "Applied the stash",
        ko: "스태시를 적용했습니다",
    },
    Message {
        id: "git.depth.stash_dropped",
        source: "Dropped the stash",
        ko: "스태시를 삭제했습니다",
    },
    Message {
        id: "git.depth.stash_popped",
        source: "Applied and dropped the stash",
        ko: "스태시를 적용하고 삭제했습니다",
    },
    Message {
        id: "git.depth.stashed",
        source: "Stashed the changes",
        ko: "변경 사항을 스태시에 보관했습니다",
    },
    Message {
        id: "git.depth.switched",
        source: "Switched to {name}",
        ko: "{name, josa, 으로, 로} 전환했습니다",
    },
    Message {
        id: "git.history.all",
        source: "All branches",
        ko: "모든 브랜치",
    },
    Message {
        id: "git.history.back",
        source: "Back to history",
        ko: "기록으로 돌아가기",
    },
    Message {
        id: "git.history.current",
        source: "Current branch",
        ko: "현재 브랜치",
    },
    Message {
        id: "git.history.empty",
        source: "No commits yet",
        ko: "아직 커밋이 없습니다",
    },
    Message {
        id: "git.history.empty_detail",
        source: "Commit your changes and they appear here with the branch graph.",
        ko: "변경 사항을 커밋하면 브랜치 그래프와 함께 여기에 표시됩니다.",
    },
    Message {
        id: "git.history.failed",
        source: "Could not read the history",
        ko: "기록을 읽을 수 없습니다",
    },
    Message {
        id: "git.history.loading",
        source: "Reading commits…",
        ko: "커밋을 읽는 중…",
    },
    Message {
        id: "git.history.more",
        source: "Load more",
        ko: "더 보기",
    },
    Message {
        id: "git.history.refresh",
        source: "Refresh history",
        ko: "기록 새로고침",
    },
    Message {
        id: "git.history.scope",
        source: "Switch between all branches and the current branch",
        ko: "모든 브랜치와 현재 브랜치 전환",
    },
    Message {
        id: "git.history.title",
        source: "Recent commits",
        ko: "최근 커밋",
    },
    Message {
        id: "git.menu.pr",
        source: "Create pull request…",
        ko: "풀 리퀘스트 만들기…",
    },
    Message {
        id: "git.menu.rebase",
        source: "Rebase onto base",
        ko: "기준 브랜치 위로 리베이스",
    },
    Message {
        id: "git.menu.stash",
        source: "Stash changes",
        ko: "변경 사항 보관",
    },
    Message {
        id: "git.menu.undo",
        source: "Undo last commit",
        ko: "마지막 커밋 되돌리기",
    },
    Message {
        id: "git.op.abort",
        source: "Abort",
        ko: "중단",
    },
    Message {
        id: "git.op.cherry_pick",
        source: "Cherry-pick in progress",
        ko: "체리픽 진행 중",
    },
    Message {
        id: "git.op.conflicts",
        source: "{n} files still have conflicts. Resolve them, then continue.",
        ko: "아직 충돌이 있는 파일이 {n}개 있습니다. 해결한 뒤 계속하세요.",
    },
    Message {
        id: "git.op.continue",
        source: "Continue",
        ko: "계속",
    },
    Message {
        id: "git.op.merge",
        source: "Merge in progress",
        ko: "병합 진행 중",
    },
    Message {
        id: "git.op.ready",
        source: "All conflicts are resolved. Continue to finish.",
        ko: "모든 충돌이 해결되었습니다. 계속하면 마무리됩니다.",
    },
    Message {
        id: "git.op.rebase",
        source: "Rebase in progress",
        ko: "리베이스 진행 중",
    },
    Message {
        id: "git.op.revert",
        source: "Revert in progress",
        ko: "되돌리기 진행 중",
    },
    Message {
        id: "git.op.skip",
        source: "Skip",
        ko: "건너뛰기",
    },
    Message {
        id: "git.pr.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "git.pr.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "git.pr.copy",
        source: "Copy link",
        ko: "링크 복사",
    },
    Message {
        id: "git.pr.create",
        source: "Create",
        ko: "만들기",
    },
    Message {
        id: "git.pr.created",
        source: "Created the pull request",
        ko: "풀 리퀘스트를 만들었습니다",
    },
    Message {
        id: "git.pr.created_already",
        source: "The pull request is already created",
        ko: "풀 리퀘스트가 이미 만들어졌습니다",
    },
    Message {
        id: "git.pr.creating",
        source: "Creating the pull request…",
        ko: "풀 리퀘스트를 만드는 중…",
    },
    Message {
        id: "git.pr.creating_short",
        source: "Creating…",
        ko: "만드는 중…",
    },
    Message {
        id: "git.pr.detached",
        source: "Check out a branch before opening a pull request",
        ko: "풀 리퀘스트를 열기 전에 브랜치를 체크아웃하세요",
    },
    Message {
        id: "git.pr.done",
        source: "Pull request created",
        ko: "풀 리퀘스트를 만들었습니다",
    },
    Message {
        id: "git.pr.draft",
        source: "Open as draft",
        ko: "초안으로 열기",
    },
    Message {
        id: "git.pr.facts",
        source: "{commits} commits · {files} files",
        ko: "커밋 {commits}개 · 파일 {files}개",
    },
    Message {
        id: "git.pr.failed",
        source: "Could not create the pull request",
        ko: "풀 리퀘스트를 만들 수 없습니다",
    },
    Message {
        id: "git.pr.field_body",
        source: "Description",
        ko: "설명",
    },
    Message {
        id: "git.pr.field_reviewers",
        source: "Reviewers",
        ko: "리뷰어",
    },
    Message {
        id: "git.pr.field_title",
        source: "Title",
        ko: "제목",
    },
    Message {
        id: "git.pr.placeholder_body",
        source: "Describe the change",
        ko: "변경 내용을 설명하세요",
    },
    Message {
        id: "git.pr.placeholder_reviewers",
        source: "Usernames, separated by commas",
        ko: "사용자 이름을 쉼표로 구분",
    },
    Message {
        id: "git.pr.placeholder_title",
        source: "Pull request title",
        ko: "풀 리퀘스트 제목",
    },
    Message {
        id: "git.pr.publish_hint",
        source: "The branch is pushed first.",
        ko: "브랜치를 먼저 푸시합니다.",
    },
    Message {
        id: "git.pr.regenerate",
        source: "Regenerate",
        ko: "다시 생성",
    },
    Message {
        id: "git.pr.title",
        source: "Create pull request",
        ko: "풀 리퀘스트 만들기",
    },
    Message {
        id: "git.pr.title_empty",
        source: "Enter a title",
        ko: "제목을 입력하세요",
    },
    Message {
        id: "git.pr.url_copied",
        source: "Copied the pull request link",
        ko: "풀 리퀘스트 링크를 복사했습니다",
    },
    Message {
        id: "git.recover.ai",
        source: "Fix with AI",
        ko: "AI로 해결",
    },
    Message {
        id: "git.recover.auth",
        source: "The remote refused your credentials",
        ko: "원격이 인증을 거부했습니다",
    },
    Message {
        id: "git.recover.conflict",
        source: "The pull stopped on merge conflicts",
        ko: "풀이 병합 충돌로 중단되었습니다",
    },
    Message {
        id: "git.recover.conflicts",
        source: "Open conflicts",
        ko: "충돌 열기",
    },
    Message {
        id: "git.recover.dirty",
        source: "Local changes would be overwritten",
        ko: "로컬 변경 사항이 덮어씌워질 수 있습니다",
    },
    Message {
        id: "git.recover.diverged",
        source: "The remote has commits you do not have",
        ko: "원격에 로컬에 없는 커밋이 있습니다",
    },
    Message {
        id: "git.recover.force",
        source: "Force push (with lease)",
        ko: "강제 푸시(--force-with-lease)",
    },
    Message {
        id: "git.recover.network",
        source: "The remote could not be reached",
        ko: "원격에 연결할 수 없습니다",
    },
    Message {
        id: "git.recover.no_upstream",
        source: "This branch is not published yet",
        ko: "이 브랜치는 아직 게시되지 않았습니다",
    },
    Message {
        id: "git.recover.other",
        source: "git {op} failed",
        ko: "git {op} 실패",
    },
    Message {
        id: "git.recover.publish",
        source: "Publish branch",
        ko: "브랜치 게시",
    },
    Message {
        id: "git.recover.pull",
        source: "Pull",
        ko: "풀",
    },
    Message {
        id: "git.recover.retry",
        source: "Try again",
        ko: "다시 시도",
    },
    Message {
        id: "git.recover.stash",
        source: "Stash changes",
        ko: "변경 사항 보관",
    },
    Message {
        id: "git.stash.apply",
        source: "Apply",
        ko: "적용",
    },
    Message {
        id: "git.stash.drop",
        source: "Drop",
        ko: "삭제",
    },
    Message {
        id: "git.stash.drop_body",
        source: "{name} and the changes in it are deleted. This cannot be undone.",
        ko: "{name}과 그 안의 변경 사항이 삭제됩니다. 되돌릴 수 없습니다.",
    },
    Message {
        id: "git.stash.drop_title",
        source: "Drop this stash?",
        ko: "이 스태시를 삭제할까요?",
    },
    Message {
        id: "git.stash.empty",
        source: "No stashes",
        ko: "스태시가 없습니다",
    },
    Message {
        id: "git.stash.empty_detail",
        source: "A stash saves your working changes so you can switch tasks. Type an optional message and press Stash.",
        ko: "스태시는 작업 중인 변경 사항을 보관해 다른 작업으로 옮겨갈 수 있게 합니다. 메시지를 입력하고 보관을 누르세요.",
    },
    Message {
        id: "git.stash.failed",
        source: "Could not read the stashes",
        ko: "스태시를 읽을 수 없습니다",
    },
    Message {
        id: "git.stash.loading",
        source: "Reading stashes…",
        ko: "스태시를 읽는 중…",
    },
    Message {
        id: "git.stash.message",
        source: "Stash message",
        ko: "스태시 메시지",
    },
    Message {
        id: "git.stash.meta",
        source: "{name} · {branch} · {when}",
        ko: "{name} · {branch} · {when}",
    },
    Message {
        id: "git.stash.placeholder",
        source: "Stash message (optional)",
        ko: "스태시 메시지 (선택)",
    },
    Message {
        id: "git.stash.pop",
        source: "Pop",
        ko: "꺼내기",
    },
    Message {
        id: "git.stash.push",
        source: "Stash",
        ko: "보관",
    },
    Message {
        id: "git.stash.unnamed",
        source: "Stashed changes",
        ko: "보관된 변경 사항",
    },
    Message {
        id: "git.undo.body",
        source: "The commit is removed from the branch. Its changes stay staged and its message returns to the commit box.",
        ko: "커밋이 브랜치에서 제거됩니다. 변경 사항은 스테이징된 채 남고 메시지는 커밋 상자로 돌아옵니다.",
    },
    Message {
        id: "git.undo.btn",
        source: "Undo commit",
        ko: "커밋 되돌리기",
    },
    Message {
        id: "git.undo.title",
        source: "Undo the last commit?",
        ko: "마지막 커밋을 되돌릴까요?",
    },
    Message {
        id: "git.view.branches",
        source: "Branches",
        ko: "브랜치",
    },
    Message {
        id: "git.view.changes",
        source: "Changes",
        ko: "변경",
    },
    Message {
        id: "git.view.history",
        source: "History",
        ko: "기록",
    },
    Message {
        id: "git.view.stashes",
        source: "Stashes",
        ko: "스태시",
    },
    Message {
        id: "history.all_models",
        source: "All models",
        ko: "모든 모델",
    },
    Message {
        id: "history.all_workspaces",
        source: "All workspaces",
        ko: "모든 워크스페이스",
    },
    Message {
        id: "history.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "history.date_filter",
        source: "Date: {range}",
        ko: "기간: {range}",
    },
    Message {
        id: "history.delete",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "history.delete_selected",
        source: "Delete selected",
        ko: "선택 항목 삭제",
    },
    Message {
        id: "history.deselect",
        source: "Deselect",
        ko: "선택 해제",
    },
    Message {
        id: "history.empty_hint",
        source: "Change the search text or clear the filters to see more sessions.",
        ko: "세션이 더 보이도록 검색어를 바꾸거나 필터를 지우세요.",
    },
    Message {
        id: "history.empty_session",
        source: "(empty session)",
        ko: "(빈 세션)",
    },
    Message {
        id: "history.empty_title",
        source: "No sessions match",
        ko: "일치하는 세션이 없습니다",
    },
    Message {
        id: "history.error_count",
        source: "{n, plural, one {# error} other {# errors}}",
        ko: "오류 {n}개",
    },
    Message {
        id: "history.errors_only",
        source: "Errors only",
        ko: "오류만",
    },
    Message {
        id: "history.export",
        source: "Export",
        ko: "내보내기",
    },
    Message {
        id: "history.export_selected",
        source: "Export selected",
        ko: "선택 항목 내보내기",
    },
    Message {
        id: "history.fork",
        source: "Fork",
        ko: "포크",
    },
    Message {
        id: "history.has_errors",
        source: "Has errors",
        ko: "오류 있음",
    },
    Message {
        id: "history.list_label",
        source: "Session history",
        ko: "세션 기록",
    },
    Message {
        id: "history.model_filter",
        source: "Model: {name}",
        ko: "모델: {name}",
    },
    Message {
        id: "history.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "history.press_again",
        source: "Press again",
        ko: "한 번 더 누르기",
    },
    Message {
        id: "history.reset",
        source: "Reset",
        ko: "초기화",
    },
    Message {
        id: "history.row_meta",
        source: "{workspace} · {model} · {age} · {messages, plural, one {# msg} other {# msgs}} · {tokens} tok · ${cost}",
        ko: "{workspace} · {model} · {age} · 메시지 {messages}개 · {tokens} tok · ${cost}",
    },
    Message {
        id: "history.search_placeholder",
        source: "Search titles and messages (type to filter)",
        ko: "제목과 메시지 검색(입력해서 필터)",
    },
    Message {
        id: "history.select",
        source: "Select",
        ko: "선택",
    },
    Message {
        id: "history.select_all",
        source: "Select all",
        ko: "모두 선택",
    },
    Message {
        id: "history.select_aria",
        source: "{action} {title}",
        ko: "{action} {title}",
    },
    Message {
        id: "history.selected_n",
        source: "{n} selected",
        ko: "{n}개 선택됨",
    },
    Message {
        id: "history.untitled",
        source: "Untitled session",
        ko: "제목 없는 세션",
    },
    Message {
        id: "history.ws_filter",
        source: "WS: {name}",
        ko: "WS: {name}",
    },
    Message {
        id: "inbox.bucket.needs_you",
        source: "Needs you",
        ko: "확인 필요",
    },
    Message {
        id: "inbox.bucket.read",
        source: "Read",
        ko: "읽음",
    },
    Message {
        id: "inbox.bucket.unread",
        source: "Unread",
        ko: "안 읽음",
    },
    Message {
        id: "inbox.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "inbox.clear_aria",
        source: "Clear: {title}",
        ko: "지우기: {title}",
    },
    Message {
        id: "inbox.clear_read",
        source: "Clear read",
        ko: "읽은 항목 지우기",
    },
    Message {
        id: "inbox.empty_detail",
        source: "Agents waiting on you, bots with tasks for you and finished work show up here. Running agents stay on their workspace cards.",
        ko: "승인을 기다리는 에이전트, 작업이 있는 봇, 끝난 작업이 여기에 표시됩니다. 실행 중인 에이전트는 워크스페이스 카드에 남습니다.",
    },
    Message {
        id: "inbox.empty_title",
        source: "You’re all caught up",
        ko: "모두 확인했습니다",
    },
    Message {
        id: "inbox.filter_aria",
        source: "Filter notifications",
        ko: "알림 필터",
    },
    Message {
        id: "inbox.filter_none",
        source: "No notifications match the {filter} filter",
        ko: "{filter} 필터에 맞는 알림이 없습니다",
    },
    Message {
        id: "inbox.list_aria",
        source: "Inbox notifications",
        ko: "받은편지함 알림",
    },
    Message {
        id: "inbox.mark_all_read",
        source: "Mark all read",
        ko: "모두 읽음으로",
    },
    Message {
        id: "inbox.mark_read",
        source: "Mark read",
        ko: "읽음으로 표시",
    },
    Message {
        id: "inbox.mark_unread",
        source: "Mark unread",
        ko: "읽지 않음으로 표시",
    },
    Message {
        id: "inbox.no_unread",
        source: "No unread",
        ko: "읽지 않은 항목 없음",
    },
    Message {
        id: "inbox.open_source",
        source: "Open source session: {title}",
        ko: "원본 세션 열기: {title}",
    },
    Message {
        id: "inbox.paired.count",
        source: "{n} paired",
        ko: "{n}대 연결됨",
    },
    Message {
        id: "inbox.paired.empty",
        source: "No paired clients. Pair a phone from Settings → Mobile.",
        ko: "연결된 클라이언트가 없습니다. 설정 → 모바일에서 휴대폰을 연결하세요.",
    },
    Message {
        id: "inbox.paired.never_seen",
        source: "Never",
        ko: "없음",
    },
    Message {
        id: "inbox.paired.title",
        source: "Paired clients",
        ko: "연결된 클라이언트",
    },
    Message {
        id: "inbox.show_all",
        source: "Show all",
        ko: "모두 보기",
    },
    Message {
        id: "inbox.title",
        source: "Activity",
        ko: "활동",
    },
    Message {
        id: "inbox.toggle_aria",
        source: "{action}: {title}",
        ko: "{action}: {title}",
    },
    Message {
        id: "inbox.unread_n",
        source: "{n} unread",
        ko: "읽지 않음 {n}개",
    },
    Message {
        id: "inspector.conflict.back",
        source: "Back to Source Control",
        ko: "소스 관리로 돌아가기",
    },
    Message {
        id: "inspector.conflict.base",
        source: "Base · {label}",
        ko: "기본 · {label}",
    },
    Message {
        id: "inspector.conflict.chip",
        source: "Conflict",
        ko: "충돌",
    },
    Message {
        id: "inspector.conflict.could_not_read",
        source: "Could not read the conflict",
        ko: "충돌을 읽지 못했습니다",
    },
    Message {
        id: "inspector.conflict.count",
        source: "{n, plural, one {# conflict} other {# conflicts}}",
        ko: "충돌 {n}개",
    },
    Message {
        id: "inspector.conflict.loading",
        source: "Reading conflicts…",
        ko: "충돌 읽는 중…",
    },
    Message {
        id: "inspector.conflict.no_markers",
        source: "No conflict markers",
        ko: "충돌 표시가 없습니다",
    },
    Message {
        id: "inspector.conflict.no_markers_detail",
        source: "The file has no conflict markers left. Press Stage file above to mark it resolved.",
        ko: "파일에 충돌 표시가 더 이상 없습니다. 위의 파일 스테이지 버튼을 눌러 해결로 표시하세요.",
    },
    Message {
        id: "inspector.conflict.ours",
        source: "Ours · {label}",
        ko: "내 쪽 · {label}",
    },
    Message {
        id: "inspector.conflict.resolved",
        source: "Resolved",
        ko: "해결됨",
    },
    Message {
        id: "inspector.conflict.resolved_detail",
        source: "The resolved file was staged. Go back to Source Control.",
        ko: "해결된 파일을 스테이지했습니다. 소스 관리로 돌아가세요.",
    },
    Message {
        id: "inspector.conflict.resolved_title",
        source: "All conflicts resolved",
        ko: "모든 충돌 해결됨",
    },
    Message {
        id: "inspector.conflict.stage_file",
        source: "Stage file",
        ko: "파일 스테이지",
    },
    Message {
        id: "inspector.conflict.theirs",
        source: "Theirs · {label}",
        ko: "상대 쪽 · {label}",
    },
    Message {
        id: "inspector.conflict.title",
        source: "Conflict · {ours} ↔ {theirs}",
        ko: "충돌 · {ours} ↔ {theirs}",
    },
    Message {
        id: "inspector.debug.add_watch",
        source: "Add a watch expression",
        ko: "조사식 추가",
    },
    Message {
        id: "inspector.debug.breakpoints_empty",
        source: "No breakpoints: F9 on a line, or /debug break <line> if <expr>",
        ko: "중단점이 없습니다: 줄에서 F9, 또는 /debug break <line> if <expr>",
    },
    Message {
        id: "inspector.debug.caption",
        source: "Breakpoints: {count} · {adapter} · {phase}",
        ko: "중단점: {count} · {adapter} · {phase}",
    },
    Message {
        id: "inspector.debug.console_input",
        source: "Debug console input",
        ko: "디버그 콘솔 입력",
    },
    Message {
        id: "inspector.debug.console_placeholder",
        source: "Evaluate, or /watch /break /run",
        ko: "평가하거나 /watch /break /run 입력",
    },
    Message {
        id: "inspector.debug.continue",
        source: "Continue",
        ko: "계속",
    },
    Message {
        id: "inspector.debug.ended",
        source: " (ended)",
        ko: " (종료됨)",
    },
    Message {
        id: "inspector.debug.expand_var",
        source: "Expand {name}",
        ko: "{name} 펼치기",
    },
    Message {
        id: "inspector.debug.frame",
        source: "{name} at {path}:{line}",
        ko: "{name} 위치 {path}:{line}",
    },
    Message {
        id: "inspector.debug.hide_panel",
        source: "Hide the Debug panel",
        ko: "디버그 패널 숨기기",
    },
    Message {
        id: "inspector.debug.hint",
        source: "F5 continue · F10 over · F11 in · {shift}F11 out · {shift}F5 stop · /debug eval <expr>",
        ko: "F5 계속 · F10 건너뛰기 · F11 안으로 · {shift}F11 밖으로 · {shift}F5 중지 · /debug eval <expr>",
    },
    Message {
        id: "inspector.debug.loading_variables",
        source: "Loading variables",
        ko: "변수 불러오는 중",
    },
    Message {
        id: "inspector.debug.no_session",
        source: "No session",
        ko: "세션 없음",
    },
    Message {
        id: "inspector.debug.not_available",
        source: "not available",
        ko: "사용할 수 없음",
    },
    Message {
        id: "inspector.debug.open_breakpoint",
        source: "Open breakpoint {label}",
        ko: "중단점 {label} 열기",
    },
    Message {
        id: "inspector.debug.panel",
        source: "Debug",
        ko: "디버그",
    },
    Message {
        id: "inspector.debug.pause",
        source: "Pause",
        ko: "일시정지",
    },
    Message {
        id: "inspector.debug.paused",
        source: " (paused)",
        ko: " (일시정지)",
    },
    Message {
        id: "inspector.debug.phase.paused",
        source: "paused",
        ko: "일시정지",
    },
    Message {
        id: "inspector.debug.phase.running",
        source: "running",
        ko: "실행 중",
    },
    Message {
        id: "inspector.debug.phase.starting",
        source: "starting",
        ko: "시작 중",
    },
    Message {
        id: "inspector.debug.phase.stopped",
        source: "stopped",
        ko: "중지됨",
    },
    Message {
        id: "inspector.debug.remove_breakpoint",
        source: "Remove breakpoint {label}",
        ko: "중단점 {label} 제거",
    },
    Message {
        id: "inspector.debug.restart",
        source: "Restart the session",
        ko: "세션 다시 시작",
    },
    Message {
        id: "inspector.debug.scroll_down",
        source: "Scroll the list down",
        ko: "목록 아래로 스크롤",
    },
    Message {
        id: "inspector.debug.scroll_up",
        source: "Scroll the list up",
        ko: "목록 위로 스크롤",
    },
    Message {
        id: "inspector.debug.select_frame",
        source: "Select frame {label}",
        ko: "프레임 {label} 선택",
    },
    Message {
        id: "inspector.debug.select_thread",
        source: "Select thread {name}",
        ko: "스레드 {name} 선택",
    },
    Message {
        id: "inspector.debug.show_section",
        source: "Show {label}",
        ko: "{label} 보기",
    },
    Message {
        id: "inspector.debug.stack_paused",
        source: "The stack shows while the program is paused",
        ko: "프로그램이 일시정지된 동안 스택을 표시합니다",
    },
    Message {
        id: "inspector.debug.step_in",
        source: "Step into",
        ko: "안으로 들어가기",
    },
    Message {
        id: "inspector.debug.step_out",
        source: "Step out",
        ko: "밖으로 나가기",
    },
    Message {
        id: "inspector.debug.step_over",
        source: "Step over",
        ko: "건너뛰기",
    },
    Message {
        id: "inspector.debug.stop",
        source: "Stop debugging",
        ko: "디버깅 중지",
    },
    Message {
        id: "inspector.debug.stop_watching",
        source: "Stop watching {expr}",
        ko: "{expr} 조사 중지",
    },
    Message {
        id: "inspector.debug.switch_session",
        source: "Switch to debug session {label}",
        ko: "디버그 세션 {label, josa, 으로, 로} 전환",
    },
    Message {
        id: "inspector.debug.thread_name",
        source: "thread",
        ko: "스레드",
    },
    Message {
        id: "inspector.debug.threads_paused",
        source: "Threads show while the program is paused",
        ko: "프로그램이 일시정지된 동안 스레드를 표시합니다",
    },
    Message {
        id: "inspector.debug.var_line",
        source: "{disclosure} {name} = {value}",
        ko: "{disclosure} {name} = {value}",
    },
    Message {
        id: "inspector.debug.vars_paused",
        source: "Variables show while the program is paused",
        ko: "프로그램이 일시정지된 동안 변수를 표시합니다",
    },
    Message {
        id: "inspector.debug.watch_line",
        source: "{expr} = {value}",
        ko: "{expr} = {value}",
    },
    Message {
        id: "inspector.debug.watches_empty",
        source: "No watch expressions: + adds one",
        ko: "조사식이 없습니다: +로 추가",
    },
    Message {
        id: "inspector.diff.add_note",
        source: "Add note",
        ko: "노트 추가",
    },
    Message {
        id: "inspector.diff.add_review_note",
        source: "Add review note",
        ko: "검토 노트 추가",
    },
    Message {
        id: "inspector.diff.back",
        source: "Back to Source Control",
        ko: "소스 관리로 돌아가기",
    },
    Message {
        id: "inspector.diff.binary",
        source: "Binary file",
        ko: "바이너리 파일",
    },
    Message {
        id: "inspector.diff.binary_detail",
        source: "git reports the file as binary: there are no lines to show.",
        ko: "git이 이 파일을 바이너리로 보고합니다: 표시할 줄이 없습니다.",
    },
    Message {
        id: "inspector.diff.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "inspector.diff.change_count",
        source: "{n, plural, one {# change} other {# changes}}",
        ko: "변경 {n}개",
    },
    Message {
        id: "inspector.diff.could_not_read",
        source: "Could not read the diff",
        ko: "diff를 읽지 못했습니다",
    },
    Message {
        id: "inspector.diff.delete_note",
        source: "Delete note",
        ko: "노트 삭제",
    },
    Message {
        id: "inspector.diff.discard",
        source: "Discard",
        ko: "변경 버리기",
    },
    Message {
        id: "inspector.diff.draft_new",
        source: "Add note for the AI · line {n}",
        ko: "AI용 노트 추가 · {n}행",
    },
    Message {
        id: "inspector.diff.draft_old",
        source: "Add note for the AI · removed line {n}",
        ko: "AI용 노트 추가 · 제거된 {n}행",
    },
    Message {
        id: "inspector.diff.draft_range_new",
        source: "Add note for the AI · lines {a}–{b}",
        ko: "AI용 노트 추가 · {a}–{b}행",
    },
    Message {
        id: "inspector.diff.draft_range_old",
        source: "Add note for the AI · removed lines {a}–{b}",
        ko: "AI용 노트 추가 · 제거된 {a}–{b}행",
    },
    Message {
        id: "inspector.diff.edit_note",
        source: "Edit note",
        ko: "노트 편집",
    },
    Message {
        id: "inspector.diff.file_action",
        source: "{action} file",
        ko: "파일 {action}",
    },
    Message {
        id: "inspector.diff.fold",
        source: "⋯ {n, plural, one {# unchanged line} other {# unchanged lines}}",
        ko: "⋯ 변경 없는 줄 {n}개",
    },
    Message {
        id: "inspector.diff.full_file_off",
        source: "Show the whole file with unchanged lines folded",
        ko: "변경 없는 줄을 접고 전체 파일 보기",
    },
    Message {
        id: "inspector.diff.full_file_on",
        source: "Show only changed hunks",
        ko: "변경된 구간만 보기",
    },
    Message {
        id: "inspector.diff.loading",
        source: "Loading diff…",
        ko: "diff 불러오는 중…",
    },
    Message {
        id: "inspector.diff.next_change",
        source: "Next change (F7)",
        ko: "다음 변경 (F7)",
    },
    Message {
        id: "inspector.diff.no_changes",
        source: "No changes",
        ko: "변경 없음",
    },
    Message {
        id: "inspector.diff.no_changes_to_show",
        source: "No changes to show",
        ko: "표시할 변경이 없습니다",
    },
    Message {
        id: "inspector.diff.no_differences",
        source: "This file has no differences in this view.",
        ko: "이 보기에는 이 파일의 diff가 없습니다.",
    },
    Message {
        id: "inspector.diff.note_new",
        source: "Note · line {n}",
        ko: "노트 · {n}행",
    },
    Message {
        id: "inspector.diff.note_old",
        source: "Note · removed line {n}",
        ko: "노트 · 제거된 {n}행",
    },
    Message {
        id: "inspector.diff.note_placeholder",
        source: "Write a note",
        ko: "노트 입력",
    },
    Message {
        id: "inspector.diff.note_range_new",
        source: "Note · lines {a}–{b}",
        ko: "노트 · {a}–{b}행",
    },
    Message {
        id: "inspector.diff.note_range_old",
        source: "Note · removed lines {a}–{b}",
        ko: "노트 · 제거된 {a}–{b}행",
    },
    Message {
        id: "inspector.diff.note_review",
        source: "Review note",
        ko: "검토 노트",
    },
    Message {
        id: "inspector.diff.note_sent",
        source: " · Sent",
        ko: " · 전송됨",
    },
    Message {
        id: "inspector.diff.prev_change",
        source: "Previous change (Shift+F7)",
        ko: "이전 변경 (Shift+F7)",
    },
    Message {
        id: "inspector.diff.row_added",
        source: "Added: {text}",
        ko: "추가: {text}",
    },
    Message {
        id: "inspector.diff.row_blank",
        source: "Diff line",
        ko: "Diff 줄",
    },
    Message {
        id: "inspector.diff.row_context",
        source: "Unchanged: {text}",
        ko: "변경 없음: {text}",
    },
    Message {
        id: "inspector.diff.row_meta",
        source: "Diff note",
        ko: "Diff 안내",
    },
    Message {
        id: "inspector.diff.row_removed",
        source: "Removed: {text}",
        ko: "삭제: {text}",
    },
    Message {
        id: "inspector.diff.save_note",
        source: "Save",
        ko: "저장",
    },
    Message {
        id: "inspector.diff.stage",
        source: "Stage",
        ko: "스테이지",
    },
    Message {
        id: "inspector.diff.switch_inline",
        source: "Switch to inline diff",
        ko: "인라인 diff로 전환",
    },
    Message {
        id: "inspector.diff.switch_split",
        source: "Switch to side-by-side diff",
        ko: "나란히 diff로 전환",
    },
    Message {
        id: "inspector.diff.truncated",
        source: "Diff cut at 8 MB · hunk actions are off",
        ko: "diff가 8 MB에서 잘림 · 구간 작업 꺼짐",
    },
    Message {
        id: "inspector.diff.unstage",
        source: "Unstage",
        ko: "스테이지 해제",
    },
    Message {
        id: "inspector.diff.wrap_long",
        source: "Wrap long lines",
        ko: "긴 줄 바꿈",
    },
    Message {
        id: "inspector.diff.wrap_stop",
        source: "Stop wrapping long lines",
        ko: "긴 줄 바꿈 끄기",
    },
    Message {
        id: "inspector.editor.all",
        source: "All",
        ko: "모두",
    },
    Message {
        id: "inspector.editor.change_segment",
        source: "Change {label}",
        ko: "{label} 변경",
    },
    Message {
        id: "inspector.editor.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "inspector.editor.completions",
        source: "Completions",
        ko: "자동 완성",
    },
    Message {
        id: "inspector.editor.editor_status",
        source: "Editor status",
        ko: "편집기 상태",
    },
    Message {
        id: "inspector.editor.find",
        source: "Find",
        ko: "찾기",
    },
    Message {
        id: "inspector.editor.find_and_replace",
        source: "Find and replace",
        ko: "찾기 및 바꾸기",
    },
    Message {
        id: "inspector.editor.find_in_file",
        source: "Find in file",
        ko: "파일에서 찾기",
    },
    Message {
        id: "inspector.editor.fold_placeholder",
        source: "+-- {lines} lines: {first_line}",
        ko: "+-- {lines}행: {first_line}",
    },
    Message {
        id: "inspector.editor.footer",
        source: "Ln {line}, Col {col} · {eol} · {encoding} · {indent}",
        ko: "줄 {line}, 열 {col} · {eol} · {encoding} · {indent}",
    },
    Message {
        id: "inspector.editor.go_to_line",
        source: "Go to line",
        ko: "줄로 이동",
    },
    Message {
        id: "inspector.editor.go_to_problem",
        source: "Go to problem {n}",
        ko: "문제 {n, josa, 으로, 로} 이동",
    },
    Message {
        id: "inspector.editor.hover",
        source: "Hover",
        ko: "호버",
    },
    Message {
        id: "inspector.editor.indexing",
        source: "{server}: indexing…",
        ko: "{server}: 색인 중…",
    },
    Message {
        id: "inspector.editor.invalid",
        source: "invalid",
        ko: "잘못됨",
    },
    Message {
        id: "inspector.editor.line_col",
        source: "Ln {line}, Col {col}",
        ko: "줄 {line}, 열 {col}",
    },
    Message {
        id: "inspector.editor.match_case",
        source: "Match case",
        ko: "대소문자 구분",
    },
    Message {
        id: "inspector.editor.match_count",
        source: "{current} of {total}{plus}",
        ko: "{total}개 중 {current}개{plus}",
    },
    Message {
        id: "inspector.editor.new_name",
        source: "new name",
        ko: "새 이름",
    },
    Message {
        id: "inspector.editor.next_match",
        source: "Next match",
        ko: "다음 일치 항목",
    },
    Message {
        id: "inspector.editor.no_language_server",
        source: "no language server",
        ko: "언어 서버 없음",
    },
    Message {
        id: "inspector.editor.no_match",
        source: "no match",
        ko: "일치 항목 없음",
    },
    Message {
        id: "inspector.editor.no_problems",
        source: "No problems in this file",
        ko: "이 파일에 문제가 없습니다",
    },
    Message {
        id: "inspector.editor.picker_encoding",
        source: "Encoding",
        ko: "인코딩",
    },
    Message {
        id: "inspector.editor.picker_eol",
        source: "Line ending",
        ko: "줄 끝",
    },
    Message {
        id: "inspector.editor.picker_indent",
        source: "Indentation",
        ko: "들여쓰기",
    },
    Message {
        id: "inspector.editor.picker_option",
        source: "{title}: {label}",
        ko: "{title}: {label}",
    },
    Message {
        id: "inspector.editor.placeholder_goto",
        source: "line or line:column",
        ko: "줄 또는 줄:열",
    },
    Message {
        id: "inspector.editor.prev_match",
        source: "Previous match",
        ko: "이전 일치 항목",
    },
    Message {
        id: "inspector.editor.problems",
        source: "Problems",
        ko: "문제",
    },
    Message {
        id: "inspector.editor.problems_count",
        source: "Problems · {n}",
        ko: "문제 · {n}개",
    },
    Message {
        id: "inspector.editor.regular_expression",
        source: "Regular expression",
        ko: "정규식",
    },
    Message {
        id: "inspector.editor.rename_symbol",
        source: "Rename symbol",
        ko: "기호 이름 바꾸기",
    },
    Message {
        id: "inspector.editor.rename_to",
        source: "Rename to",
        ko: "이름 바꾸기",
    },
    Message {
        id: "inspector.editor.replace",
        source: "Replace",
        ko: "바꾸기",
    },
    Message {
        id: "inspector.editor.replace_all",
        source: "Replace all",
        ko: "모두 바꾸기",
    },
    Message {
        id: "inspector.editor.segment_status",
        source: "{label} status",
        ko: "{label} 상태",
    },
    Message {
        id: "inspector.editor.select_all_matches",
        source: "Select all matches as cursors",
        ko: "모든 일치 항목을 커서로 선택",
    },
    Message {
        id: "inspector.editor.toggle_problems",
        source: "Toggle problems list",
        ko: "문제 목록 전환",
    },
    Message {
        id: "inspector.editor.whole_word",
        source: "Whole word",
        ko: "단어 전체",
    },
    Message {
        id: "inspector.files.close_inspector",
        source: "Close inspector",
        ko: "인스펙터 닫기",
    },
    Message {
        id: "inspector.files.collapse_all",
        source: "Collapse All",
        ko: "모두 접기",
    },
    Message {
        id: "inspector.files.filter",
        source: "Filter files",
        ko: "파일 필터",
    },
    Message {
        id: "inspector.files.loading",
        source: "Loading workspace…",
        ko: "워크스페이스 불러오는 중…",
    },
    Message {
        id: "inspector.files.more_actions",
        source: "More Explorer Actions",
        ko: "탐색기 작업 더 보기",
    },
    Message {
        id: "inspector.files.new_file",
        source: "New file",
        ko: "새 파일",
    },
    Message {
        id: "inspector.files.new_file_name",
        source: "New file name",
        ko: "새 파일 이름",
    },
    Message {
        id: "inspector.files.new_folder",
        source: "New folder",
        ko: "새 폴더",
    },
    Message {
        id: "inspector.files.no_files",
        source: "No files in this workspace",
        ko: "이 워크스페이스에 파일이 없습니다",
    },
    Message {
        id: "inspector.files.no_matching",
        source: "No matching files",
        ko: "일치하는 파일이 없습니다",
    },
    Message {
        id: "inspector.files.refresh",
        source: "Refresh Explorer",
        ko: "탐색기 새로고침",
    },
    Message {
        id: "inspector.lsp.nothing",
        source: "Nothing to show",
        ko: "표시할 내용 없음",
    },
    Message {
        id: "inspector.lsp.signature_help",
        source: "Signature help",
        ko: "시그니처 도움말",
    },
    Message {
        id: "inspector.lsp.type_to_filter",
        source: "Type to filter",
        ko: "입력해서 필터",
    },
    Message {
        id: "inspector.notes.empty",
        source: "No notes yet",
        ko: "노트가 없습니다",
    },
    Message {
        id: "inspector.notes.hint",
        source: "New notes are saved in .lumen/notes",
        ko: "새 노트는 .lumen/notes에 저장됩니다",
    },
    Message {
        id: "inspector.notes.new",
        source: "New note",
        ko: "새 노트",
    },
    Message {
        id: "inspector.notes.split_off",
        source: "Split off",
        ko: "분할 끔",
    },
    Message {
        id: "inspector.notes.split_off_aria",
        source: "Turn off live preview split",
        ko: "실시간 미리보기 분할 끄기",
    },
    Message {
        id: "inspector.notes.split_on",
        source: "Split on",
        ko: "분할 켬",
    },
    Message {
        id: "inspector.notes.split_on_aria",
        source: "Turn on live preview split",
        ko: "실시간 미리보기 분할 켜기",
    },
    Message {
        id: "inspector.search.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "inspector.search.cancel_search",
        source: "Cancel search",
        ko: "검색 취소",
    },
    Message {
        id: "inspector.search.cancelled",
        source: "Search cancelled",
        ko: "검색 취소됨",
    },
    Message {
        id: "inspector.search.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "inspector.search.clear_search",
        source: "Clear search",
        ko: "검색어 지우기",
    },
    Message {
        id: "inspector.search.failed",
        source: "Search failed · {error}",
        ko: "검색 실패 · {error}",
    },
    Message {
        id: "inspector.search.idle",
        source: "Type to search the workspace",
        ko: "워크스페이스를 검색하려면 입력하세요",
    },
    Message {
        id: "inspector.search.match_case",
        source: "Match case",
        ko: "대소문자 구분",
    },
    Message {
        id: "inspector.search.match_whole_word",
        source: "Match whole word",
        ko: "단어 전체 일치",
    },
    Message {
        id: "inspector.search.no_matches",
        source: "No matches",
        ko: "일치 항목 없음",
    },
    Message {
        id: "inspector.search.preview",
        source: "Preview",
        ko: "미리보기",
    },
    Message {
        id: "inspector.search.preview_arrow",
        source: "→ {preview}",
        ko: "→ {preview}",
    },
    Message {
        id: "inspector.search.preview_replacements",
        source: "Preview replacements",
        ko: "바꾸기 미리보기",
    },
    Message {
        id: "inspector.search.replace",
        source: "Replace",
        ko: "바꾸기",
    },
    Message {
        id: "inspector.search.replace_all",
        source: "Replace all",
        ko: "모두 바꾸기",
    },
    Message {
        id: "inspector.search.replace_all_matches",
        source: "Replace all matches",
        ko: "일치 항목 모두 바꾸기",
    },
    Message {
        id: "inspector.search.replace_in_file",
        source: "Replace in file",
        ko: "파일에서 바꾸기",
    },
    Message {
        id: "inspector.search.replace_match",
        source: "Replace match",
        ko: "일치 항목 바꾸기",
    },
    Message {
        id: "inspector.search.searching",
        source: "Searching…",
        ko: "검색 중…",
    },
    Message {
        id: "inspector.search.toggle_replace",
        source: "Toggle replace",
        ko: "바꾸기 전환",
    },
    Message {
        id: "inspector.search.undo",
        source: "Undo",
        ko: "실행 취소",
    },
    Message {
        id: "inspector.search.undo_replacements",
        source: "Undo replacements",
        ko: "바꾸기 실행 취소",
    },
    Message {
        id: "inspector.search.use_regex",
        source: "Use regular expression",
        ko: "정규식 사용",
    },
    Message {
        id: "inspector.table.dimensions_unknown",
        source: "dimensions unknown",
        ko: "크기 알 수 없음",
    },
    Message {
        id: "inspector.table.extra_cols",
        source: " · {visible} of {total} columns",
        ko: " · {total}열 중 {visible}열",
    },
    Message {
        id: "inspector.table.failed",
        source: "Table view failed: {error}",
        ko: "표 보기 실패: {error}",
    },
    Message {
        id: "inspector.table.image_meta",
        source: "{format} image metadata",
        ko: "{format} 이미지 메타데이터",
    },
    Message {
        id: "inspector.table.image_title",
        source: "{format} image",
        ko: "{format} 이미지",
    },
    Message {
        id: "inspector.table.no_decoder",
        source: "Pixels are not decoded in this build (no image decoder is bundled for this format). Metadata is read from the file header.",
        ko: "이 빌드에는 이 형식의 이미지 디코더가 없어 픽셀을 디코딩하지 않습니다. 메타데이터는 파일 헤더에서 읽습니다.",
    },
    Message {
        id: "inspector.table.summary",
        source: "{cols, plural, one {# column} other {# columns}} · {rows, plural, one {# row} other {# rows}}{extra}{truncated}",
        ko: "열 {cols}개 · 행 {rows}개{extra}{truncated}",
    },
    Message {
        id: "inspector.table.title",
        source: "Table view",
        ko: "표 보기",
    },
    Message {
        id: "inspector.table.truncated",
        source: " · truncated",
        ko: " · 일부만 표시",
    },
    Message {
        id: "inspector.table.truncated_hint",
        source: "Showing the first {n} rows · toggle Raw for the whole file",
        ko: "처음 {n}행만 표시합니다 · 전체 파일은 원본으로 전환하세요",
    },
    Message {
        id: "inspector.tabs.breadcrumbs",
        source: "Breadcrumbs",
        ko: "현재 위치",
    },
    Message {
        id: "inspector.tabs.close_tab",
        source: "Close {title}",
        ko: "{title} 닫기",
    },
    Message {
        id: "inspector.tabs.empty_file",
        source: "Empty file",
        ko: "빈 파일",
    },
    Message {
        id: "inspector.tabs.focus_pane",
        source: "Focus {title} pane",
        ko: "{title} 창으로 포커스",
    },
    Message {
        id: "inspector.tabs.go_to_symbol",
        source: "Go to symbol",
        ko: "기호로 이동",
    },
    Message {
        id: "inspector.tabs.go_to_symbol_header",
        source: "Go to symbol · {query}{count}",
        ko: "기호로 이동 · {query}{count}",
    },
    Message {
        id: "inspector.tabs.line",
        source: "Line {n}",
        ko: "{n}행",
    },
    Message {
        id: "inspector.tabs.open_buffers",
        source: "Open buffers",
        ko: "열린 버퍼",
    },
    Message {
        id: "inspector.tabs.pinned",
        source: "pinned",
        ko: "고정됨",
    },
    Message {
        id: "inspector.tabs.scroll_sync_off",
        source: "Scroll sync off",
        ko: "스크롤 동기화 꺼짐",
    },
    Message {
        id: "inspector.tabs.scroll_sync_on",
        source: "Scroll sync on",
        ko: "스크롤 동기화 켜짐",
    },
    Message {
        id: "inspector.tabs.show_tab",
        source: "Show {title}",
        ko: "{title} 보기",
    },
    Message {
        id: "inspector.tabs.symbol_row_aria",
        source: "{label} · {detail}",
        ko: "{label} · {detail}",
    },
    Message {
        id: "inspector.tabs.sync",
        source: "Sync",
        ko: "동기화",
    },
    Message {
        id: "inspector.tabs.to_symbol",
        source: "Go to {label}",
        ko: "{label, josa, 으로, 로} 이동",
    },
    Message {
        id: "inspector.tabs.turn_scroll_sync_off",
        source: "Turn scroll sync off",
        ko: "스크롤 동기화 끄기",
    },
    Message {
        id: "inspector.tabs.turn_scroll_sync_on",
        source: "Turn scroll sync on",
        ko: "스크롤 동기화 켜기",
    },
    Message {
        id: "inspector.tabs.type_to_filter",
        source: "type to filter",
        ko: "입력해서 필터",
    },
    Message {
        id: "inspector.tabs.unsaved",
        source: " (unsaved)",
        ko: " (저장 안 됨)",
    },
    Message {
        id: "inspector.viewer.action.back",
        source: "Go back",
        ko: "뒤로 가기",
    },
    Message {
        id: "inspector.viewer.action.close",
        source: "Close the buffer",
        ko: "버퍼 닫기",
    },
    Message {
        id: "inspector.viewer.action.leave",
        source: "Leave edit mode",
        ko: "편집 나가기",
    },
    Message {
        id: "inspector.viewer.action.open_path",
        source: "Open {path}",
        ko: "{path} 열기",
    },
    Message {
        id: "inspector.viewer.back",
        source: "Back",
        ko: "뒤로",
    },
    Message {
        id: "inspector.viewer.back_to_files",
        source: "Back to files",
        ko: "파일로 돌아가기",
    },
    Message {
        id: "inspector.viewer.binary_hex",
        source: " · binary hex",
        ko: " · 바이너리 16진수",
    },
    Message {
        id: "inspector.viewer.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "inspector.viewer.changed_on_disk",
        source: "{file} changed on disk since you opened it.",
        ko: "연 뒤로 디스크에서 {file, josa, 이, 가} 바뀌었습니다.",
    },
    Message {
        id: "inspector.viewer.code",
        source: "Code",
        ko: "코드",
    },
    Message {
        id: "inspector.viewer.copy",
        source: "Copy",
        ko: "복사",
    },
    Message {
        id: "inspector.viewer.copy_file",
        source: "Copy file",
        ko: "파일 복사",
    },
    Message {
        id: "inspector.viewer.diag",
        source: " · {n} diag",
        ko: " · 진단 {n}",
    },
    Message {
        id: "inspector.viewer.discard",
        source: "Discard",
        ko: "변경 버리기",
    },
    Message {
        id: "inspector.viewer.edit",
        source: "Edit",
        ko: "편집",
    },
    Message {
        id: "inspector.viewer.edit_file",
        source: "Edit file",
        ko: "파일 편집",
    },
    Message {
        id: "inspector.viewer.editing",
        source: "Editing · {note}",
        ko: "편집 중 · {note}",
    },
    Message {
        id: "inspector.viewer.empty_file",
        source: "Empty file",
        ko: "빈 파일",
    },
    Message {
        id: "inspector.viewer.enclosing",
        source: "Enclosing {kind} {name}",
        ko: "둘러싼 {kind} {name}",
    },
    Message {
        id: "inspector.viewer.file_saved",
        source: "File saved",
        ko: "파일 저장됨",
    },
    Message {
        id: "inspector.viewer.find_in_file",
        source: "Find in file",
        ko: "파일에서 찾기",
    },
    Message {
        id: "inspector.viewer.fold_line",
        source: "Fold line {n}",
        ko: "{n}행 접기",
    },
    Message {
        id: "inspector.viewer.hits",
        source: " hits",
        ko: "건 일치",
    },
    Message {
        id: "inspector.viewer.image_actual",
        source: "1:1",
        ko: "1:1",
    },
    Message {
        id: "inspector.viewer.image_checker",
        source: "Checker",
        ko: "체크무늬",
    },
    Message {
        id: "inspector.viewer.image_copy",
        source: "Copy",
        ko: "복사",
    },
    Message {
        id: "inspector.viewer.image_fit",
        source: "Fit",
        ko: "맞춤",
    },
    Message {
        id: "inspector.viewer.image_fit_meta",
        source: " · Fit {percent}% · {size}",
        ko: " · 맞춤 {percent}% · {size}",
    },
    Message {
        id: "inspector.viewer.image_next",
        source: "Next",
        ko: "다음",
    },
    Message {
        id: "inspector.viewer.image_pause",
        source: "Pause",
        ko: "일시정지",
    },
    Message {
        id: "inspector.viewer.image_play",
        source: "Play",
        ko: "재생",
    },
    Message {
        id: "inspector.viewer.image_prev",
        source: "Prev",
        ko: "이전",
    },
    Message {
        id: "inspector.viewer.image_preview",
        source: "Image preview",
        ko: "이미지 미리보기",
    },
    Message {
        id: "inspector.viewer.image_rotate",
        source: "Rotate",
        ko: "회전",
    },
    Message {
        id: "inspector.viewer.image_zoom_in",
        source: "Zoom in",
        ko: "확대",
    },
    Message {
        id: "inspector.viewer.image_zoom_meta",
        source: " · {percent}% · {size}",
        ko: " · {percent}% · {size}",
    },
    Message {
        id: "inspector.viewer.keep_editing",
        source: "Keep editing",
        ko: "계속 편집",
    },
    Message {
        id: "inspector.viewer.line_n",
        source: "line {n}",
        ko: "{n}행",
    },
    Message {
        id: "inspector.viewer.meta_lines",
        source: "{n, plural, one {# line} other {# lines}} · {size}",
        ko: "{n}줄 · {size}",
    },
    Message {
        id: "inspector.viewer.overwrite",
        source: "Overwrite",
        ko: "덮어쓰기",
    },
    Message {
        id: "inspector.viewer.preview",
        source: "Preview",
        ko: "미리보기",
    },
    Message {
        id: "inspector.viewer.preview_markdown",
        source: "Preview Markdown",
        ko: "마크다운 미리보기",
    },
    Message {
        id: "inspector.viewer.preview_truncated_hex",
        source: "Preview truncated: hex of the first bytes of {size}.",
        ko: "미리보기 일부만 표시: {size}의 앞부분 바이트 16진수입니다.",
    },
    Message {
        id: "inspector.viewer.preview_truncated_lines",
        source: "Preview truncated: first {lines} lines of {size}.",
        ko: "미리보기 일부만 표시: {size}의 처음 {lines}행입니다.",
    },
    Message {
        id: "inspector.viewer.raw",
        source: "Raw",
        ko: "원본",
    },
    Message {
        id: "inspector.viewer.read_only_binary",
        source: "Read-only · binary",
        ko: "읽기 전용 · 바이너리",
    },
    Message {
        id: "inspector.viewer.read_only_generated",
        source: "Read-only · generated",
        ko: "읽기 전용 · 생성됨",
    },
    Message {
        id: "inspector.viewer.read_only_large",
        source: "Read-only · large file",
        ko: "읽기 전용 · 큰 파일",
    },
    Message {
        id: "inspector.viewer.reload",
        source: "Reload",
        ko: "다시 불러오기",
    },
    Message {
        id: "inspector.viewer.reload_file",
        source: "Reload file",
        ko: "파일 다시 불러오기",
    },
    Message {
        id: "inspector.viewer.restore",
        source: "Restore",
        ko: "복원",
    },
    Message {
        id: "inspector.viewer.restore_width",
        source: "Restore inspector width",
        ko: "인스펙터 너비 복원",
    },
    Message {
        id: "inspector.viewer.save",
        source: "Save",
        ko: "저장",
    },
    Message {
        id: "inspector.viewer.save_file",
        source: "Save file",
        ko: "파일 저장",
    },
    Message {
        id: "inspector.viewer.saved",
        source: "Saved",
        ko: "저장됨",
    },
    Message {
        id: "inspector.viewer.search_line",
        source: " · /{query}/ {n}{hits}",
        ko: " · /{query}/ {n}{hits}",
    },
    Message {
        id: "inspector.viewer.select_line",
        source: "Select line {n}",
        ko: "{n}행 선택",
    },
    Message {
        id: "inspector.viewer.show_as_table",
        source: "Show as table",
        ko: "표로 보기",
    },
    Message {
        id: "inspector.viewer.show_raw",
        source: "Show raw text",
        ko: "원본 텍스트 보기",
    },
    Message {
        id: "inspector.viewer.show_source",
        source: "Show source",
        ko: "소스 보기",
    },
    Message {
        id: "inspector.viewer.source",
        source: "Source",
        ko: "소스",
    },
    Message {
        id: "inspector.viewer.split_preview",
        source: "Split preview",
        ko: "분할 미리보기",
    },
    Message {
        id: "inspector.viewer.table",
        source: "Table",
        ko: "표",
    },
    Message {
        id: "inspector.viewer.toggle_breakpoint",
        source: "Toggle breakpoint on line {n}",
        ko: "{n}행 중단점 전환",
    },
    Message {
        id: "inspector.viewer.truncated",
        source: " · truncated",
        ko: " · 일부만 표시",
    },
    Message {
        id: "inspector.viewer.unfold_lines",
        source: "Unfold {n} lines",
        ko: "{n}행 펼치기",
    },
    Message {
        id: "inspector.viewer.unsaved_changes",
        source: "Unsaved changes",
        ko: "저장하지 않은 변경",
    },
    Message {
        id: "inspector.viewer.unsaved_changes_in",
        source: "Unsaved changes in {file}. Save before you {action}?",
        ko: "{file}에 저장하지 않은 변경이 있습니다. {action} 전에 저장할까요?",
    },
    Message {
        id: "inspector.viewer.widen",
        source: "Widen",
        ko: "넓히기",
    },
    Message {
        id: "inspector.viewer.widen_inspector",
        source: "Widen inspector",
        ko: "인스펙터 넓히기",
    },
    Message {
        id: "newws.add_repo",
        source: "Add a project",
        ko: "프로젝트 추가",
    },
    Message {
        id: "newws.advanced",
        source: "Advanced",
        ko: "고급",
    },
    Message {
        id: "newws.base",
        source: "Base branch",
        ko: "기준 브랜치",
    },
    Message {
        id: "newws.base_choose",
        source: "Base branch · ↑↓ to choose from {count}",
        ko: "기준 브랜치 · ↑↓ {count}개 중 선택",
    },
    Message {
        id: "newws.base_choose_short",
        source: "Base branch · ↑↓ {count}",
        ko: "기준 브랜치 · ↑↓ {count}",
    },
    Message {
        id: "newws.base_count",
        source: "↑↓ {count}",
        ko: "↑↓ {count}",
    },
    Message {
        id: "newws.base_default",
        source: "Project default",
        ko: "프로젝트 기본값",
    },
    Message {
        id: "newws.branch",
        source: "Branch",
        ko: "브랜치",
    },
    Message {
        id: "newws.branch_auto",
        source: "Auto",
        ko: "자동",
    },
    Message {
        id: "newws.cancel_setup",
        source: "Cancel setup",
        ko: "설정 취소",
    },
    Message {
        id: "newws.cancelling",
        source: "Cancelling…",
        ko: "취소 중…",
    },
    Message {
        id: "newws.create",
        source: "Create",
        ko: "만들기",
    },
    Message {
        id: "newws.create_from",
        source: "Create from",
        ko: "만들 기준",
    },
    Message {
        id: "newws.creating",
        source: "Creating…",
        ko: "만드는 중…",
    },
    Message {
        id: "newws.creating_title",
        source: "Creating workspace",
        ko: "워크스페이스 만드는 중",
    },
    Message {
        id: "newws.description",
        source: "Create a git worktree with its own branch.",
        ko: "자체 브랜치가 있는 git 워크트리를 만듭니다.",
    },
    Message {
        id: "newws.fetch",
        source: "Fetch",
        ko: "가져오기",
    },
    Message {
        id: "newws.link_label",
        source: "Issue or PR",
        ko: "이슈 또는 PR",
    },
    Message {
        id: "newws.link_placeholder",
        source: "#42 or issue/PR URL",
        ko: "#42 또는 이슈/PR URL",
    },
    Message {
        id: "newws.looking_up",
        source: "Looking up on the forge…",
        ko: "포지에서 찾는 중…",
    },
    Message {
        id: "newws.more",
        source: "More options",
        ko: "옵션 더 보기",
    },
    Message {
        id: "newws.name",
        source: "Name",
        ko: "이름",
    },
    Message {
        id: "newws.name_placeholder",
        source: "feature-name",
        ko: "기능-이름",
    },
    Message {
        id: "newws.optional",
        source: "[Optional]",
        ko: "[선택]",
    },
    Message {
        id: "newws.preview_branch",
        source: "Branch {branch} · {destination}",
        ko: "브랜치 {branch} · {destination}",
    },
    Message {
        id: "newws.preview_prompt",
        source: "Enter a name to see where the worktree goes",
        ko: "이름을 입력하면 워크트리 위치가 표시됩니다",
    },
    Message {
        id: "newws.prompt",
        source: "Prompt (optional)",
        ko: "프롬프트 (선택)",
    },
    Message {
        id: "newws.prompt_placeholder",
        source: "What should the agent work on?",
        ko: "에이전트가 무슨 작업을 할까요?",
    },
    Message {
        id: "newws.prompt_short",
        source: "Prompt",
        ko: "프롬프트",
    },
    Message {
        id: "newws.queue_empty",
        source: "Runs after creation, in order · no prompts queued",
        ko: "생성 후 순서대로 실행 · 대기 중인 프롬프트 없음",
    },
    Message {
        id: "newws.queue_label",
        source: "Prompt queue",
        ko: "프롬프트 대기열",
    },
    Message {
        id: "newws.queue_placeholder",
        source: "Type a prompt, press Enter to queue it",
        ko: "프롬프트를 입력하고 Enter로 대기열에 추가",
    },
    Message {
        id: "newws.queue_summary",
        source: "{n} queued · {list}",
        ko: "{n}개 대기 중 · {list}",
    },
    Message {
        id: "newws.queued_count",
        source: "{n} queued",
        ko: "{n}개 대기",
    },
    Message {
        id: "newws.repositories",
        source: "‹ › {count} repositories",
        ko: "‹ › 저장소 {count}개",
    },
    Message {
        id: "newws.repository",
        source: "Repository",
        ko: "저장소",
    },
    Message {
        id: "newws.run_setup",
        source: "Run setup",
        ko: "설정 실행",
    },
    Message {
        id: "newws.setup_copy",
        source: "copy {files} listed from .worktreeinclude",
        ko: "{files}개 항목을 .worktreeinclude에서 복사",
    },
    Message {
        id: "newws.setup_globs",
        source: "{n, plural, one {copy # include glob} other {copy # include globs}}",
        ko: "포함 글롭 {n}개 복사",
    },
    Message {
        id: "newws.setup_hooks",
        source: "{hooks, plural, one {run # hook on on_worktree_created} other {run # hooks on on_worktree_created}}",
        ko: "on_worktree_created에서 훅 {hooks}개 실행",
    },
    Message {
        id: "newws.setup_include",
        source: "copy {n} from .worktreeinclude",
        ko: ".worktreeinclude에서 {n}개 복사",
    },
    Message {
        id: "newws.setup_none",
        source: "Nothing to set up: no .worktreeinclude entries or trusted hooks",
        ko: "설정할 작업이 없습니다: .worktreeinclude 항목이나 신뢰한 훅이 없습니다",
    },
    Message {
        id: "newws.setup_none_all",
        source: "Nothing to set up: no includes, hooks or repository setup script",
        ko: "설정할 작업 없음: 포함 항목, 훅, 저장소 설정 스크립트 없음",
    },
    Message {
        id: "newws.setup_output",
        source: "Setup output",
        ko: "설정 출력",
    },
    Message {
        id: "newws.setup_script_trusted",
        source: "run repository setup script",
        ko: "저장소 설정 스크립트 실행",
    },
    Message {
        id: "newws.setup_script_untrusted",
        source: "repository setup script (not trusted)",
        ko: "저장소 설정 스크립트 (신뢰 안 함)",
    },
    Message {
        id: "newws.sparse",
        source: "Sparse checkout · {name}",
        ko: "스파스 체크아웃 · {name}",
    },
    Message {
        id: "newws.sparse_choose",
        source: "Sparse checkout · {name} (‹ › to choose)",
        ko: "스파스 체크아웃 · {name} (‹ › 선택)",
    },
    Message {
        id: "newws.sparse_preset",
        source: "Sparse checkout preset",
        ko: "스파스 체크아웃 프리셋",
    },
    Message {
        id: "newws.tab_link",
        source: "Issue or PR",
        ko: "이슈 또는 PR",
    },
    Message {
        id: "newws.tab_name",
        source: "Name",
        ko: "이름",
    },
    Message {
        id: "newws.title",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "newws.waiting_output",
        source: "Waiting for output…",
        ko: "출력 기다리는 중…",
    },
    Message {
        id: "onboarding.approval.ask.desc",
        source: "Approve each tool call",
        ko: "각 도구 호출을 승인합니다",
    },
    Message {
        id: "onboarding.approval.ask.title",
        source: "Ask before tools run",
        ko: "도구 실행 전에 묻기",
    },
    Message {
        id: "onboarding.approval.auto.desc",
        source: "The agent runs tools without asking",
        ko: "에이전트가 묻지 않고 도구를 실행합니다",
    },
    Message {
        id: "onboarding.approval.auto.title",
        source: "Run tools automatically",
        ko: "도구 자동 실행",
    },
    Message {
        id: "onboarding.approval.deny.desc",
        source: "The agent may only reply with text",
        ko: "에이전트는 텍스트만 응답합니다",
    },
    Message {
        id: "onboarding.approval.deny.title",
        source: "Block tool calls",
        ko: "도구 호출 차단",
    },
    Message {
        id: "onboarding.approval.subtitle",
        source: "Choose how tool calls are handled. Change it later in Settings.",
        ko: "에이전트의 도구 호출을 처리할 방식을 정하세요. 나중에 설정에서 바꿀 수 있습니다.",
    },
    Message {
        id: "onboarding.approval.title",
        source: "Choose approval mode",
        ko: "승인 모드 선택",
    },
    Message {
        id: "onboarding.back",
        source: "Back",
        ko: "이전",
    },
    Message {
        id: "onboarding.env_name",
        source: "{label}: {name}",
        ko: "{label}: {name}",
    },
    Message {
        id: "onboarding.finish",
        source: "Finish",
        ko: "완료",
    },
    Message {
        id: "onboarding.folder.current",
        source: "{label}: {path}",
        ko: "{label}: {path}",
    },
    Message {
        id: "onboarding.folder.current_label",
        source: "Current folder",
        ko: "현재 폴더",
    },
    Message {
        id: "onboarding.folder.path_label",
        source: "Folder path",
        ko: "폴더 경로",
    },
    Message {
        id: "onboarding.folder.placeholder",
        source: "Path to a folder",
        ko: "폴더 경로를 입력하세요",
    },
    Message {
        id: "onboarding.folder.subtitle",
        source: "Pick the workspace folder. Notes save in its .lumen/notes folder.",
        ko: "Lumen이 작업할 폴더를 선택하세요. 노트는 그 폴더의 .lumen/notes에 저장됩니다.",
    },
    Message {
        id: "onboarding.folder.title",
        source: "Open a folder",
        ko: "폴더 열기",
    },
    Message {
        id: "onboarding.next",
        source: "Next",
        ko: "다음",
    },
    Message {
        id: "onboarding.open_folder",
        source: "Open folder",
        ko: "폴더 열기",
    },
    Message {
        id: "onboarding.provider.env_hint",
        source: "Set OPENGATEWAY_API_KEY in your environment or ~/.omp/agent/.env",
        ko: "환경 변수 또는 ~/.omp/agent/.env에 OPENGATEWAY_API_KEY를 설정하세요",
    },
    Message {
        id: "onboarding.provider.environment",
        source: "Environment",
        ko: "환경 변수",
    },
    Message {
        id: "onboarding.provider.key_needed",
        source: "API key needed",
        ko: "API 키가 필요합니다",
    },
    Message {
        id: "onboarding.provider.label",
        source: "Provider",
        ko: "제공자",
    },
    Message {
        id: "onboarding.provider.model",
        source: "Model",
        ko: "모델",
    },
    Message {
        id: "onboarding.provider.open_settings",
        source: "Open provider settings",
        ko: "제공자 설정 열기",
    },
    Message {
        id: "onboarding.provider.ready",
        source: "Provider is ready",
        ko: "제공자를 사용할 수 있습니다",
    },
    Message {
        id: "onboarding.provider.subtitle",
        source: "Check that your model provider has what it needs before you start.",
        ko: "Lumen은 선택한 모델 제공자를 사용합니다. 시작하기 전에 필요한 설정이 갖춰졌는지 확인하세요.",
    },
    Message {
        id: "onboarding.provider.title",
        source: "Connect a provider",
        ko: "제공자 연결",
    },
    Message {
        id: "onboarding.skip",
        source: "Skip",
        ko: "건너뛰기",
    },
    Message {
        id: "onboarding.step",
        source: "Step {current} of {total}",
        ko: "{current} / {total} 단계",
    },
    Message {
        id: "onboarding.welcome.bullet_chat",
        source: "Chat with your coding agent in the center pane",
        ko: "가운데 창에서 코딩 에이전트와 대화합니다",
    },
    Message {
        id: "onboarding.welcome.bullet_edit",
        source: "Edit files and preview Markdown notes in the inspector",
        ko: "인스펙터에서 파일을 편집하고 마크다운 노트를 미리 봅니다",
    },
    Message {
        id: "onboarding.welcome.bullet_privacy",
        source: "Telemetry stays off; only the provider you choose is contacted",
        ko: "원격 측정은 사용하지 않으며 선택한 제공자와만 통신합니다",
    },
    Message {
        id: "onboarding.welcome.subtitle",
        source: "Chat with an agent, edit files, and keep notes beside your code.",
        ko: "로컬 코딩 워크스페이스입니다. 에이전트와 대화하고 파일을 편집하며 코드 옆에 노트를 남기세요.",
    },
    Message {
        id: "onboarding.welcome.title",
        source: "Welcome to Lumen",
        ko: "Lumen에 오신 것을 환영합니다",
    },
    Message {
        id: "overlay.action.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "overlay.action.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "overlay.action.delete",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "overlay.action.discard",
        source: "Discard changes",
        ko: "변경 사항 버리기",
    },
    Message {
        id: "overlay.action.remove",
        source: "Remove",
        ko: "제거",
    },
    Message {
        id: "overlay.action.save",
        source: "Save",
        ko: "저장",
    },
    Message {
        id: "overlay.confirm.close_pinned.body",
        source: "This tab is pinned. Are you sure you want to close it?",
        ko: "이 탭은 고정되어 있습니다. 정말 닫으시겠습니까?",
    },
    Message {
        id: "overlay.confirm.close_pinned.title",
        source: "Close pinned tab?",
        ko: "고정된 탭을 닫으시겠습니까?",
    },
    Message {
        id: "overlay.confirm.delete_session.body",
        source: "“{title}” and its transcript will be removed from this window. This cannot be undone.",
        ko: "‘{title}’ 세션과 그 대화 내용이 이 창에서 제거됩니다. 되돌릴 수 없습니다.",
    },
    Message {
        id: "overlay.confirm.delete_session.title",
        source: "Delete session?",
        ko: "세션을 삭제할까요?",
    },
    Message {
        id: "overlay.confirm.delete_workspace.body",
        source: "“{name}” will be removed from Lumen’s workspace list. Its folder at {path} stays on disk.",
        ko: "‘{name}’ 워크스페이스가 Lumen 목록에서 제거됩니다. {path} 폴더는 디스크에 남습니다.",
    },
    Message {
        id: "overlay.confirm.delete_workspace.title",
        source: "Remove workspace?",
        ko: "워크스페이스를 제거할까요?",
    },
    Message {
        id: "overlay.confirm.delete_workspace.warning",
        source: "Files stay on disk; only the workspace entry is removed",
        ko: "파일은 디스크에 남고 워크스페이스 항목만 제거됩니다",
    },
    Message {
        id: "overlay.confirm.discard.body",
        source: "{path} will reload from disk and your unsaved edits cannot be recovered.",
        ko: "{path, josa, 이, 가} 디스크에서 다시 로드되며 저장하지 않은 편집 내용은 복구할 수 없습니다.",
    },
    Message {
        id: "overlay.confirm.discard.title",
        source: "Discard unsaved changes?",
        ko: "저장되지 않은 변경 사항을 버릴까요?",
    },
    Message {
        id: "overlay.confirm.dont_ask",
        source: "Don't ask again",
        ko: "다시 묻지 않기",
    },
    Message {
        id: "overlay.confirm.rename_empty",
        source: "Enter a title.",
        ko: "제목을 입력하세요.",
    },
    Message {
        id: "overlay.confirm.rename_label",
        source: "Title",
        ko: "제목",
    },
    Message {
        id: "overlay.confirm.rename_placeholder",
        source: "Session title",
        ko: "세션 제목",
    },
    Message {
        id: "overlay.confirm.rename_session.body",
        source: "Choose a short title for this session.",
        ko: "이 세션에 짧은 제목을 입력하세요.",
    },
    Message {
        id: "overlay.confirm.rename_session.title",
        source: "Rename session",
        ko: "세션 이름 바꾸기",
    },
    Message {
        id: "overlay.confirm.rename_workspace.body",
        source: "This display title is shown only in Lumen. The folder and branch keep their names.",
        ko: "이 표시 이름은 Lumen에서만 보입니다. 폴더와 브랜치는 이름을 유지합니다.",
    },
    Message {
        id: "overlay.confirm.rename_workspace.title",
        source: "Rename workspace",
        ko: "워크스페이스 이름 바꾸기",
    },
    Message {
        id: "overlay.details.color",
        source: "Colour",
        ko: "색상",
    },
    Message {
        id: "overlay.details.color_none",
        source: "None",
        ko: "없음",
    },
    Message {
        id: "overlay.details.description",
        source: "Give this workspace a custom label. It only changes how the workspace appears in the list; the folder and branch keep their names.",
        ko: "이 워크스페이스에 사용자 지정 이름을 지정합니다. 목록에 표시되는 이름만 바뀌고 폴더와 브랜치는 그대로입니다.",
    },
    Message {
        id: "overlay.details.display_name",
        source: "Display Name",
        ko: "표시 이름",
    },
    Message {
        id: "overlay.details.footer",
        source: "Changes apply without restarting.",
        ko: "다시 시작하지 않아도 변경 사항이 적용됩니다.",
    },
    Message {
        id: "overlay.details.name_helper",
        source: "Leave blank to use the folder name.",
        ko: "비워 두면 폴더 이름을 사용합니다.",
    },
    Message {
        id: "overlay.details.name_placeholder",
        source: "Use the folder name",
        ko: "폴더 이름 사용",
    },
    Message {
        id: "overlay.details.notes",
        source: "Notes",
        ko: "메모",
    },
    Message {
        id: "overlay.details.notes_placeholder",
        source: "Notes about this workspace",
        ko: "이 워크스페이스에 대한 메모",
    },
    Message {
        id: "overlay.details.title",
        source: "Workspace details",
        ko: "워크스페이스 세부 정보",
    },
    Message {
        id: "overlay.details.workspace",
        source: "Workspace",
        ko: "워크스페이스",
    },
    Message {
        id: "overlay.discard.nothing_to_discard",
        source: "There are no unsaved changes to discard.",
        ko: "버릴 저장되지 않은 변경 사항이 없습니다.",
    },
    Message {
        id: "overlay.export.characters",
        source: "{count} characters",
        ko: "문자 {count}개",
    },
    Message {
        id: "overlay.export.confirm",
        source: "Export Markdown",
        ko: "마크다운 내보내기",
    },
    Message {
        id: "overlay.export.messages",
        source: "{count} messages",
        ko: "메시지 {count}개",
    },
    Message {
        id: "overlay.export.no_session",
        source: "There is no session to export.",
        ko: "내보낼 세션이 없습니다.",
    },
    Message {
        id: "overlay.export.note",
        source: "Writes a Markdown transcript under Lumen’s exports folder. Your workspace stays untouched.",
        ko: "Lumen 내보내기 폴더에 마크다운 대화록을 작성합니다. 워크스페이스는 변경되지 않습니다.",
    },
    Message {
        id: "overlay.export.title",
        source: "Export session",
        ko: "세션 내보내기",
    },
    Message {
        id: "overlay.feature.back",
        source: "Back",
        ko: "뒤로",
    },
    Message {
        id: "overlay.feature.close",
        source: "Close feature gallery",
        ko: "기능 갤러리 닫기",
    },
    Message {
        id: "overlay.feature.continue",
        source: "Continue",
        ko: "계속",
    },
    Message {
        id: "overlay.feature.done",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "overlay.feature.footer",
        source: "Reopen any time from the command palette.",
        ko: "명령 팔레트에서 언제든 다시 열 수 있습니다.",
    },
    Message {
        id: "overlay.feature.preview.task1",
        source: "Set up project hooks",
        ko: "프로젝트 훅 설정",
    },
    Message {
        id: "overlay.feature.preview.task2",
        source: "Fix session reconnect race",
        ko: "세션 재연결 경합 수정",
    },
    Message {
        id: "overlay.feature.preview.task3",
        source: "Speed up CI checks",
        ko: "CI 검사 속도 향상",
    },
    Message {
        id: "overlay.feature.rail",
        source: "Workflows",
        ko: "워크플로",
    },
    Message {
        id: "overlay.feature.step",
        source: "{current} of {total}",
        ko: "{total}개 중 {current}",
    },
    Message {
        id: "overlay.feature.title",
        source: "Explore Lumen",
        ko: "Lumen 살펴보기",
    },
    Message {
        id: "overlay.notify.backend",
        source: "{platform} · {backend}",
        ko: "{platform} · {backend}",
    },
    Message {
        id: "overlay.notify.blocked",
        source: "Desktop notifications are paused",
        ko: "데스크톱 알림이 일시정지되었습니다",
    },
    Message {
        id: "overlay.notify.disabled_now",
        source: "Notifications are now off.",
        ko: "알림이 꺼졌습니다.",
    },
    Message {
        id: "overlay.notify.enabled_now",
        source: "Notifications are now on.",
        ko: "알림이 켜졌습니다.",
    },
    Message {
        id: "overlay.notify.off",
        source: "Notifications are off",
        ko: "알림이 꺼져 있습니다",
    },
    Message {
        id: "overlay.notify.off_body",
        source: "Turn notifications on to get desktop banners, inbox entries and completion toasts.",
        ko: "데스크톱 배너, 받은편지함 항목, 완료 토스트를 받으려면 알림을 켜세요.",
    },
    Message {
        id: "overlay.notify.on",
        source: "Notifications are enabled",
        ko: "알림이 켜져 있습니다",
    },
    Message {
        id: "overlay.notify.open_settings",
        source: "Open settings",
        ko: "설정 열기",
    },
    Message {
        id: "overlay.notify.send_test",
        source: "Send test",
        ko: "테스트 보내기",
    },
    Message {
        id: "overlay.notify.title",
        source: "Notifications",
        ko: "알림",
    },
    Message {
        id: "overlay.notify.turn_off",
        source: "Turn off",
        ko: "끄기",
    },
    Message {
        id: "overlay.notify.turn_on",
        source: "Turn on",
        ko: "켜기",
    },
    Message {
        id: "overlay.notify.unsupported",
        source: "Desktop notifications are not available",
        ko: "데스크톱 알림을 사용할 수 없습니다",
    },
    Message {
        id: "overlay.paste.body",
        source: "This paste has {chars} characters across {lines} lines. Insert it into the message or save it as a file first.",
        ko: "이 붙여넣기는 {lines}줄에 {chars}자입니다. 메시지에 삽입하거나 먼저 파일로 저장하세요.",
    },
    Message {
        id: "overlay.paste.insert",
        source: "Insert text",
        ko: "텍스트 삽입",
    },
    Message {
        id: "overlay.paste.note",
        source: "Saving writes the text to a file in Lumen’s data folder and inserts its path.",
        ko: "저장하면 Lumen 데이터 폴더의 파일에 텍스트를 쓰고 그 경로를 삽입합니다.",
    },
    Message {
        id: "overlay.paste.save",
        source: "Save to file",
        ko: "파일로 저장",
    },
    Message {
        id: "overlay.paste.save_failed",
        source: "Could not save the paste: {err}",
        ko: "붙여넣기를 저장할 수 없습니다: {err}",
    },
    Message {
        id: "overlay.paste.saved",
        source: "Saved pasted text to {path}",
        ko: "붙여넣은 텍스트를 {path}에 저장했습니다",
    },
    Message {
        id: "overlay.paste.title",
        source: "Paste large text?",
        ko: "큰 텍스트를 붙여넣을까요?",
    },
    Message {
        id: "overlay.sheet.close",
        source: "Close shortcuts",
        ko: "단축키 닫기",
    },
    Message {
        id: "overlay.sheet.empty",
        source: "No shortcuts match this filter.",
        ko: "이 필터와 일치하는 단축키가 없습니다.",
    },
    Message {
        id: "overlay.sheet.hint",
        source: "Esc Close  ·  Tab Category  ·  ↑↓ Scroll  ·  ⌘/ Toggle",
        ko: "Esc 닫기  ·  Tab 범주  ·  ↑↓ 스크롤  ·  ⌘/ 전환",
    },
    Message {
        id: "overlay.sheet.search",
        source: "Search shortcuts",
        ko: "단축키 검색",
    },
    Message {
        id: "overlay.sheet.search_placeholder",
        source: "Filter shortcuts…",
        ko: "단축키 필터…",
    },
    Message {
        id: "overlay.sheet.title",
        source: "Keyboard shortcuts",
        ko: "키보드 단축키",
    },
    Message {
        id: "overlay.sheet.unassigned",
        source: "Not bound",
        ko: "할당되지 않음",
    },
    Message {
        id: "overlay.trust.body",
        source: "Files in this workspace can run commands on app events or start MCP servers. Review them before allowing them to run.",
        ko: "이 워크스페이스의 파일은 앱 이벤트에서 명령을 실행하거나 MCP 서버를 시작할 수 있습니다. 실행을 허용하기 전에 검토하세요.",
    },
    Message {
        id: "overlay.trust.cancel",
        source: "Not now",
        ko: "나중에",
    },
    Message {
        id: "overlay.trust.failed",
        source: "Could not save trust: {err}",
        ko: "신뢰를 저장할 수 없습니다: {err}",
    },
    Message {
        id: "overlay.trust.hint",
        source: "Change later from Settings",
        ko: "나중에 설정에서 변경",
    },
    Message {
        id: "overlay.trust.hooks",
        source: "Workspace hooks",
        ko: "워크스페이스 훅",
    },
    Message {
        id: "overlay.trust.mcp",
        source: "MCP servers",
        ko: "MCP 서버",
    },
    Message {
        id: "overlay.trust.more_files",
        source: "+{count} more files",
        ko: "파일 {count}개 더 있음",
    },
    Message {
        id: "overlay.trust.nothing_pending",
        source: "Nothing in this workspace is waiting for a trust decision.",
        ko: "이 워크스페이스에 신뢰 결정을 기다리는 항목이 없습니다.",
    },
    Message {
        id: "overlay.trust.title",
        source: "Trust this workspace?",
        ko: "이 워크스페이스를 신뢰할까요?",
    },
    Message {
        id: "overlay.trust.trust",
        source: "Trust project",
        ko: "프로젝트 신뢰",
    },
    Message {
        id: "overlay.trust.trusted",
        source: "Trusted this workspace’s files.",
        ko: "이 워크스페이스의 파일을 신뢰했습니다.",
    },
    Message {
        id: "overlay.update.available_heading",
        source: "Update available: {latest}",
        ko: "업데이트 있음: {latest}",
    },
    Message {
        id: "overlay.update.body",
        source: "You are on {current}. Release {latest} is available from the configured feed.",
        ko: "현재 버전은 {current}입니다. 설정된 피드에서 릴리스 {latest, josa, 을, 를} 사용할 수 있습니다.",
    },
    Message {
        id: "overlay.update.check_again",
        source: "Check again",
        ko: "다시 확인",
    },
    Message {
        id: "overlay.update.checking",
        source: "Checking for updates…",
        ko: "업데이트 확인 중…",
    },
    Message {
        id: "overlay.update.checking_body",
        source: "The configured feed is being read in the background.",
        ko: "구성된 피드를 백그라운드에서 읽고 있습니다.",
    },
    Message {
        id: "overlay.update.could_not_open",
        source: "Could not open the release page.",
        ko: "릴리스 페이지를 열 수 없습니다.",
    },
    Message {
        id: "overlay.update.failed_heading",
        source: "Update check failed",
        ko: "업데이트 확인 실패",
    },
    Message {
        id: "overlay.update.idle",
        source: "Update channel ready",
        ko: "업데이트 채널 준비됨",
    },
    Message {
        id: "overlay.update.idle_body",
        source: "Run a check to read the configured release feed.",
        ko: "확인을 실행해 구성된 릴리스 피드를 읽으세요.",
    },
    Message {
        id: "overlay.update.no_channel",
        source: "No update channel configured",
        ko: "업데이트 채널이 설정되지 않았습니다",
    },
    Message {
        id: "overlay.update.no_channel_body",
        source: "Set a releases URL in Settings → About to check for new versions.",
        ko: "새 버전을 확인하려면 설정 → 정보에서 릴리스 URL을 설정하세요.",
    },
    Message {
        id: "overlay.update.opened_browser",
        source: "Opened the release page in your browser.",
        ko: "브라우저에서 릴리스 페이지를 열었습니다.",
    },
    Message {
        id: "overlay.update.release_notes",
        source: "Release notes",
        ko: "릴리스 노트",
    },
    Message {
        id: "overlay.update.title",
        source: "Updates",
        ko: "업데이트",
    },
    Message {
        id: "overlay.update.up_to_date",
        source: "You’re on the latest version",
        ko: "최신 버전입니다",
    },
    Message {
        id: "overlay.update.up_to_date_body",
        source: "The feed reports {latest} as the newest release.",
        ko: "피드는 {latest, josa, 을, 를} 최신 릴리스로 보고합니다.",
    },
    Message {
        id: "overlay.whatsnew.item1.body",
        source: "Press Cmd+/ to open the keyboard shortcut sheet and search or filter every binding.",
        ko: "Cmd+/ 단축키로 키보드 단축키 시트를 열고 모든 바인딩을 검색하거나 필터링합니다.",
    },
    Message {
        id: "overlay.whatsnew.item1.title",
        source: "Shortcuts at a glance",
        ko: "단축키 한눈에 보기",
    },
    Message {
        id: "overlay.whatsnew.item2.body",
        source: "Explore workspaces, tasks, agents, the workbench and review in one built-in tour from the palette.",
        ko: "팔레트에서 내장 둘러보기로 워크스페이스, 작업, 에이전트, 워크벤치, 리뷰를 살펴봅니다.",
    },
    Message {
        id: "overlay.whatsnew.item2.title",
        source: "A feature gallery",
        ko: "기능 갤러리",
    },
    Message {
        id: "overlay.whatsnew.item3.body",
        source: "Workspace hooks and MCP servers wait for one trust decision with the files shown before anything runs.",
        ko: "워크스페이스 훅과 MCP 서버는 실행 전에 파일을 보여 주고 신뢰 여부를 한 번만 확인합니다.",
    },
    Message {
        id: "overlay.whatsnew.item3.title",
        source: "Trust with a clear preview",
        ko: "명확한 미리보기로 신뢰",
    },
    Message {
        id: "overlay.whatsnew.item4.body",
        source: "Very long pastes open a review card so you can insert them or save them as a file.",
        ko: "매우 긴 붙여넣기는 검토 카드를 열어 삽입하거나 파일로 저장할 수 있습니다.",
    },
    Message {
        id: "overlay.whatsnew.item4.title",
        source: "Large pastes stay tidy",
        ko: "큰 붙여넣기 정리",
    },
    Message {
        id: "overlay.whatsnew.subtitle",
        source: "Version {version} highlights",
        ko: "버전 {version} 주요 기능",
    },
    Message {
        id: "overlay.whatsnew.title",
        source: "What’s new in Lumen",
        ko: "Lumen의 새로운 기능",
    },
    Message {
        id: "overlay.whatsnew.tour",
        source: "Show product tour",
        ko: "둘러보기 열기",
    },
    Message {
        id: "overlays.back_to_chat",
        source: "Back to chat",
        ko: "채팅으로 돌아가기",
    },
    Message {
        id: "overlays.back_to_files",
        source: "Back to files",
        ko: "파일로 돌아가기",
    },
    Message {
        id: "overlays.change_effort",
        source: "Change reasoning effort",
        ko: "추론 강도 변경",
    },
    Message {
        id: "overlays.change_mode",
        source: "Change harness mode",
        ko: "하네스 모드 변경",
    },
    Message {
        id: "overlays.change_model",
        source: "Change model",
        ko: "모델 변경",
    },
    Message {
        id: "overlays.cleanup_workspaces",
        source: "Clean up workspaces",
        ko: "워크스페이스 정리",
    },
    Message {
        id: "overlays.close_find",
        source: "Close find",
        ko: "찾기 닫기",
    },
    Message {
        id: "overlays.close_inspector",
        source: "Close inspector",
        ko: "인스펙터 닫기",
    },
    Message {
        id: "overlays.close_split",
        source: "Close split",
        ko: "분할 닫기",
    },
    Message {
        id: "overlays.close_split_pane",
        source: "Close split pane",
        ko: "분할 창 닫기",
    },
    Message {
        id: "overlays.close_subagent",
        source: "Close subagent details",
        ko: "서브에이전트 세부 정보 닫기",
    },
    Message {
        id: "overlays.close_tab",
        source: "Close tab",
        ko: "탭 닫기",
    },
    Message {
        id: "overlays.copy_code",
        source: "Copy code",
        ko: "코드 복사",
    },
    Message {
        id: "overlays.copy_file",
        source: "Copy file",
        ko: "파일 복사",
    },
    Message {
        id: "overlays.copy_message",
        source: "Copy message",
        ko: "메시지 복사",
    },
    Message {
        id: "overlays.copy_terminal",
        source: "Copy terminal output",
        ko: "터미널 출력 복사",
    },
    Message {
        id: "overlays.dismiss_subagent",
        source: "Dismiss subagent details",
        ko: "서브에이전트 세부 정보 닫기",
    },
    Message {
        id: "overlays.drag_resize",
        source: "Drag to resize",
        ko: "끌어서 크기 조절",
    },
    Message {
        id: "overlays.drag_resize_split",
        source: "Drag to resize split",
        ko: "끌어서 분할 크기 조절",
    },
    Message {
        id: "overlays.edit_file",
        source: "Edit file",
        ko: "파일 편집",
    },
    Message {
        id: "overlays.edit_resend",
        source: "Edit and resend",
        ko: "편집 후 다시 보내기",
    },
    Message {
        id: "overlays.file_saved",
        source: "File saved",
        ko: "파일 저장됨",
    },
    Message {
        id: "overlays.find_in_chat",
        source: "Find in chat",
        ko: "채팅에서 찾기",
    },
    Message {
        id: "overlays.find_in_file_key",
        source: "Find in file ({shortcut})",
        ko: "파일에서 찾기 ({shortcut})",
    },
    Message {
        id: "overlays.fork_response",
        source: "Fork from this response",
        ko: "이 응답에서 포크",
    },
    Message {
        id: "overlays.inbox",
        source: "Inbox",
        ko: "받은편지함",
    },
    Message {
        id: "overlays.jump_latest",
        source: "Jump to latest",
        ko: "최신으로 이동",
    },
    Message {
        id: "overlays.launch_agent",
        source: "Launch agent",
        ko: "에이전트 실행",
    },
    Message {
        id: "overlays.listening_ports",
        source: "Listening ports in your workspaces",
        ko: "워크스페이스의 수신 포트",
    },
    Message {
        id: "overlays.more_tabs",
        source: "More tabs",
        ko: "탭 더 보기",
    },
    Message {
        id: "overlays.new_session_key",
        source: "New session ({shortcut})",
        ko: "새 세션 ({shortcut})",
    },
    Message {
        id: "overlays.new_tab",
        source: "New tab",
        ko: "새 탭",
    },
    Message {
        id: "overlays.new_workspace",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "overlays.next_match",
        source: "Next match",
        ko: "다음 일치 항목",
    },
    Message {
        id: "overlays.preview_markdown",
        source: "Preview Markdown",
        ko: "마크다운 미리보기",
    },
    Message {
        id: "overlays.previous_match",
        source: "Previous match",
        ko: "이전 일치 항목",
    },
    Message {
        id: "overlays.quick_commands",
        source: "Quick commands",
        ko: "빠른 명령",
    },
    Message {
        id: "overlays.refresh_explorer",
        source: "Refresh Explorer",
        ko: "탐색기 새로고침",
    },
    Message {
        id: "overlays.reload_file",
        source: "Reload file",
        ko: "파일 다시 불러오기",
    },
    Message {
        id: "overlays.reply",
        source: "Reply",
        ko: "답장",
    },
    Message {
        id: "overlays.restart_terminal",
        source: "Restart terminal",
        ko: "터미널 다시 시작",
    },
    Message {
        id: "overlays.retry_response",
        source: "Retry from this response",
        ko: "이 응답부터 다시 시도",
    },
    Message {
        id: "overlays.rewind",
        source: "Rewind to here",
        ko: "여기로 되돌리기",
    },
    Message {
        id: "overlays.save_file",
        source: "Save file",
        ko: "파일 저장",
    },
    Message {
        id: "overlays.search_sessions",
        source: "Search sessions",
        ko: "세션 검색",
    },
    Message {
        id: "overlays.send",
        source: "Send",
        ko: "보내기",
    },
    Message {
        id: "overlays.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "overlays.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "overlays.show_files",
        source: "Show workspace files",
        ko: "워크스페이스 파일 보기",
    },
    Message {
        id: "overlays.show_pet",
        source: "Show or hide the pet",
        ko: "펫 보이기/숨기기",
    },
    Message {
        id: "overlays.show_source",
        source: "Show source",
        ko: "소스 보기",
    },
    Message {
        id: "overlays.split_terminal",
        source: "Split with terminal",
        ko: "터미널로 분할",
    },
    Message {
        id: "overlays.stop_agent",
        source: "Stop the agent",
        ko: "에이전트 중지",
    },
    Message {
        id: "overlays.stop_subagent",
        source: "Stop subagent",
        ko: "서브에이전트 중지",
    },
    Message {
        id: "overlays.switch_tab",
        source: "Switch Tab",
        ko: "탭 전환",
    },
    Message {
        id: "overlays.switch_tabs",
        source: "Switch tabs",
        ko: "탭 전환",
    },
    Message {
        id: "overlays.terminal",
        source: "Terminal",
        ko: "터미널",
    },
    Message {
        id: "overlays.toggle_inspector_key",
        source: "Toggle inspector ({shortcut})",
        ko: "인스펙터 전환 ({shortcut})",
    },
    Message {
        id: "overlays.toggle_inspector_width",
        source: "Toggle inspector width",
        ko: "인스펙터 너비 전환",
    },
    Message {
        id: "overlays.toggle_sidebar_key",
        source: "Toggle sidebar ({shortcut})",
        ko: "사이드바 전환 ({shortcut})",
    },
    Message {
        id: "overlays.toggle_split",
        source: "Toggle split orientation",
        ko: "분할 방향 전환",
    },
    Message {
        id: "overlays.tooltip_in_folder",
        source: "In {folder}: {path}",
        ko: "{folder} 안: {path}",
    },
    Message {
        id: "overlays.tooltip_session_detail",
        source: "{messages} messages · click to open",
        ko: "메시지 {messages}개 · 눌러서 열기",
    },
    Message {
        id: "overlays.unwrap_lines",
        source: "Disable line wrap",
        ko: "줄 바꿈 끄기",
    },
    Message {
        id: "overlays.usage",
        source: "Tokens and spend in this app so far",
        ko: "지금까지 이 앱의 토큰과 지출",
    },
    Message {
        id: "overlays.wrap_lines",
        source: "Wrap lines",
        ko: "줄 바꿈",
    },
    Message {
        id: "pages.close",
        source: "Close {page}",
        ko: "{page} 닫기",
    },
    Message {
        id: "pages.esc_closes",
        source: "Esc closes",
        ko: "Esc로 닫기",
    },
    Message {
        id: "picker.account.label",
        source: "Account: {name}",
        ko: "계정: {name}",
    },
    Message {
        id: "picker.account.label_count",
        source: "Account: {name} ({count})",
        ko: "계정: {name} ({count})",
    },
    Message {
        id: "picker.account.switch_aria",
        source: "Switch account profile, active {name}",
        ko: "계정 프로필 전환, 활성 {name}",
    },
    Message {
        id: "picker.agents",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "picker.close",
        source: "Close picker",
        ko: "선택 창 닫기",
    },
    Message {
        id: "picker.context.more",
        source: "… {n} more rows",
        ko: "… {n}개 더 있음",
    },
    Message {
        id: "picker.context.row_aria",
        source: "{label}: {value}",
        ko: "{label}: {value}",
    },
    Message {
        id: "picker.empty.commands",
        source: "No commands match this search.",
        ko: "이 검색과 일치하는 명령이 없습니다.",
    },
    Message {
        id: "picker.empty.files",
        source: "No matching files.",
        ko: "일치하는 파일이 없습니다.",
    },
    Message {
        id: "picker.empty.jump",
        source: "Nothing matches this search.",
        ko: "검색과 일치하는 항목이 없습니다.",
    },
    Message {
        id: "picker.empty.loading",
        source: "Loading files...",
        ko: "파일 불러오는 중…",
    },
    Message {
        id: "picker.empty.models",
        source: "No models match your search.",
        ko: "검색과 일치하는 모델이 없습니다.",
    },
    Message {
        id: "picker.filter.all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "picker.filter.issues",
        source: "Issues",
        ko: "이슈",
    },
    Message {
        id: "picker.filter.prs",
        source: "PRs",
        ko: "PR",
    },
    Message {
        id: "picker.filter.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "picker.filter.tabs",
        source: "Tabs",
        ko: "탭",
    },
    Message {
        id: "picker.filter.workspaces",
        source: "Workspaces",
        ko: "워크스페이스",
    },
    Message {
        id: "picker.hint.full",
        source: "↑↓ select · Enter {verb} · Esc close",
        ko: "↑↓ 선택 · Enter {verb} · Esc 닫기",
    },
    Message {
        id: "picker.hint.mid",
        source: "↑↓ Enter {verb} · Esc",
        ko: "↑↓ Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.min",
        source: "Enter {verb} · Esc",
        ko: "Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.no_matches",
        source: "No matches · Esc",
        ko: "일치 항목 없음 · Esc",
    },
    Message {
        id: "picker.hint.no_matches_close",
        source: "No matches · Esc close",
        ko: "일치 항목 없음 · Esc 닫기",
    },
    Message {
        id: "picker.hint.position_full",
        source: "{position}/{total} · ↑↓ select · Enter {verb} · Esc close",
        ko: "{position}/{total} · ↑↓ 선택 · Enter {verb} · Esc 닫기",
    },
    Message {
        id: "picker.hint.position_mid",
        source: "{position}/{total} · ↑↓ Enter {verb} · Esc",
        ko: "{position}/{total} · ↑↓ Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.position_min",
        source: "{position}/{total} · Enter {verb} · Esc",
        ko: "{position}/{total} · Enter {verb} · Esc",
    },
    Message {
        id: "picker.jump.current",
        source: "Current",
        ko: "현재",
    },
    Message {
        id: "picker.key.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "picker.key.filter",
        source: "Filter",
        ko: "필터",
    },
    Message {
        id: "picker.key.move",
        source: "Move",
        ko: "이동",
    },
    Message {
        id: "picker.key.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "picker.listbox.no_results",
        source: "{title}, no results",
        ko: "{title}, 결과 없음",
    },
    Message {
        id: "picker.listbox.results",
        source: "{title}, {n, plural, one {1 result} other {# results}}",
        ko: "{title}, 결과 {n}개",
    },
    Message {
        id: "picker.mode.build",
        source: "Build",
        ko: "빌드",
    },
    Message {
        id: "picker.mode.build_desc",
        source: "Asks before edits and commands",
        ko: "편집과 명령 전에 승인 요청",
    },
    Message {
        id: "picker.mode.full",
        source: "Full access",
        ko: "전체 권한",
    },
    Message {
        id: "picker.mode.full_desc",
        source: "No prompts, whole disk",
        ko: "승인 없이 디스크 전체",
    },
    Message {
        id: "picker.mode.plan",
        source: "Plan",
        ko: "계획",
    },
    Message {
        id: "picker.mode.plan_desc",
        source: "Read-only, plans before editing",
        ko: "읽기 전용, 편집 전에 계획 제안",
    },
    Message {
        id: "picker.model.agent",
        source: " · agent",
        ko: " · 에이전트",
    },
    Message {
        id: "picker.placeholder.commands",
        source: "Search commands…",
        ko: "명령 검색…",
    },
    Message {
        id: "picker.placeholder.jump",
        source: "Search sessions and workspaces…",
        ko: "세션과 워크스페이스 검색…",
    },
    Message {
        id: "picker.placeholder.models",
        source: "Search models…",
        ko: "모델 검색…",
    },
    Message {
        id: "picker.placeholder.quick",
        source: "Go to file (or #symbol)...",
        ko: "파일로 이동 (또는 #기호)…",
    },
    Message {
        id: "picker.section.issues",
        source: "Issues",
        ko: "이슈",
    },
    Message {
        id: "picker.section.prs",
        source: "Pull requests",
        ko: "풀 리퀘스트",
    },
    Message {
        id: "picker.section.recent_workspaces",
        source: "Recent workspaces",
        ko: "최근 워크스페이스",
    },
    Message {
        id: "picker.section.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "picker.section.tabs",
        source: "Tabs",
        ko: "탭",
    },
    Message {
        id: "picker.section.workspaces",
        source: "Workspaces",
        ko: "워크스페이스",
    },
    Message {
        id: "picker.title.commands",
        source: "Commands",
        ko: "명령",
    },
    Message {
        id: "picker.title.context",
        source: "Context",
        ko: "컨텍스트",
    },
    Message {
        id: "picker.title.efforts",
        source: "Reasoning effort",
        ko: "추론 강도",
    },
    Message {
        id: "picker.title.jump",
        source: "Jump",
        ko: "이동",
    },
    Message {
        id: "picker.title.models",
        source: "Models",
        ko: "모델",
    },
    Message {
        id: "picker.title.modes",
        source: "Harness mode",
        ko: "하네스 모드",
    },
    Message {
        id: "picker.title.quick",
        source: "Go to file",
        ko: "파일로 이동",
    },
    Message {
        id: "picker.verb.choose",
        source: "choose",
        ko: "선택",
    },
    Message {
        id: "picker.verb.open",
        source: "open",
        ko: "열기",
    },
    Message {
        id: "picker.verb.run",
        source: "run",
        ko: "실행",
    },
    Message {
        id: "plugins.cap.agent_launch.desc",
        source: "Start and resume agents in your workspace",
        ko: "작업 공간에서 에이전트를 시작하고 재개합니다",
    },
    Message {
        id: "plugins.cap.agent_launch.title",
        source: "Launch agents",
        ko: "에이전트 실행",
    },
    Message {
        id: "plugins.cap.agent_read.desc",
        source: "List your agents and be told when an agent's status changes",
        ko: "에이전트 목록을 보고 상태 변경 알림을 받습니다",
    },
    Message {
        id: "plugins.cap.agent_read.title",
        source: "Read agents",
        ko: "에이전트 읽기",
    },
    Message {
        id: "plugins.cap.appearance_write.desc",
        source: "Publish and select application, editor and terminal colors",
        ko: "앱, 편집기, 터미널 색상을 게시하고 선택합니다",
    },
    Message {
        id: "plugins.cap.appearance_write.title",
        source: "Change appearance",
        ko: "모양 변경",
    },
    Message {
        id: "plugins.cap.automation_read.desc",
        source: "Read your automations: names, prompts, agents and schedules",
        ko: "자동화의 이름, 프롬프트, 에이전트, 일정을 읽습니다",
    },
    Message {
        id: "plugins.cap.automation_read.title",
        source: "Read automations",
        ko: "자동화 읽기",
    },
    Message {
        id: "plugins.cap.automation_write.desc",
        source: "Create, change and delete automations that start agents on a schedule",
        ko: "일정에 따라 에이전트를 시작하는 자동화를 만들고, 바꾸고, 삭제합니다",
    },
    Message {
        id: "plugins.cap.automation_write.title",
        source: "Change automations",
        ko: "자동화 변경",
    },
    Message {
        id: "plugins.cap.fs_read.desc",
        source: "Read files in the folders listed below",
        ko: "아래 나열된 폴더의 파일을 읽습니다",
    },
    Message {
        id: "plugins.cap.fs_read.title",
        source: "Read files",
        ko: "파일 읽기",
    },
    Message {
        id: "plugins.cap.fs_write.desc",
        source: "Create, change and delete files in the folders listed below",
        ko: "아래 나열된 폴더의 파일을 만들고, 바꾸고, 삭제합니다",
    },
    Message {
        id: "plugins.cap.fs_write.title",
        source: "Write files",
        ko: "파일 쓰기",
    },
    Message {
        id: "plugins.cap.history_read.desc",
        source: "Read the list of your past agent sessions (titles, agent, times and counts; never the conversation)",
        ko: "지난 에이전트 세션 목록(제목, 에이전트, 시간, 개수)을 읽습니다. 대화 내용은 읽지 않습니다",
    },
    Message {
        id: "plugins.cap.history_read.title",
        source: "Read session history",
        ko: "세션 기록 읽기",
    },
    Message {
        id: "plugins.cap.net_fetch.desc",
        source: "Make web requests to the hosts listed below (never to private or local addresses)",
        ko: "아래 나열된 호스트로 웹 요청을 보냅니다 (사설·로컬 주소는 제외)",
    },
    Message {
        id: "plugins.cap.net_fetch.title",
        source: "Network access",
        ko: "네트워크 접근",
    },
    Message {
        id: "plugins.cap.notifications_show.desc",
        source: "Show desktop notifications labeled with the plugin name",
        ko: "플러그인 이름이 붙은 데스크톱 알림을 표시합니다",
    },
    Message {
        id: "plugins.cap.notifications_show.title",
        source: "Notifications",
        ko: "알림",
    },
    Message {
        id: "plugins.cap.process_spawn.desc",
        source: "Run the programs listed below on your computer, without a shell",
        ko: "아래 나열된 프로그램을 셸 없이 내 컴퓨터에서 실행합니다",
    },
    Message {
        id: "plugins.cap.process_spawn.title",
        source: "Run programs",
        ko: "프로그램 실행",
    },
    Message {
        id: "plugins.cap.secrets_own.desc",
        source: "Store and read secrets in the plugin's own private file",
        ko: "플러그인 전용 비공개 파일에 비밀 값을 저장하고 읽습니다",
    },
    Message {
        id: "plugins.cap.secrets_own.title",
        source: "Own secrets",
        ko: "자체 비밀 값",
    },
    Message {
        id: "plugins.cap.settings_own.desc",
        source: "Read and change the plugin's own settings",
        ko: "플러그인 자체 설정을 읽고 바꿉니다",
    },
    Message {
        id: "plugins.cap.settings_own.title",
        source: "Own settings",
        ko: "자체 설정",
    },
    Message {
        id: "plugins.cap.storage_own.desc",
        source: "Store data in the plugin's own storage folder",
        ko: "플러그인 전용 저장 폴더에 데이터를 저장합니다",
    },
    Message {
        id: "plugins.cap.storage_own.title",
        source: "Own storage",
        ko: "자체 저장소",
    },
    Message {
        id: "plugins.cap.terminal_read.desc",
        source: "Read the output of your terminals",
        ko: "터미널 출력을 읽습니다",
    },
    Message {
        id: "plugins.cap.terminal_read.title",
        source: "Read terminals",
        ko: "터미널 읽기",
    },
    Message {
        id: "plugins.cap.terminal_send.desc",
        source: "Open terminals and type and run commands in them",
        ko: "터미널을 열고 명령을 입력해 실행합니다",
    },
    Message {
        id: "plugins.cap.terminal_send.title",
        source: "Send to terminals",
        ko: "터미널로 보내기",
    },
    Message {
        id: "plugins.cap.workspace_read.desc",
        source: "Read the open workspace (folder name, branch, terminals) and be told when it changes",
        ko: "열린 작업 공간(폴더 이름, 브랜치, 터미널)을 읽고 변경 알림을 받습니다",
    },
    Message {
        id: "plugins.cap.workspace_read.title",
        source: "Read workspace",
        ko: "작업 공간 읽기",
    },
    Message {
        id: "plugins.cap.workspace_write.desc",
        source: "Open files, focus terminals and run Lumen commands in your workspace",
        ko: "작업 공간에서 파일을 열고, 터미널에 포커스를 두고, Lumen 명령을 실행합니다",
    },
    Message {
        id: "plugins.cap.workspace_write.title",
        source: "Control workspace",
        ko: "작업 공간 제어",
    },
    Message {
        id: "plugins.consent.adds",
        source: "Adds: {list}",
        ko: "추가 항목: {list}",
    },
    Message {
        id: "plugins.consent.allow",
        source: "Allow",
        ko: "허용",
    },
    Message {
        id: "plugins.consent.no_permissions",
        source: "Permissions: none",
        ko: "권한: 없음",
    },
    Message {
        id: "plugins.consent.permissions",
        source: "Permissions:",
        ko: "권한:",
    },
    Message {
        id: "plugins.consent.title",
        source: "Allow {name}?",
        ko: "{name} 허용할까요?",
    },
    Message {
        id: "plugins.consent.title_changed",
        source: "{name} changed: allow again?",
        ko: "{name} 변경됨: 다시 허용할까요?",
    },
    Message {
        id: "plugins.detail.activity",
        source: "Recent activity",
        ko: "최근 활동",
    },
    Message {
        id: "plugins.detail.activity_desc",
        source: "Every permission decision is written to the audit log.",
        ko: "모든 권한 결정은 감사 로그에 기록됩니다.",
    },
    Message {
        id: "plugins.detail.adds",
        source: "Adds",
        ko: "추가 항목",
    },
    Message {
        id: "plugins.detail.allowed",
        source: "Allowed",
        ko: "허용됨",
    },
    Message {
        id: "plugins.detail.check_updates",
        source: "Check for updates",
        ko: "업데이트 확인",
    },
    Message {
        id: "plugins.detail.empty_value",
        source: "Not set",
        ko: "설정 안 됨",
    },
    Message {
        id: "plugins.detail.execution",
        source: "Execution",
        ko: "실행 방식",
    },
    Message {
        id: "plugins.detail.no_activity",
        source: "No activity yet",
        ko: "아직 활동 없음",
    },
    Message {
        id: "plugins.detail.no_permissions",
        source: "None: this plugin asks for no permissions",
        ko: "없음: 이 플러그인은 권한을 요청하지 않습니다",
    },
    Message {
        id: "plugins.detail.not_allowed",
        source: "Not allowed yet",
        ko: "아직 허용되지 않음",
    },
    Message {
        id: "plugins.detail.off",
        source: "Off",
        ko: "끔",
    },
    Message {
        id: "plugins.detail.on",
        source: "On",
        ko: "켬",
    },
    Message {
        id: "plugins.detail.open",
        source: "Open {title}",
        ko: "{title} 열기",
    },
    Message {
        id: "plugins.detail.open_panels",
        source: "Panels and pages",
        ko: "패널 및 페이지",
    },
    Message {
        id: "plugins.detail.permissions",
        source: "Permissions",
        ko: "권한",
    },
    Message {
        id: "plugins.detail.permissions_desc",
        source: "What the plugin may ask Lumen to do. They are allowed together.",
        ko: "플러그인이 Lumen에 요청할 수 있는 일입니다. 함께 허용됩니다.",
    },
    Message {
        id: "plugins.detail.process",
        source: "Process",
        ko: "프로세스",
    },
    Message {
        id: "plugins.detail.process_failed",
        source: "Stopped: {error}",
        ko: "중지됨: {error}",
    },
    Message {
        id: "plugins.detail.process_idle",
        source: "Not started yet",
        ko: "아직 시작되지 않음",
    },
    Message {
        id: "plugins.detail.process_running",
        source: "Running",
        ko: "실행 중",
    },
    Message {
        id: "plugins.detail.remove",
        source: "Remove",
        ko: "제거",
    },
    Message {
        id: "plugins.detail.remove_desc",
        source: "Deletes the plugin, its stored data and its permissions.",
        ko: "플러그인과 저장된 데이터, 권한을 삭제합니다.",
    },
    Message {
        id: "plugins.detail.review",
        source: "Review permissions",
        ko: "권한 검토",
    },
    Message {
        id: "plugins.detail.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "plugins.detail.settings_desc",
        source: "Values this plugin reads.",
        ko: "이 플러그인이 읽는 값입니다.",
    },
    Message {
        id: "plugins.detail.source",
        source: "Source",
        ko: "출처",
    },
    Message {
        id: "plugins.detail.source_line",
        source: "{kind}: {origin}",
        ko: "{kind}: {origin}",
    },
    Message {
        id: "plugins.detail.source_local",
        source: "Not installed by Lumen: a folder in the workspace or the plugins folder",
        ko: "Lumen이 설치한 것이 아님: 작업 공간 또는 플러그인 폴더의 폴더",
    },
    Message {
        id: "plugins.detail.update",
        source: "Update",
        ko: "업데이트",
    },
    Message {
        id: "plugins.detail.updates",
        source: "Updates",
        ko: "업데이트",
    },
    Message {
        id: "plugins.detail.updates_desc",
        source: "Compare with where the plugin was installed from. An update needs your consent again.",
        ko: "설치한 출처와 비교합니다. 업데이트하면 다시 동의해야 합니다.",
    },
    Message {
        id: "plugins.detail.withdraw",
        source: "Withdraw consent",
        ko: "동의 철회",
    },
    Message {
        id: "plugins.install.button",
        source: "Install",
        ko: "설치",
    },
    Message {
        id: "plugins.install.desc",
        source: "Paste a git URL (https or ssh), a folder or a .zip / .lumenplugin file. Nothing runs until you review its permissions.",
        ko: "git URL(https 또는 ssh), 폴더, .zip / .lumenplugin 파일을 붙여 넣으세요. 권한을 검토하기 전에는 아무것도 실행되지 않습니다.",
    },
    Message {
        id: "plugins.install.placeholder",
        source: "Git URL, folder or archive",
        ko: "Git URL, 폴더 또는 압축 파일",
    },
    Message {
        id: "plugins.install.title",
        source: "Install a plugin",
        ko: "플러그인 설치",
    },
    Message {
        id: "plugins.msg.call_lost",
        source: "{label}: the call was lost",
        ko: "{label}: 호출이 끊어졌습니다",
    },
    Message {
        id: "plugins.msg.done",
        source: "{label}: done",
        ko: "{label}: 완료",
    },
    Message {
        id: "plugins.msg.form_error",
        source: "Form: {err}",
        ko: "양식: {err}",
    },
    Message {
        id: "plugins.msg.needs_consent",
        source: "Plugin {id} needs your consent before it can run",
        ko: "플러그인 {id} 실행하려면 먼저 동의가 필요합니다",
    },
    Message {
        id: "plugins.msg.no_command",
        source: "Plugin {id} has no command {command}",
        ko: "플러그인 {id}에 명령 {command} 없음",
    },
    Message {
        id: "plugins.msg.no_surface",
        source: "No panel or page {id} (use plugin:id)",
        ko: "패널 또는 페이지 {id} 없음 (plugin:id 형식)",
    },
    Message {
        id: "plugins.msg.running",
        source: "Running {plugin} {command}",
        ko: "{plugin} {command} 실행 중",
    },
    Message {
        id: "plugins.msg.saved",
        source: "Saved {plugin} {key}",
        ko: "{plugin} {key} 저장됨",
    },
    Message {
        id: "plugins.msg.unavailable",
        source: "Plugin {id} is not available",
        ko: "플러그인 {id} 사용할 수 없음",
    },
    Message {
        id: "plugins.page.close",
        source: "Close",
        ko: "닫기",
    },
    Message {
        id: "plugins.page.empty",
        source: "Nothing to show",
        ko: "표시할 내용 없음",
    },
    Message {
        id: "plugins.page.status_tooltip",
        source: "{plugin}: {tooltip}",
        ko: "{plugin}: {tooltip}",
    },
    Message {
        id: "plugins.page.submit",
        source: "Submit",
        ko: "제출",
    },
    Message {
        id: "plugins.page.waiting",
        source: "Waiting for {plugin} to draw this panel",
        ko: "{plugin} 이 패널을 그릴 때까지 기다리는 중",
    },
    Message {
        id: "plugins.point.agents",
        source: "Agents: {n}",
        ko: "에이전트: {n}",
    },
    Message {
        id: "plugins.point.commands",
        source: "Commands: {n}",
        ko: "명령: {n}",
    },
    Message {
        id: "plugins.point.contextmenus",
        source: "Context menu items: {n}",
        ko: "컨텍스트 메뉴 항목: {n}",
    },
    Message {
        id: "plugins.point.events",
        source: "Events: {n}",
        ko: "이벤트: {n}",
    },
    Message {
        id: "plugins.point.hooks",
        source: "Hooks: {n}",
        ko: "훅: {n}",
    },
    Message {
        id: "plugins.point.keybindings",
        source: "Shortcuts: {n}",
        ko: "단축키: {n}",
    },
    Message {
        id: "plugins.point.languagepacks",
        source: "Language packs: {n}",
        ko: "언어 팩: {n}",
    },
    Message {
        id: "plugins.point.mcpservers",
        source: "MCP servers: {n}",
        ko: "MCP 서버: {n}",
    },
    Message {
        id: "plugins.point.pages",
        source: "Pages: {n}",
        ko: "페이지: {n}",
    },
    Message {
        id: "plugins.point.panels",
        source: "Panels: {n}",
        ko: "패널: {n}",
    },
    Message {
        id: "plugins.point.quickcommands",
        source: "Quick commands: {n}",
        ko: "빠른 명령: {n}",
    },
    Message {
        id: "plugins.point.settings",
        source: "Settings: {n}",
        ko: "설정: {n}",
    },
    Message {
        id: "plugins.point.skills",
        source: "Skills: {n}",
        ko: "스킬: {n}",
    },
    Message {
        id: "plugins.point.statusbaritems",
        source: "Status items: {n}",
        ko: "상태 표시줄 항목: {n}",
    },
    Message {
        id: "plugins.point.terminalprofiles",
        source: "Terminal profiles: {n}",
        ko: "터미널 프로필: {n}",
    },
    Message {
        id: "plugins.point.terminalthemes",
        source: "Terminal themes: {n}",
        ko: "터미널 테마: {n}",
    },
    Message {
        id: "plugins.point.themes",
        source: "Themes: {n}",
        ko: "테마: {n}",
    },
    Message {
        id: "plugins.profile.command",
        source: "Command: runs a program on your computer and talks to Lumen through the host API.",
        ko: "명령: 내 컴퓨터에서 프로그램을 실행하고 호스트 API로 Lumen과 통신합니다.",
    },
    Message {
        id: "plugins.profile.data",
        source: "Data only: themes and translations. Nothing runs.",
        ko: "데이터 전용: 테마와 번역. 실행되는 것은 없습니다.",
    },
    Message {
        id: "plugins.profile.declarative",
        source: "Declarative: commands, shortcuts, panels and settings described as data. Nothing runs by itself.",
        ko: "선언형: 명령, 단축키, 패널, 설정을 데이터로 기술합니다. 스스로 실행되는 것은 없습니다.",
    },
    Message {
        id: "plugins.profile.mcp",
        source: "MCP: declares tool servers that agents may start.",
        ko: "MCP: 에이전트가 시작할 수 있는 도구 서버를 선언합니다.",
    },
    Message {
        id: "plugins.row.changed",
        source: "Changed",
        ko: "변경됨",
    },
    Message {
        id: "plugins.row.details",
        source: "Details",
        ko: "자세히",
    },
    Message {
        id: "plugins.row.hide",
        source: "Hide",
        ko: "접기",
    },
    Message {
        id: "plugins.row.needs_consent",
        source: "Needs consent",
        ko: "동의 필요",
    },
    Message {
        id: "plugins.warn.keybindings",
        source: "Binds {n} keyboard shortcut(s).",
        ko: "키보드 단축키 {n}개를 지정합니다.",
    },
    Message {
        id: "plugins.warn.mcp",
        source: "Declares {n} MCP server(s) that agents may start.",
        ko: "에이전트가 시작할 수 있는 MCP 서버 {n}개를 선언합니다.",
    },
    Message {
        id: "plugins.warn.programs",
        source: "Adds terminal profiles or agents that start programs when you pick them.",
        ko: "선택하면 프로그램을 시작하는 터미널 프로필 또는 에이전트를 추가합니다.",
    },
    Message {
        id: "plugins.warn.runs_program",
        source: "This plugin runs a program on your computer with your user's permissions. The permissions above limit what it can ask Lumen to do, not what the program itself can do.",
        ko: "이 플러그인은 사용자 권한으로 내 컴퓨터에서 프로그램을 실행합니다. 위 권한은 Lumen에 요청할 수 있는 일을 제한할 뿐, 프로그램 자체가 할 수 있는 일을 제한하지는 않습니다.",
    },
    Message {
        id: "plugins.warn.skills",
        source: "Adds skills: instructions that agents follow.",
        ko: "에이전트가 따르는 지침인 스킬을 추가합니다.",
    },
    Message {
        id: "quick.action_agent",
        source: "Agent prompt",
        ko: "에이전트 프롬프트",
    },
    Message {
        id: "quick.action_command",
        source: "Terminal command",
        ko: "터미널 명령",
    },
    Message {
        id: "quick.add",
        source: "Add command",
        ko: "명령 추가",
    },
    Message {
        id: "quick.agent_default",
        source: "Default agent",
        ko: "기본 에이전트",
    },
    Message {
        id: "quick.agent_value",
        source: "Agent: {agent}",
        ko: "에이전트: {agent}",
    },
    Message {
        id: "quick.badge_agent",
        source: "Agent",
        ko: "에이전트",
    },
    Message {
        id: "quick.badge_agent_new_tab",
        source: "Agent · New tab",
        ko: "에이전트 · 새 탭",
    },
    Message {
        id: "quick.badge_new_tab",
        source: "New tab",
        ko: "새 탭",
    },
    Message {
        id: "quick.command",
        source: "Command",
        ko: "명령",
    },
    Message {
        id: "quick.command_placeholder",
        source: "cargo test",
        ko: "cargo test",
    },
    Message {
        id: "quick.description",
        source: "Saved commands you can type into the terminal in one click.",
        ko: "터미널에 한 번에 입력하는 저장된 명령입니다.",
    },
    Message {
        id: "quick.empty",
        source: "No quick commands yet",
        ko: "아직 빠른 명령이 없습니다",
    },
    Message {
        id: "quick.empty_menu",
        source: "No quick commands in this workspace",
        ko: "이 작업 공간에 빠른 명령이 없습니다",
    },
    Message {
        id: "quick.enter",
        source: "Press Enter after typing",
        ko: "입력 후 Enter 누르기",
    },
    Message {
        id: "quick.label",
        source: "Label",
        ko: "이름",
    },
    Message {
        id: "quick.label_placeholder",
        source: "Run tests",
        ko: "테스트 실행",
    },
    Message {
        id: "quick.remove_aria",
        source: "Remove {label}",
        ko: "{label} 삭제",
    },
    Message {
        id: "quick.run_current",
        source: "Run in current terminal",
        ko: "현재 터미널에서 실행",
    },
    Message {
        id: "quick.run_new_tab",
        source: "Run in new tab",
        ko: "새 탭에서 실행",
    },
    Message {
        id: "quick.saved_list",
        source: "Saved commands",
        ko: "저장된 명령",
    },
    Message {
        id: "quick.scope_global",
        source: "Global",
        ko: "전역",
    },
    Message {
        id: "quick.scope_value",
        source: "Scope: {scope}",
        ko: "범위: {scope}",
    },
    Message {
        id: "quick.scope_workspace",
        source: "Workspace",
        ko: "작업 공간",
    },
    Message {
        id: "quick.section_global",
        source: "GLOBAL",
        ko: "전역",
    },
    Message {
        id: "quick.section_workspace",
        source: "WORKSPACE",
        ko: "작업 공간",
    },
    Message {
        id: "quick.title",
        source: "Quick commands",
        ko: "빠른 명령",
    },
    Message {
        id: "scm.action.add_note",
        source: "Add review note",
        ko: "리뷰 노트 추가",
    },
    Message {
        id: "scm.action.both",
        source: "Accept both",
        ko: "둘 다 수용",
    },
    Message {
        id: "scm.action.delete",
        source: "Delete untracked file",
        ko: "추적되지 않은 파일 삭제",
    },
    Message {
        id: "scm.action.delete_all",
        source: "Delete all untracked files",
        ko: "추적되지 않은 파일 모두 삭제",
    },
    Message {
        id: "scm.action.discard",
        source: "Discard changes",
        ko: "변경 사항 버리기",
    },
    Message {
        id: "scm.action.discard_all",
        source: "Discard all",
        ko: "모두 버리기",
    },
    Message {
        id: "scm.action.discard_folder",
        source: "Discard folder",
        ko: "폴더 버리기",
    },
    Message {
        id: "scm.action.discard_hunk",
        source: "Discard this hunk",
        ko: "이 변경 조각 버리기",
    },
    Message {
        id: "scm.action.note_delete",
        source: "Delete note",
        ko: "노트 삭제",
    },
    Message {
        id: "scm.action.ours",
        source: "Accept ours",
        ko: "내 쪽 수용",
    },
    Message {
        id: "scm.action.stage",
        source: "Stage",
        ko: "스테이징",
    },
    Message {
        id: "scm.action.stage_all",
        source: "Stage all",
        ko: "모두 스테이징",
    },
    Message {
        id: "scm.action.stage_folder",
        source: "Stage folder",
        ko: "폴더 스테이징",
    },
    Message {
        id: "scm.action.stage_hunk",
        source: "Stage this hunk",
        ko: "이 변경 조각 스테이징",
    },
    Message {
        id: "scm.action.theirs",
        source: "Accept theirs",
        ko: "상대 쪽 수용",
    },
    Message {
        id: "scm.action.unstage",
        source: "Unstage",
        ko: "스테이징 해제",
    },
    Message {
        id: "scm.action.unstage_all",
        source: "Unstage all",
        ko: "모두 스테이징 해제",
    },
    Message {
        id: "scm.action.unstage_folder",
        source: "Unstage folder",
        ko: "폴더 스테이징 해제",
    },
    Message {
        id: "scm.action.unstage_hunk",
        source: "Unstage this hunk",
        ko: "이 변경 조각 스테이징 해제",
    },
    Message {
        id: "scm.ahead",
        source: "{n, plural, one {# commit ahead of} other {# commits ahead of}}",
        ko: "커밋 {n}개 앞섬",
    },
    Message {
        id: "scm.ai_commit",
        source: "AI commit message",
        ko: "AI 커밋 메시지",
    },
    Message {
        id: "scm.amend_message",
        source: "Amend message",
        ko: "수정 메시지",
    },
    Message {
        id: "scm.back_to_scm",
        source: "Back to Source Control",
        ko: "소스 관리로 돌아가기",
    },
    Message {
        id: "scm.behind",
        source: " · {n} behind of",
        ko: " · 커밋 {n}개 뒤처짐",
    },
    Message {
        id: "scm.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "scm.change_base",
        source: "Change base ref",
        ko: "기준 참조 변경",
    },
    Message {
        id: "scm.choose_base",
        source: "choose a base",
        ko: "기준 선택",
    },
    Message {
        id: "scm.commit_message",
        source: "Commit message",
        ko: "커밋 메시지",
    },
    Message {
        id: "scm.compare_against",
        source: "Compare against…",
        ko: "비교 대상…",
    },
    Message {
        id: "scm.compare_unavailable",
        source: "Branch compare unavailable",
        ko: "브랜치 비교 불가",
    },
    Message {
        id: "scm.compare_with",
        source: "Compare with",
        ko: "비교 기준",
    },
    Message {
        id: "scm.copy_notes",
        source: "Copy unsent notes",
        ko: "보내지 않은 노트 복사",
    },
    Message {
        id: "scm.could_not_read",
        source: "Could not read the repository",
        ko: "저장소를 읽을 수 없습니다",
    },
    Message {
        id: "scm.create_pr",
        source: "Create PR",
        ko: "PR 만들기",
    },
    Message {
        id: "scm.delete",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "scm.delete_untracked_body",
        source: "{files} will be deleted permanently: {names}. This cannot be undone.",
        ko: "{files, josa, 이, 가} 영구 삭제됩니다: {names}. 되돌릴 수 없습니다.",
    },
    Message {
        id: "scm.delete_untracked_confirm",
        source: "Delete untracked files?",
        ko: "추적되지 않은 파일을 삭제할까요?",
    },
    Message {
        id: "scm.detached",
        source: "Detached HEAD",
        ko: "분리된 HEAD",
    },
    Message {
        id: "scm.detached_with_head",
        source: "Detached HEAD · {head}",
        ko: "분리된 HEAD · {head}",
    },
    Message {
        id: "scm.directory_aria",
        source: "Directory {path}",
        ko: "디렉터리 {path}",
    },
    Message {
        id: "scm.discard",
        source: "Discard",
        ko: "버리기",
    },
    Message {
        id: "scm.discard_body",
        source: "Changes to {files} will be lost: {names}. This cannot be undone.",
        ko: "{files}의 변경 사항이 사라집니다: {names}. 되돌릴 수 없습니다.",
    },
    Message {
        id: "scm.discard_confirm",
        source: "Discard changes?",
        ko: "변경 사항을 버릴까요?",
    },
    Message {
        id: "scm.discard_hunk_body",
        source: "The hunk is removed from the file in your working tree. This cannot be undone.",
        ko: "작업 트리의 파일에서 이 변경 조각을 제거합니다. 되돌릴 수 없습니다.",
    },
    Message {
        id: "scm.discard_hunk_confirm",
        source: "Discard this hunk?",
        ko: "이 변경 조각을 버릴까요?",
    },
    Message {
        id: "scm.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "scm.drafting",
        source: "Drafting a commit message…",
        ko: "커밋 메시지 작성 중…",
    },
    Message {
        id: "scm.drafting_short",
        source: "Drafting…",
        ko: "작성 중…",
    },
    Message {
        id: "scm.file_count",
        source: "{n, plural, one {1 file} other {# files}}",
        ko: "파일 {n}개",
    },
    Message {
        id: "scm.filter_branches",
        source: "Filter branches",
        ko: "브랜치 필터",
    },
    Message {
        id: "scm.generate_commit",
        source: "Generate a commit message with the active agent",
        ko: "활성 에이전트로 커밋 메시지 생성",
    },
    Message {
        id: "scm.generate_commit_short",
        source: "Generate a commit message",
        ko: "커밋 메시지 생성",
    },
    Message {
        id: "scm.message",
        source: "Message",
        ko: "메시지",
    },
    Message {
        id: "scm.more_actions",
        source: "More commit and remote actions",
        ko: "커밋 및 원격 작업 더 보기",
    },
    Message {
        id: "scm.more_files",
        source: "{n} more files are not listed",
        ko: "파일 {n}개는 목록에 없습니다",
    },
    Message {
        id: "scm.more_notes",
        source: "{n} more notes",
        ko: "노트 {n}개 더 있음",
    },
    Message {
        id: "scm.no_branch",
        source: "(no branch)",
        ko: "(브랜치 없음)",
    },
    Message {
        id: "scm.no_changes",
        source: "No changes",
        ko: "변경 사항 없음",
    },
    Message {
        id: "scm.no_commits",
        source: "No commits yet",
        ko: "아직 커밋 없음",
    },
    Message {
        id: "scm.no_matching_branch",
        source: "No matching branch",
        ko: "일치하는 브랜치 없음",
    },
    Message {
        id: "scm.not_published",
        source: "Not published",
        ko: "게시되지 않음",
    },
    Message {
        id: "scm.not_repo",
        source: "Not a Git repository",
        ko: "Git 저장소가 아닙니다",
    },
    Message {
        id: "scm.not_repo_detail",
        source: "Source Control needs a folder that is inside a Git repository.",
        ko: "소스 관리는 Git 저장소 안의 폴더가 필요합니다.",
    },
    Message {
        id: "scm.note_aria",
        source: "Note on {path} line {line}",
        ko: "{path} {line}행 노트",
    },
    Message {
        id: "scm.reading_branches",
        source: "Reading branches…",
        ko: "브랜치 읽는 중…",
    },
    Message {
        id: "scm.reading_repo",
        source: "Reading the repository…",
        ko: "저장소 읽는 중…",
    },
    Message {
        id: "scm.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "scm.refresh_panel",
        source: "Refresh Source Control",
        ko: "소스 관리 새로고침",
    },
    Message {
        id: "scm.retry",
        source: "Retry",
        ko: "다시 시도",
    },
    Message {
        id: "scm.review_notes",
        source: "Review notes",
        ko: "리뷰 노트",
    },
    Message {
        id: "scm.review_notes_upper",
        source: "REVIEW NOTES",
        ko: "리뷰 노트",
    },
    Message {
        id: "scm.scope.clear",
        source: "Show all changes",
        ko: "모든 변경 보기",
    },
    Message {
        id: "scm.scope.commit",
        source: "{n} commit",
        ko: "커밋 {n}개",
    },
    Message {
        id: "scm.scope.commits",
        source: "{n} commits",
        ko: "커밋 {n}개",
    },
    Message {
        id: "scm.scope.commits_branch",
        source: "Commits on this branch",
        ko: "이 브랜치의 커밋",
    },
    Message {
        id: "scm.scope.commits_recent",
        source: "Recent commits",
        ko: "최근 커밋",
    },
    Message {
        id: "scm.scope.compare_to",
        source: "Compare to {ref}",
        ko: "{ref}와 비교",
    },
    Message {
        id: "scm.scope.empty",
        source: "No commits yet",
        ko: "아직 커밋이 없습니다",
    },
    Message {
        id: "scm.scope.failed",
        source: "Could not read the files of this scope",
        ko: "이 범위의 파일을 읽지 못했습니다",
    },
    Message {
        id: "scm.scope.file",
        source: "{n} file",
        ko: "파일 {n}개",
    },
    Message {
        id: "scm.scope.files",
        source: "{n} files",
        ko: "파일 {n}개",
    },
    Message {
        id: "scm.scope.hint",
        source: "Shift-click a second commit to list a range",
        ko: "Shift를 누른 채 다른 커밋을 눌러 범위 선택",
    },
    Message {
        id: "scm.scope.lines",
        source: "+{added} −{removed}",
        ko: "+{added} −{removed}",
    },
    Message {
        id: "scm.scope.loading",
        source: "Loading commits…",
        ko: "커밋을 불러오는 중…",
    },
    Message {
        id: "scm.scope.menu",
        source: "Change scope",
        ko: "변경 범위",
    },
    Message {
        id: "scm.scope.no_files",
        source: "No files changed in this scope",
        ko: "이 범위에는 변경된 파일이 없습니다",
    },
    Message {
        id: "scm.scope.none",
        source: "None",
        ko: "없음",
    },
    Message {
        id: "scm.scope.older",
        source: "Older commits in History",
        ko: "더 오래된 커밋은 기록에서 보기",
    },
    Message {
        id: "scm.scope.pick",
        source: "Choose which changes to list",
        ko: "표시할 변경 범위 선택",
    },
    Message {
        id: "scm.scope.reading",
        source: "Reading the files of this scope…",
        ko: "이 범위의 파일을 읽는 중…",
    },
    Message {
        id: "scm.scope.section_commit",
        source: "In this commit",
        ko: "이 커밋의 변경",
    },
    Message {
        id: "scm.scope.section_range",
        source: "In these commits",
        ko: "이 커밋 범위의 변경",
    },
    Message {
        id: "scm.scope.title.all",
        source: "All changes",
        ko: "모든 변경",
    },
    Message {
        id: "scm.scope.title.last",
        source: "Last commit",
        ko: "마지막 커밋",
    },
    Message {
        id: "scm.scope.title.uncommitted",
        source: "Uncommitted",
        ko: "커밋되지 않음",
    },
    Message {
        id: "scm.send_n",
        source: "Send ({n})",
        ko: "보내기 ({n})",
    },
    Message {
        id: "scm.send_notes",
        source: "Send notes to the agent",
        ko: "에이전트에게 노트 보내기",
    },
    Message {
        id: "scm.sent",
        source: "Sent",
        ko: "보냄",
    },
    Message {
        id: "scm.sent_tag",
        source: "Sent · ",
        ko: "보냄 · ",
    },
    Message {
        id: "scm.show_flat",
        source: "Show files as a flat list",
        ko: "파일을 평면 목록으로 보기",
    },
    Message {
        id: "scm.show_tree",
        source: "Show files as a tree",
        ko: "파일을 트리로 보기",
    },
    Message {
        id: "scm.stage_resolved",
        source: "Stage the resolved file",
        ko: "해결된 파일 스테이징",
    },
    Message {
        id: "scm.tab.files",
        source: "Explorer",
        ko: "탐색기",
    },
    Message {
        id: "scm.tab.notes",
        source: "Notes",
        ko: "노트",
    },
    Message {
        id: "scm.tab.search",
        source: "Search",
        ko: "검색",
    },
    Message {
        id: "scm.tab.source_control",
        source: "Source Control",
        ko: "소스 관리",
    },
    Message {
        id: "scm.tab.source_control_key",
        source: "Source Control ({key}G)",
        ko: "소스 관리 ({key}G)",
    },
    Message {
        id: "scm.up_to_date",
        source: "Up to date with",
        ko: "최신 상태 · 기준",
    },
    Message {
        id: "scm.use_default_branch",
        source: "Use the default branch",
        ko: "기본 브랜치 사용",
    },
    Message {
        id: "scm.whole_file",
        source: "Show the whole file",
        ko: "전체 파일 보기",
    },
    Message {
        id: "scm.wrap_lines",
        source: "Wrap long lines",
        ko: "긴 줄 바꿈",
    },
    Message {
        id: "settings.100_to_900_400_is_regular",
        source: "100 to 900. 400 is regular.",
        ko: "100에서 900 사이이며 400이 보통입니다.",
    },
    Message {
        id: "settings.a_font_size_multiplier_pixels_from_8_up_or_auto",
        source: "A font size multiplier, pixels from 8 up, or Auto.",
        ko: "글꼴 크기 배율, 8 이상의 픽셀, 또는 자동입니다.",
    },
    Message {
        id: "settings.a_program_to_run_or_an_https_address",
        source: "A program to run or an https:// address.",
        ko: "실행할 프로그램 또는 https:// 주소입니다.",
    },
    Message {
        id: "settings.a_schedule_starts_a_prompt_in_the_folder_you_pick",
        source: "A schedule starts a prompt in the folder you pick. Missed runs follow the catch-up rule, and every run is kept in the history.",
        ko: "일정이 되면 고른 폴더에서 프롬프트를 시작합니다. 놓친 실행은 따라잡기 규칙을 따르고 모든 실행은 기록에 남습니다.",
    },
    Message {
        id: "settings.about",
        source: "About",
        ko: "정보",
    },
    Message {
        id: "settings.account_default",
        source: "Account default",
        ko: "계정 기본값",
    },
    Message {
        id: "settings.account_profile_form",
        source: "Account profile form",
        ko: "계정 프로필 양식",
    },
    Message {
        id: "settings.accounts",
        source: "Accounts",
        ko: "계정",
    },
    Message {
        id: "settings.action_automation_name",
        source: "{action} automation {name}",
        ko: "{name} 자동화 {action}",
    },
    Message {
        id: "settings.action_mcp_server_name",
        source: "{action} MCP server {name}",
        ko: "{name} MCP 서버 {action}",
    },
    Message {
        id: "settings.action_plugin_id",
        source: "{action} plugin {id}",
        ko: "{id} 플러그인 {action}",
    },
    Message {
        id: "settings.active",
        source: "Active",
        ko: "활성",
    },
    Message {
        id: "settings.active_2",
        source: "active",
        ko: "활성",
    },
    Message {
        id: "settings.active_just_now",
        source: "active just now",
        ko: "방금 사용",
    },
    Message {
        id: "settings.active_profile_active_switching_applies_its_keys_base_url_and_de",
        source: "Active profile: {active}. Switching applies its keys, base URL and default model through the provider config.",
        ko: "활성 프로필: {active}. 전환하면 해당 키, 기본 URL, 기본 모델을 제공자 설정을 통해 적용합니다.",
    },
    Message {
        id: "settings.active_project_name",
        source: "Active project: {name}",
        ko: "활성 프로젝트: {name}",
    },
    Message {
        id: "settings.add",
        source: "Add",
        ko: "추가",
    },
    Message {
        id: "settings.add_a_local_command_or_a_url_to_give_agents_extra_tools",
        source: "Add a local command or a URL to give agents extra tools.",
        ko: "에이전트에 도구를 더 주려면 로컬 명령이나 URL을 추가하세요.",
    },
    Message {
        id: "settings.add_mcp_server",
        source: "Add MCP server",
        ko: "MCP 서버 추가",
    },
    Message {
        id: "settings.add_or_edit_a_provider_profile",
        source: "Add or edit a provider profile.",
        ko: "제공자 프로필을 추가하거나 편집합니다.",
    },
    Message {
        id: "settings.add_plugin",
        source: "+ Add plugin",
        ko: "+ 플러그인 추가",
    },
    Message {
        id: "settings.add_server",
        source: "Add server",
        ko: "서버 추가",
    },
    Message {
        id: "settings.add_shortcut_for_name",
        source: "Add shortcut for {name}",
        ko: "{name} 단축키 추가",
    },
    Message {
        id: "settings.adds_an_inbox_entry_and_shows_a_banner_when_desktop_notification",
        source: "Adds an inbox entry and shows a banner when desktop notifications are on.",
        ko: "받은 알림에 항목을 추가하고, 데스크톱 알림이 켜져 있으면 배너도 띄웁니다.",
    },
    Message {
        id: "settings.advanced",
        source: "Advanced",
        ko: "고급",
    },
    Message {
        id: "settings.advertise_this_computer_on_the_local_network_so_the_app_and_cli_can_fi",
        source: "Advertise this computer on the local network so the app and CLI can find it.",
        ko: "앱과 CLI가 이 컴퓨터를 찾도록 로컬 네트워크에 알립니다.",
    },
    Message {
        id: "settings.after_a_rate_or_usage_limit_move_to_the_next_provider",
        source: "After a rate or usage limit, move to the next provider profile. Needs two or more profiles.",
        ko: "요청 또는 사용 한도에 걸리면 다음 제공자 프로필로 옮깁니다. 프로필이 두 개 이상 필요합니다.",
    },
    Message {
        id: "settings.agent",
        source: "Agent",
        ko: "에이전트",
    },
    Message {
        id: "settings.agent_complete",
        source: "Agent complete",
        ko: "에이전트 완료",
    },
    Message {
        id: "settings.agent_complete_sound",
        source: "Agent complete sound",
        ko: "에이전트 완료 소리",
    },
    Message {
        id: "settings.agent_effort_hint",
        source: "How much the model reasons before it answers.",
        ko: "모델이 답하기 전에 얼마나 깊이 추론할지 정합니다.",
    },
    Message {
        id: "settings.agent_mobile_emulator_control",
        source: "Agent mobile emulator control",
        ko: "에이전트 모바일 에뮬레이터 제어",
    },
    Message {
        id: "settings.agent_mode_prevents_idle_sleep_while_agents_work_keep_the_lid_op",
        source: "Agent mode prevents idle sleep while agents work. Keep the lid open.",
        ko: "에이전트 모드는 작업 중 유휴 절전을 막습니다. 덮개는 열어 두세요.",
    },
    Message {
        id: "settings.agent_model_hint",
        source: "Provider and model that new chats start with.",
        ko: "새 채팅이 시작할 제공자와 모델입니다.",
    },
    Message {
        id: "settings.agents",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "settings.all_plugins_total",
        source: "All plugins  {total}",
        ko: "플러그인 전체  {total}",
    },
    Message {
        id: "settings.allow_clipboard_writes_osc_52",
        source: "Allow clipboard writes (OSC 52)",
        ko: "클립보드 쓰기 허용 (OSC 52)",
    },
    Message {
        id: "settings.allow_this_workspace_s_settings_hooks_and_mcp_servers_to_run",
        source: "Allow this workspace's settings, hooks and MCP servers to run.",
        ko: "이 워크스페이스의 설정, 훅, MCP 서버가 실행되도록 허용합니다.",
    },
    Message {
        id: "settings.always",
        source: "Always",
        ko: "항상",
    },
    Message {
        id: "settings.android_apk",
        source: "Android APK",
        ko: "Android APK",
    },
    Message {
        id: "settings.ansi_colours_used_by_terminal_programs",
        source: "ANSI colours used by terminal programs.",
        ko: "터미널 프로그램이 쓰는 ANSI 색상입니다.",
    },
    Message {
        id: "settings.api_keys",
        source: "API keys",
        ko: "API 키",
    },
    Message {
        id: "settings.api_keys_files",
        source: "Stored in environment variables and owner-only files. No OS keychain is used.",
        ko: "환경 변수와 소유자 전용 파일에 보관합니다. OS 키체인은 사용하지 않습니다.",
    },
    Message {
        id: "settings.api_keys_keychain",
        source: "Stored in the OS keychain.",
        ko: "OS 키체인에 보관합니다.",
    },
    Message {
        id: "settings.app",
        source: "App",
        ko: "앱",
    },
    Message {
        id: "settings.app_store",
        source: "App Store",
        ko: "App Store",
    },
    Message {
        id: "settings.app_version_build_platform_and_release_channel",
        source: "App version, build platform and release channel.",
        ko: "앱 버전, 빌드 플랫폼, 릴리스 채널입니다.",
    },
    Message {
        id: "settings.appearance",
        source: "Appearance",
        ko: "화면",
    },
    Message {
        id: "settings.applies_to_editors_and_diffs_empty_follows_the_terminal_font",
        source: "Applies to editors and diffs. Empty follows the terminal font.",
        ko: "편집기와 diff에 적용됩니다. 비우면 터미널 글꼴을 따릅니다.",
    },
    Message {
        id: "settings.applies_to_new_bash_zsh_and_fish_sessions_in_this",
        source: "Applies to new Bash, zsh and fish sessions in this workspace.",
        ko: "이 워크스페이스의 새 Bash, zsh, fish 세션에 적용됩니다.",
    },
    Message {
        id: "settings.apply",
        source: "Apply",
        ko: "적용",
    },
    Message {
        id: "settings.approval_needed",
        source: "Approval needed",
        ko: "승인 필요",
    },
    Message {
        id: "settings.approval_policy",
        source: "Approval policy",
        ko: "승인 정책",
    },
    Message {
        id: "settings.arguments",
        source: "Arguments",
        ko: "인자",
    },
    Message {
        id: "settings.ask",
        source: "Ask",
        ko: "묻기",
    },
    Message {
        id: "settings.auto",
        source: "Auto",
        ko: "자동",
    },
    Message {
        id: "settings.auto_detects_the_macos_keyboard_layout_off_keeps_option",
        source: "Auto detects the macOS keyboard layout. Off keeps Option for special characters.",
        ko: "자동은 macOS 키보드 배열을 감지합니다. 끄면 Option은 특수 문자 입력에 사용됩니다.",
    },
    Message {
        id: "settings.auto_keeps_existing_line_endings_lf_or_crlf_rewrites_them_on_save",
        source: "Auto keeps existing line endings; LF or CRLF rewrites them on save.",
        ko: "자동은 기존 줄바꿈을 유지하고, LF나 CRLF는 저장할 때 다시 씁니다.",
    },
    Message {
        id: "settings.auto_save_delay",
        source: "Auto save delay",
        ko: "자동 저장 지연",
    },
    Message {
        id: "settings.auto_tries_webgl_with_dom_fallback_for_unsupported_or",
        source: "Auto tries WebGL, with DOM fallback for unsupported or risky renderers.",
        ko: "자동은 WebGL을 시도하고 지원하지 않거나 위험한 렌더러는 DOM으로 대체합니다.",
    },
    Message {
        id: "settings.automatic",
        source: "Automatic",
        ko: "자동",
    },
    Message {
        id: "settings.automations",
        source: "Automations",
        ko: "자동화",
    },
    Message {
        id: "settings.back_to_app",
        source: "Back to app",
        ko: "앱으로 돌아가기",
    },
    Message {
        id: "settings.backend_available",
        source: "available",
        ko: "사용 가능",
    },
    Message {
        id: "settings.backend_missing",
        source: "helper not found",
        ko: "도우미를 찾을 수 없음",
    },
    Message {
        id: "settings.background_job_done",
        source: "Background job done",
        ko: "백그라운드 작업 완료",
    },
    Message {
        id: "settings.balances_readability_with_your_terminal_theme",
        source: "Balances readability with your terminal theme. Recommended.",
        ko: "터미널 테마와 가독성 사이의 균형을 맞춥니다. 권장.",
    },
    Message {
        id: "settings.base_branch_setup_script_and_extra_files_for_new_worktrees",
        source: "Base branch, setup script and extra files for new worktrees.",
        ko: "새 워크트리의 베이스 브랜치, 설정 스크립트, 추가 파일입니다.",
    },
    Message {
        id: "settings.base_url",
        source: "Base URL",
        ko: "기본 URL",
    },
    Message {
        id: "settings.bell_notifications_and_scrollback_size",
        source: "Bell notifications and scrollback size.",
        ko: "벨 알림과 스크롤백 크기입니다.",
    },
    Message {
        id: "settings.bold_text_in_bright_colors",
        source: "Bold text in bright colors",
        ko: "굵은 글씨를 밝은 색으로",
    },
    Message {
        id: "settings.branch",
        source: "Branch",
        ko: "브랜치",
    },
    Message {
        id: "settings.branch_or_ref_new_worktrees_start_from_empty_asks_git",
        source: "Branch or ref new worktrees start from; empty asks Git.",
        ko: "새 워크트리가 시작할 브랜치 또는 ref입니다. 비우면 Git에 묻습니다.",
    },
    Message {
        id: "settings.build",
        source: "Build",
        ko: "Build",
    },
    Message {
        id: "settings.build_build",
        source: "{os} · {arch} · {build} build",
        ko: "{os} · {arch} · {build} 빌드",
    },
    Message {
        id: "settings.built_in_palette_or_a_custom_json_theme_from_the_themes_folder",
        source: "Built-in palette or a custom JSON theme from the themes folder.",
        ko: "기본 팔레트 또는 themes 폴더의 사용자 JSON 테마입니다.",
    },
    Message {
        id: "settings.by_language",
        source: "By language",
        ko: "언어별",
    },
    Message {
        id: "settings.cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "settings.cancel_recording_for_name",
        source: "Cancel recording for {name}",
        ko: "{name} 녹화 취소",
    },
    Message {
        id: "settings.certificate_authority",
        source: "Local certificate authority",
        ko: "로컬 루트 인증서",
    },
    Message {
        id: "settings.certificate_fingerprint",
        source: "Certificate fingerprint (SHA-256)",
        ko: "인증서 지문(SHA-256)",
    },
    Message {
        id: "settings.change",
        source: "Change",
        ko: "변경",
    },
    Message {
        id: "settings.change_shortcut_for_name_shortcut",
        source: "Change shortcut for {name}: {shortcut}",
        ko: "{name} 단축키 변경: {shortcut}",
    },
    Message {
        id: "settings.changed_since_trusted",
        source: "Changed since trusted",
        ko: "신뢰 후 변경됨",
    },
    Message {
        id: "settings.chat_agent",
        source: "Chat & agent",
        ko: "채팅 및 에이전트",
    },
    Message {
        id: "settings.check",
        source: "Check",
        ko: "점검",
    },
    Message {
        id: "settings.check_for_app_updates_and_install_a_newer_version",
        source: "Check for app updates and install a newer version.",
        ko: "앱 업데이트를 확인하고 새 버전을 설치합니다.",
    },
    Message {
        id: "settings.check_for_updates",
        source: "Check for updates",
        ko: "업데이트 확인",
    },
    Message {
        id: "settings.check_now",
        source: "Check now",
        ko: "지금 확인",
    },
    Message {
        id: "settings.check_the_configured_release_feed_for_a_newer_version",
        source: "Check the configured release feed for a newer version.",
        ko: "설정된 릴리스 피드에서 새 버전을 확인합니다.",
    },
    Message {
        id: "settings.check_which_tools_lumen_relies_on_are_installed",
        source: "Check which tools Lumen relies on are installed.",
        ko: "Lumen이 쓰는 도구가 설치되어 있는지 확인합니다.",
    },
    Message {
        id: "settings.checked",
        source: "Checked",
        ko: "확인함",
    },
    Message {
        id: "settings.checking",
        source: "Checking…",
        ko: "점검 중…",
    },
    Message {
        id: "settings.checking_2",
        source: "Checking",
        ko: "확인 중",
    },
    Message {
        id: "settings.checking_for_updates",
        source: "Checking for updates…",
        ko: "업데이트 확인 중…",
    },
    Message {
        id: "settings.checkpoint",
        source: "Checkpoint",
        ko: "체크포인트",
    },
    Message {
        id: "settings.choose_what_lumen_opens_for_new_local_terminal_panes",
        source: "Choose what Lumen opens for new local terminal panes.",
        ko: "새 로컬 터미널 창에서 연 셸을 선택합니다.",
    },
    Message {
        id: "settings.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "settings.clear_data",
        source: "Clear data",
        ko: "데이터 지우기",
    },
    Message {
        id: "settings.clear_notifications",
        source: "Clear notifications",
        ko: "알림 지우기",
    },
    Message {
        id: "settings.clear_recent_files",
        source: "Clear recent files",
        ko: "최근 항목 지우기",
    },
    Message {
        id: "settings.clear_search",
        source: "Clear search",
        ko: "검색어 지우기",
    },
    Message {
        id: "settings.clear_session_history",
        source: "Clear session history",
        ko: "세션 기록 지우기",
    },
    Message {
        id: "settings.click_a_shortcut_to_rebind_it_or_edit_file_directly",
        source: "Click a shortcut to rebind it, or edit {file} directly.",
        ko: "단축키를 눌러 다시 바인딩하거나 {file, josa, 을, 를} 직접 편집하세요.",
    },
    Message {
        id: "settings.close_settings",
        source: "Close settings",
        ko: "설정 닫기",
    },
    Message {
        id: "settings.collapse_unchanged_lines",
        source: "Collapse unchanged lines",
        ko: "변경 없는 줄 접기",
    },
    Message {
        id: "settings.color_contrast",
        source: "Color contrast",
        ko: "색 대비",
    },
    Message {
        id: "settings.color_scheme",
        source: "Color scheme",
        ko: "색상 구성",
    },
    Message {
        id: "settings.colour_scheme_file_path",
        source: "Colour-scheme file path",
        ko: "색상 구성 파일 경로",
    },
    Message {
        id: "settings.colour_theme",
        source: "Colour theme",
        ko: "색상 테마",
    },
    Message {
        id: "settings.comfortable",
        source: "Comfortable",
        ko: "여유",
    },
    Message {
        id: "settings.comma_or_newline_separated_keys_only_the_count_is_shown_after_sa",
        source: "Comma or newline separated keys. Only the count is shown after saving.",
        ko: "쉼표나 줄바꿈으로 구분한 키입니다. 저장 후에는 개수만 표시합니다.",
    },
    Message {
        id: "settings.comma_separated_globs_of_extra_files_copied_into_new_worktrees",
        source: "Comma-separated globs of extra files copied into new worktrees.",
        ko: "새 워크트리에 복사할 추가 파일의 쉼표 구분 글롭입니다.",
    },
    Message {
        id: "settings.command_or_url",
        source: "Command or URL",
        ko: "명령 또는 URL",
    },
    Message {
        id: "settings.commands_in_lumen_hooks_json_run_on_events_only_after_you_trust",
        source: "Commands in .lumen/hooks.json run on events only after you trust them.",
        ko: ".lumen/hooks.json의 명령은 신뢰한 뒤에만 이벤트에서 실행됩니다.",
    },
    Message {
        id: "settings.compact",
        source: "Compact",
        ko: "조밀",
    },
    Message {
        id: "settings.configure_mobile_emulator_support_for_lumen_and_coding_agents",
        source: "Configure mobile emulator support for Lumen and coding agents.",
        ko: "Lumen과 코딩 에이전트의 모바일 에뮬레이터 지원을 설정합니다.",
    },
    Message {
        id: "settings.configure_mobile_emulator_support_pair_this_web_client",
        source: "Configure mobile emulator support. Pair this web client with a Lumen server first to run emulators.",
        ko: "모바일 에뮬레이터 지원을 설정합니다. 에뮬레이터를 실행하려면 먼저 Lumen 서버와 페어링하세요.",
    },
    Message {
        id: "settings.configured_configured_enabled_enabled",
        source: "{configured} configured · {enabled} enabled",
        ko: "{configured}개 설정됨 · {enabled}개 사용 중",
    },
    Message {
        id: "settings.confirm",
        source: "Confirm",
        ko: "확인",
    },
    Message {
        id: "settings.connection",
        source: "Connection",
        ko: "연결",
    },
    Message {
        id: "settings.copy",
        source: "Copy",
        ko: "복사",
    },
    Message {
        id: "settings.copy_from_android_to_this_computer",
        source: "Copy from Android to this computer",
        ko: "Android에서 이 컴퓨터로 복사",
    },
    Message {
        id: "settings.copy_on_select",
        source: "Copy on select",
        ko: "선택 시 복사",
    },
    Message {
        id: "settings.copy_selected_terminal_text_as_soon_as_the_mouse_is_released",
        source: "Copy selected terminal text as soon as the mouse is released.",
        ko: "마우스를 놓자마자 선택한 터미널 텍스트를 복사합니다.",
    },
    Message {
        id: "settings.copy_selected_text_in_terminals_as_soon_as_you_release",
        source: "Copy selected text in terminals as soon as you release the mouse.",
        ko: "터미널에서 텍스트를 선택하면 마우스를 놓는 즉시 복사합니다.",
    },
    Message {
        id: "settings.copy_version_info",
        source: "Copy version info",
        ko: "버전 정보 복사",
    },
    Message {
        id: "settings.crlf",
        source: "CRLF",
        ko: "CRLF",
    },
    Message {
        id: "settings.custom",
        source: "Custom",
        ko: "사용자 지정",
    },
    Message {
        id: "settings.custom_shell",
        source: "Custom shell",
        ko: "사용자 지정 셸",
    },
    Message {
        id: "settings.customize_shortcuts",
        source: "Customize shortcuts",
        ko: "단축키 사용자 정의",
    },
    Message {
        id: "settings.dark",
        source: "Dark",
        ko: "다크",
    },
    Message {
        id: "settings.dark_or_light_workspace_palette",
        source: "Dark or light workspace palette.",
        ko: "어둡거나 밝은 워크스페이스 색상입니다.",
    },
    Message {
        id: "settings.data",
        source: "Data",
        ko: "데이터",
    },
    Message {
        id: "settings.data_directory",
        source: "Data directory",
        ko: "데이터 디렉터리",
    },
    Message {
        id: "settings.decrease_auto_save_delay",
        source: "Decrease auto save delay",
        ko: "자동 저장 지연 줄이기",
    },
    Message {
        id: "settings.decrease_font_size",
        source: "Decrease font size",
        ko: "글꼴 크기 줄이기",
    },
    Message {
        id: "settings.decrease_font_weight",
        source: "Decrease font weight",
        ko: "글꼴 굵기 줄이기",
    },
    Message {
        id: "settings.decrease_line_height",
        source: "Decrease line height",
        ko: "줄 높이 줄이기",
    },
    Message {
        id: "settings.default",
        source: "Default",
        ko: "기본",
    },
    Message {
        id: "settings.default_base_branch",
        source: "Default base branch",
        ko: "기본 베이스 브랜치",
    },
    Message {
        id: "settings.default_diff_view",
        source: "Default diff view",
        ko: "기본 diff 보기",
    },
    Message {
        id: "settings.default_indentation",
        source: "Default indentation",
        ko: "기본 들여쓰기",
    },
    Message {
        id: "settings.default_markdown_view",
        source: "Default Markdown view",
        ko: "기본 Markdown 보기",
    },
    Message {
        id: "settings.default_model",
        source: "Default model",
        ko: "기본 모델",
    },
    Message {
        id: "settings.defaults",
        source: "Defaults",
        ko: "기본값",
    },
    Message {
        id: "settings.delete_history_and_trust_data_from_this_computer",
        source: "Delete history and trust data from this computer.",
        ko: "이 컴퓨터에서 기록과 신뢰 데이터를 지웁니다.",
    },
    Message {
        id: "settings.delete_old_workspaces_after_reviewing_unsaved_work_first",
        source: "Delete old workspaces after reviewing unsaved work first.",
        ko: "저장하지 않은 작업을 먼저 검토한 뒤 오래된 워크스페이스를 삭제합니다.",
    },
    Message {
        id: "settings.delete_workspaces_you_pick_lumen_rechecks_unsaved_work_first",
        source: "Pick workspaces to remove; Lumen checks for unsaved work first.",
        ko: "삭제할 워크스페이스를 고르며, Lumen이 먼저 저장되지 않은 작업을 확인합니다.",
    },
    Message {
        id: "settings.deletes_every_session_and_leaves_one_empty_one",
        source: "Deletes every session and leaves one empty one.",
        ko: "모든 세션을 지우고 빈 세션 하나를 남깁니다.",
    },
    Message {
        id: "settings.delivery",
        source: "Delivery",
        ko: "알림 방식",
    },
    Message {
        id: "settings.density",
        source: "Density",
        ko: "밀도",
    },
    Message {
        id: "settings.deny",
        source: "Deny",
        ko: "거부",
    },
    Message {
        id: "settings.desktop_notifications",
        source: "Desktop notifications",
        ko: "데스크톱 알림",
    },
    Message {
        id: "settings.desktop_notifications_when_turns_or_agents_finish",
        source: "Desktop notifications when turns or agents finish.",
        ko: "턴이나 에이전트가 끝나면 데스크톱 알림을 보냅니다.",
    },
    Message {
        id: "settings.detect_again",
        source: "Detect again",
        ko: "다시 감지",
    },
    Message {
        id: "settings.diagnostics",
        source: "Diagnostics",
        ko: "진단",
    },
    Message {
        id: "settings.dictation_backend_language_and_model",
        source: "Dictation backend, language and model.",
        ko: "받아쓰기 백엔드, 언어, 모델입니다.",
    },
    Message {
        id: "settings.dictation_backends",
        source: "Detected backends",
        ko: "감지된 백엔드",
    },
    Message {
        id: "settings.dictation_default_model",
        source: "whisper-1",
        ko: "whisper-1",
    },
    Message {
        id: "settings.dictation_endpoint",
        source: "Transcription endpoint",
        ko: "전사 엔드포인트",
    },
    Message {
        id: "settings.dictation_endpoint_desc",
        source: "OpenAI-compatible /audio/transcriptions URL. Empty derives it from the active provider.",
        ko: "OpenAI 호환 /audio/transcriptions 주소입니다. 비우면 활성 제공자에서 정해집니다.",
    },
    Message {
        id: "settings.dictation_endpoint_no_key",
        source: "Transcription endpoint: {endpoint} · no provider key configured",
        ko: "전사 엔드포인트: {endpoint} · 설정된 제공자 키 없음",
    },
    Message {
        id: "settings.dictation_endpoint_placeholder",
        source: "Provider default",
        ko: "제공자 기본값",
    },
    Message {
        id: "settings.dictation_endpoint_problem",
        source: "Transcription endpoint: {problem}",
        ko: "전사 엔드포인트: {problem}",
    },
    Message {
        id: "settings.dictation_endpoint_ready",
        source: "Transcription endpoint: {endpoint} · provider key ready",
        ko: "전사 엔드포인트: {endpoint} · 제공자 키 준비됨",
    },
    Message {
        id: "settings.dictation_engine",
        source: "Dictation engine",
        ko: "받아쓰기 엔진",
    },
    Message {
        id: "settings.dictation_engine_auto",
        source: "Auto",
        ko: "자동",
    },
    Message {
        id: "settings.dictation_engine_desc",
        source: "Automatic prefers local Whisper when it is ready, then the configured endpoint.",
        ko: "자동은 로컬 Whisper가 준비되어 있으면 먼저 쓰고, 아니면 설정된 엔드포인트를 씁니다.",
    },
    Message {
        id: "settings.dictation_engine_endpoint",
        source: "Endpoint",
        ko: "엔드포인트",
    },
    Message {
        id: "settings.dictation_engine_local",
        source: "Local Whisper",
        ko: "로컬 Whisper",
    },
    Message {
        id: "settings.dictation_lang_auto",
        source: "Detect automatically",
        ko: "자동 감지",
    },
    Message {
        id: "settings.dictation_lang_de",
        source: "German",
        ko: "독일어",
    },
    Message {
        id: "settings.dictation_lang_en",
        source: "English",
        ko: "영어",
    },
    Message {
        id: "settings.dictation_lang_es",
        source: "Spanish",
        ko: "스페인어",
    },
    Message {
        id: "settings.dictation_lang_fr",
        source: "French",
        ko: "프랑스어",
    },
    Message {
        id: "settings.dictation_lang_ja",
        source: "Japanese",
        ko: "일본어",
    },
    Message {
        id: "settings.dictation_lang_ko",
        source: "Korean",
        ko: "한국어",
    },
    Message {
        id: "settings.dictation_lang_zh",
        source: "Chinese",
        ko: "중국어",
    },
    Message {
        id: "settings.dictation_language",
        source: "Dictation language",
        ko: "받아쓰기 언어",
    },
    Message {
        id: "settings.dictation_language_desc",
        source: "Language hint for the transcriber; automatic lets the model detect it.",
        ko: "전사기에 전달할 언어 힌트입니다. 자동은 모델이 감지하게 둡니다.",
    },
    Message {
        id: "settings.dictation_local_model_missing",
        source: "Local Whisper: {bin} found; model file not found at {path}",
        ko: "로컬 Whisper: {bin} 발견, {path}에서 모델 파일을 찾을 수 없음",
    },
    Message {
        id: "settings.dictation_local_no_model",
        source: "Local Whisper: {bin} found; set the model path below",
        ko: "로컬 Whisper: {bin} 발견, 아래에 모델 경로를 지정하세요",
    },
    Message {
        id: "settings.dictation_local_none",
        source: "Local Whisper: whisper-cli not found. Install whisper.cpp to transcribe on this machine.",
        ko: "로컬 Whisper: whisper-cli를 찾을 수 없습니다. 이 기기에서 전사하려면 whisper.cpp를 설치하세요.",
    },
    Message {
        id: "settings.dictation_local_ready",
        source: "Local Whisper: {bin} ready with {model}",
        ko: "로컬 Whisper: {bin} 준비됨, 모델 {model}",
    },
    Message {
        id: "settings.dictation_model",
        source: "Transcription model",
        ko: "전사 모델",
    },
    Message {
        id: "settings.dictation_model_desc",
        source: "Model name sent to the endpoint; whisper-1 when empty.",
        ko: "엔드포인트에 보낼 모델 이름입니다. 비우면 whisper-1입니다.",
    },
    Message {
        id: "settings.dictation_model_placeholder",
        source: "whisper-1",
        ko: "whisper-1",
    },
    Message {
        id: "settings.dictation_not_checked",
        source: "Not checked yet. Open this pane or press Detect again.",
        ko: "아직 확인하지 않았습니다. 이 창을 열거나 다시 감지를 누르세요.",
    },
    Message {
        id: "settings.dictation_permission_note",
        source: "Microphone access is asked the first time a recorder starts. If the system blocks it, allow Lumen and the recorder or terminal app in system privacy settings.",
        ko: "녹음기가 처음 시작할 때 마이크 접근을 요청합니다. 시스템이 막으면 개인정보 설정에서 Lumen과 녹음기 또는 터미널 앱을 허용하세요.",
    },
    Message {
        id: "settings.dictation_privacy_note",
        source: "Audio is recorded to a temporary WAV and removed after transcription. Local Whisper keeps it on this machine; the endpoint uploads the clip to the configured server with your provider key.",
        ko: "오디오는 임시 WAV로 녹음되어 전사 후 삭제됩니다. 로컬 Whisper는 이 기기 안에서 처리하고, 엔드포인트는 제공자 키로 설정된 서버에 파일을 업로드합니다.",
    },
    Message {
        id: "settings.dictation_privacy_title",
        source: "Dictation privacy",
        ko: "받아쓰기 개인정보",
    },
    Message {
        id: "settings.dictation_recorders_arg0",
        source: "Microphone recorder: {names}",
        ko: "마이크 녹음기: {names}",
    },
    Message {
        id: "settings.dictation_recorders_none",
        source: "Microphone recorder: none found. Install ffmpeg or sox.",
        ko: "마이크 녹음기: 찾을 수 없음. ffmpeg 또는 sox를 설치하세요.",
    },
    Message {
        id: "settings.dictation_silence_stop",
        source: "Stop after silence",
        ko: "무음 시 자동 종료",
    },
    Message {
        id: "settings.dictation_silence_stop_desc",
        source: "End a recording after about a second of silence once speech was heard. Hold-to-talk still ends on key release.",
        ko: "말소리가 감지된 뒤 약 1초 동안 조용하면 녹음을 끝냅니다. 길게 누르기 받아쓰기는 키를 놓을 때도 끝납니다.",
    },
    Message {
        id: "settings.dictation_whisper_model",
        source: "Whisper model path",
        ko: "Whisper 모델 경로",
    },
    Message {
        id: "settings.dictation_whisper_model_desc",
        source: "Path to a whisper.cpp ggml model file, such as ggml-base.bin.",
        ko: "ggml-base.bin 같은 whisper.cpp ggml 모델 파일 경로입니다.",
    },
    Message {
        id: "settings.dictation_whisper_model_placeholder",
        source: "Path to ggml model",
        ko: "ggml 모델 경로",
    },
    Message {
        id: "settings.diffs",
        source: "Diffs",
        ko: "diff",
    },
    Message {
        id: "settings.dim",
        source: "Dim",
        ko: "흐리게",
    },
    Message {
        id: "settings.dir_size",
        source: "{dir} · {size}",
        ko: "{dir} · {size}",
    },
    Message {
        id: "settings.disable",
        source: "Disable",
        ko: "끄기",
    },
    Message {
        id: "settings.disabled",
        source: "disabled",
        ko: "사용 안 함",
    },
    Message {
        id: "settings.disabled_2",
        source: "Disabled",
        ko: "비활성",
    },
    Message {
        id: "settings.disabled_every_keystroke_waits_for_the_remote_host_to",
        source: "Disabled. Every keystroke waits for the remote host to echo it.",
        ko: "사용 안 함. 모든 키 입력이 원격 호스트의 에코를 기다립니다.",
    },
    Message {
        id: "settings.discovered_discovered_active_active",
        source: "{discovered} discovered · {active} active",
        ko: "{discovered}개 발견 · {active}개 사용 중",
    },
    Message {
        id: "settings.discrete_wheel_reports_for_full_screen_terminal_apps",
        source: "Discrete wheel reports for full-screen terminal apps.",
        ko: "전체 화면 터미널 앱에 개별 휠 이벤트를 보냅니다.",
    },
    Message {
        id: "settings.display_sixel_iterm2_iip_and_kitty_graphics_in_terminals",
        source: "Display SIXEL, iTerm2 (IIP) and Kitty graphics in terminals.",
        ko: "터미널에서 SIXEL, iTerm2(IIP), Kitty 그래픽을 표시합니다.",
    },
    Message {
        id: "settings.do_not_disturb",
        source: "Do not disturb",
        ko: "방해 금지",
    },
    Message {
        id: "settings.dotenv_file",
        source: "Dotenv file",
        ko: "Dotenv 파일",
    },
    Message {
        id: "settings.dotenv_state",
        source: "{path} — {state}",
        ko: "{path} — {state}",
    },
    Message {
        id: "settings.drop_um_uh_and_er_from_english_dictation_before_it",
        source: "Drop \\u{201c}um\\u{201d}, \\u{201c}uh\\u{201d} and \\u{201c}er\\u{201d} from English dictation before it reaches the message box.",
        ko: "영어 음성 받아쓰기에서 \\u{201c}음\\u{201d}, \\u{201c}어\\u{201d}, \\u{201c}에\\u{201d} 같은 군말을 메시지 입력창에 넣기 전에 제거합니다.",
    },
    Message {
        id: "settings.edit",
        source: "Edit",
        ko: "편집",
    },
    Message {
        id: "settings.edit_account_profile_name",
        source: "Edit account profile {name}",
        ko: "{name} 계정 프로필 편집",
    },
    Message {
        id: "settings.edit_mcp_server",
        source: "Edit MCP server",
        ko: "MCP 서버 편집",
    },
    Message {
        id: "settings.edit_mcp_server_name",
        source: "Edit MCP server {name}",
        ko: "{name} MCP 서버 편집",
    },
    Message {
        id: "settings.editing",
        source: "Editing",
        ko: "편집",
    },
    Message {
        id: "settings.editing_id",
        source: "Editing {id}",
        ko: "편집 중 {id}",
    },
    Message {
        id: "settings.editing_keys_are_stored_only_in_the_private_provider_config_file",
        source: "{editing}. Keys are stored only in the private provider config file.",
        ko: "{editing}. 키는 비공개 제공자 설정 파일에만 저장됩니다.",
    },
    Message {
        id: "settings.editor",
        source: "Editor",
        ko: "편집기",
    },
    Message {
        id: "settings.editor_font_family",
        source: "Editor font family",
        ko: "편집기 글꼴 모음",
    },
    Message {
        id: "settings.editor_font_ligatures",
        source: "Editor font ligatures",
        ko: "편집기 글꼴 합자",
    },
    Message {
        id: "settings.editor_font_size",
        source: "Editor font size",
        ko: "편집기 글꼴 크기",
    },
    Message {
        id: "settings.editor_font_weight",
        source: "Editor font weight",
        ko: "편집기 글꼴 굵기",
    },
    Message {
        id: "settings.editor_keybindings",
        source: "Editor keybindings",
        ko: "편집기 키 바인딩",
    },
    Message {
        id: "settings.editor_line_height",
        source: "Editor line height",
        ko: "편집기 줄 높이",
    },
    Message {
        id: "settings.ember",
        source: "Ember",
        ko: "엠버",
    },
    Message {
        id: "settings.empties_the_notification_inbox",
        source: "Empties the notification inbox.",
        ko: "받은 알림을 비웁니다.",
    },
    Message {
        id: "settings.enable",
        source: "Enable",
        ko: "켜기",
    },
    Message {
        id: "settings.enable_mobile_emulator",
        source: "Enable mobile emulator",
        ko: "모바일 에뮬레이터 사용",
    },
    Message {
        id: "settings.enabled",
        source: "enabled",
        ko: "사용 중",
    },
    Message {
        id: "settings.end_non_empty_files_with_a_line_break_when_you_save_off",
        source: "End non-empty files with a line break when you save. Off by default.",
        ko: "저장할 때 내용이 있는 파일을 줄바꿈으로 끝냅니다. 기본값은 꺼짐입니다.",
    },
    Message {
        id: "settings.enter_a_name_on_path_or_an_executable_path_lumen",
        source: "Enter a name on PATH or an executable path. Lumen launches a login shell.",
        ko: "PATH의 이름이나 실행 파일 경로를 입력하세요. 로그인 셸로 실행합니다.",
    },
    Message {
        id: "settings.env_config_toml",
        source: ".env*, config/*.toml",
        ko: ".env*, config/*.toml",
    },
    Message {
        id: "settings.environment_doctor",
        source: "Environment doctor",
        ko: "환경 점검",
    },
    Message {
        id: "settings.environment_or_headers",
        source: "Environment or headers",
        ko: "환경 변수 또는 헤더",
    },
    Message {
        id: "settings.environment_variables",
        source: "Environment variables",
        ko: "환경 변수",
    },
    Message {
        id: "settings.errors",
        source: "Errors",
        ko: "오류",
    },
    Message {
        id: "settings.events",
        source: "Events",
        ko: "이벤트",
    },
    Message {
        id: "settings.every_emulator_tab",
        source: "Every emulator tab",
        ko: "모든 에뮬레이터 탭",
    },
    Message {
        id: "settings.export",
        source: "Export",
        ko: "내보내기",
    },
    Message {
        id: "settings.export_keybindings_to_file",
        source: "Export keybindings to keybindings-export.json and copy its path",
        ko: "단축키를 keybindings-export.json으로 내보내고 경로를 복사합니다",
    },
    Message {
        id: "settings.extra_multiplier_while_scrolling_with_a_modifier_key",
        source: "Extra multiplier while scrolling with a modifier key.",
        ko: "보조 키를 누른 채 스크롤할 때의 추가 배율입니다.",
    },
    Message {
        id: "settings.fast",
        source: "Fast",
        ko: "빠르게",
    },
    Message {
        id: "settings.files",
        source: "files",
        ko: "files",
    },
    Message {
        id: "settings.files_diffs_and_the_open_file_on_the_right",
        source: "Files, diffs and the open file on the right.",
        ko: "오른쪽의 파일, 변경 내용, 열린 파일입니다.",
    },
    Message {
        id: "settings.fish_nu_or_bin_zsh",
        source: "fish, nu, or /bin/zsh",
        ko: "fish, nu 또는 /bin/zsh",
    },
    Message {
        id: "settings.focus_follows_mouse",
        source: "Focus follows mouse",
        ko: "마우스를 따라 포커스 이동",
    },
    Message {
        id: "settings.font_line_height_palette_and_imported_colour_schemes",
        source: "Font, line height, palette and imported colour schemes.",
        ko: "글꼴, 줄 높이, 팔레트, 가져온 색 구성입니다.",
    },
    Message {
        id: "settings.forget_workspace_trust",
        source: "Forget workspace trust",
        ko: "워크스페이스 신뢰 지우기",
    },
    Message {
        id: "settings.forgets_recent_files_and_workspaces",
        source: "Forgets recent files and workspaces.",
        ko: "최근 파일과 워크스페이스 기록을 지웁니다.",
    },
    Message {
        id: "settings.format_on_save",
        source: "Format on save",
        ko: "저장 시 포맷",
    },
    Message {
        id: "settings.found",
        source: "Found",
        ko: "찾음",
    },
    Message {
        id: "settings.found_total",
        source: "{found} / {total}",
        ko: "{found} / {total}",
    },
    Message {
        id: "settings.full",
        source: "Full",
        ko: "Full",
    },
    Message {
        id: "settings.general",
        source: "General",
        ko: "일반",
    },
    Message {
        id: "settings.general.auto_save",
        source: "Auto save",
        ko: "자동 저장",
    },
    Message {
        id: "settings.general.auto_save_desc",
        source: "Save edits after a short pause.",
        ko: "입력을 잠시 멈추면 편집 내용을 저장합니다.",
    },
    Message {
        id: "settings.general.confirm_close_pinned",
        source: "Closing a pinned tab",
        ko: "고정된 탭 닫기",
    },
    Message {
        id: "settings.general.confirm_close_running",
        source: "Closing a running chat or terminal",
        ko: "실행 중인 채팅 또는 터미널 닫기",
    },
    Message {
        id: "settings.general.confirm_close_running_desc",
        source: "Ask before stopping an agent or command that is still running.",
        ko: "아직 실행 중인 에이전트나 명령을 멈추기 전에 확인합니다.",
    },
    Message {
        id: "settings.general.confirm_delete_automation",
        source: "Deleting an automation",
        ko: "자동화 삭제",
    },
    Message {
        id: "settings.general.confirm_delete_workspace",
        source: "Deleting a workspace",
        ko: "워크스페이스 삭제",
    },
    Message {
        id: "settings.general.confirmations",
        source: "Confirmations",
        ko: "확인 대화상자",
    },
    Message {
        id: "settings.general.editor_link",
        source: "Editor and diffs",
        ko: "편집기와 diff",
    },
    Message {
        id: "settings.general.editor_link_desc",
        source: "Font size, wrapping, keybindings and formatting",
        ko: "글꼴 크기, 줄 바꿈, 키 바인딩, 서식",
    },
    Message {
        id: "settings.general.interface",
        source: "Interface",
        ko: "인터페이스",
    },
    Message {
        id: "settings.general.no_apps",
        source: "No apps added",
        ko: "추가한 앱 없음",
    },
    Message {
        id: "settings.general.open_in",
        source: "Open in",
        ko: "열기 앱",
    },
    Message {
        id: "settings.general.open_in_desc",
        source: "Apps in a workspace’s Open in menu",
        ko: "워크스페이스의 열기 메뉴에 표시되는 앱",
    },
    Message {
        id: "settings.general.preview_tabs",
        source: "Preview tabs",
        ko: "미리보기 탭",
    },
    Message {
        id: "settings.general.preview_tabs_desc",
        source: "Single-click to reuse a preview tab until you edit or pin it.",
        ko: "한 번 클릭하면 편집하거나 고정할 때까지 미리보기 탭을 재사용합니다.",
    },
    Message {
        id: "settings.general.tab_order",
        source: "Tab order",
        ko: "탭 순서",
    },
    Message {
        id: "settings.general.tab_order_desc",
        source: "Cycle through tabs by last use or by position.",
        ko: "마지막으로 사용한 순서 또는 위치 순서로 탭을 전환합니다.",
    },
    Message {
        id: "settings.general.tabs",
        source: "Tabs",
        ko: "탭",
    },
    Message {
        id: "settings.general.workspace_folder",
        source: "Workspace folder",
        ko: "워크스페이스 폴더",
    },
    Message {
        id: "settings.general.workspaces",
        source: "Workspaces",
        ko: "워크스페이스",
    },
    Message {
        id: "settings.general.worktree_sources",
        source: "Worktrees from other tools",
        ko: "다른 도구의 워크트리",
    },
    Message {
        id: "settings.general.worktree_sources_desc",
        source: "Claude Code, GSD and other locations",
        ko: "Claude Code, GSD 및 기타 위치",
    },
    Message {
        id: "settings.generate_a_qr_code_then_scan_it_with_lumen_mobile_the",
        source: "Generate a QR code, then scan it with Lumen Mobile. The phone must be on this Wi-Fi or reachable over Tailscale.",
        ko: "QR 코드를 만든 뒤 Lumen Mobile로 스캔하세요. 휴대폰이 같은 Wi-Fi이거나 Tailscale로 연결되어야 합니다.",
    },
    Message {
        id: "settings.generate_qr_code",
        source: "Generate QR code",
        ko: "QR 코드 만들기",
    },
    Message {
        id: "settings.git",
        source: "Git",
        ko: "Git",
    },
    Message {
        id: "settings.git_author_name_and_email_from_your_configuration",
        source: "Git author name and email from your configuration.",
        ko: "설정의 Git 작성자 이름과 이메일입니다.",
    },
    Message {
        id: "settings.git_identity",
        source: "Git identity",
        ko: "Git 신원",
    },
    Message {
        id: "settings.give_the_inspector_more_room_next_to_the_chat",
        source: "Give the inspector more room next to the chat.",
        ko: "채팅 옆 인스펙터를 더 넓게 씁니다.",
    },
    Message {
        id: "settings.gpu_acceleration",
        source: "GPU acceleration",
        ko: "GPU 가속",
    },
    Message {
        id: "settings.hidden_more_keep_typing_to_narrow",
        source: "{hidden} more · keep typing to narrow",
        ko: "{hidden}개 더 있음 · 계속 입력해 좁히세요",
    },
    Message {
        id: "settings.hooks_and_mcp_servers_must_be_trusted_again_in_every_workspace",
        source: "Hooks and MCP servers must be trusted again in every workspace.",
        ko: "모든 워크스페이스에서 훅과 MCP 서버를 다시 신뢰해야 합니다.",
    },
    Message {
        id: "settings.hovering_a_terminal_pane_activates_it_without_a_click",
        source: "Hovering a terminal pane activates it without a click.",
        ko: "터미널 창 위에 마우스를 올리면 클릭 없이 활성화됩니다.",
    },
    Message {
        id: "settings.how_automations_work",
        source: "How automations work",
        ko: "자동화 작동 방식",
    },
    Message {
        id: "settings.how_automations_work_2",
        source: "How Automations work",
        ko: "자동화 작동 방식",
    },
    Message {
        id: "settings.how_long_the_editor_waits_after_your_last_edit_before_saving_automatic",
        source: "How long the editor waits after your last edit before saving automatically.",
        ko: "마지막 편집 뒤 자동 저장까지 편집기가 기다리는 시간입니다.",
    },
    Message {
        id: "settings.how_markdown_files_open_in_the_viewer_the_header_toggle_still_switches",
        source: "How Markdown files open in the viewer. The header toggle still switches the open file.",
        ko: "뷰어에서 Markdown 파일을 여는 방식입니다. 헤더 토글로 열린 파일을 바꿀 수 있습니다.",
    },
    Message {
        id: "settings.how_much_the_model_thinks_before_it_answers",
        source: "How much the model thinks before it answers.",
        ko: "답하기 전에 모델이 얼마나 생각할지 정합니다.",
    },
    Message {
        id: "settings.how_mutating_build_mode_tools_are_approved",
        source: "How mutating Build-mode tools are approved.",
        ko: "Build 모드에서 변경 도구를 승인하는 방식입니다.",
    },
    Message {
        id: "settings.how_the_server_appears_in_tool_names",
        source: "How the server appears in tool names.",
        ko: "도구 이름에 표시되는 서버 이름입니다.",
    },
    Message {
        id: "settings.https_v1",
        source: "https://…/v1",
        ko: "https://…/v1",
    },
    Message {
        id: "settings.identity",
        source: "Identity",
        ko: "신원",
    },
    Message {
        id: "settings.image_previews_in_pane_headers",
        source: "Image previews in pane headers",
        ko: "창 헤더 이미지 미리보기",
    },
    Message {
        id: "settings.import",
        source: "Import",
        ko: "가져오기",
    },
    Message {
        id: "settings.import_colour_scheme",
        source: "Import colour scheme",
        ko: "색상 구성 가져오기",
    },
    Message {
        id: "settings.import_keybindings_from_path",
        source: "Import keybindings from this keybindings.json path",
        ko: "이 keybindings.json 경로에서 단축키를 가져옵니다",
    },
    Message {
        id: "settings.include_globs",
        source: "Include globs",
        ko: "포함 글롭",
    },
    Message {
        id: "settings.increase_auto_save_delay",
        source: "Increase auto save delay",
        ko: "자동 저장 지연 늘리기",
    },
    Message {
        id: "settings.increase_font_size",
        source: "Increase font size",
        ko: "글꼴 크기 늘리기",
    },
    Message {
        id: "settings.increase_font_weight",
        source: "Increase font weight",
        ko: "글꼴 굵기 늘리기",
    },
    Message {
        id: "settings.increase_line_height",
        source: "Increase line height",
        ko: "줄 높이 늘리기",
    },
    Message {
        id: "settings.inline_images",
        source: "Inline images",
        ko: "인라인 이미지",
    },
    Message {
        id: "settings.insert_final_newline",
        source: "Insert final newline",
        ko: "마지막 줄바꿈 넣기",
    },
    Message {
        id: "settings.inspector",
        source: "Inspector",
        ko: "인스펙터",
    },
    Message {
        id: "settings.install_lumen_mobile_from_the_app_store_or_google_play",
        source: "Install Lumen Mobile from the App Store or Google Play",
        ko: "App Store 또는 Google Play에서 Lumen Mobile 설치",
    },
    Message {
        id: "settings.its_run_history_is_deleted_too",
        source: "Its run history is deleted too.",
        ko: "실행 기록도 함께 삭제됩니다.",
    },
    Message {
        id: "settings.its_setup_script_runs_in_new_worktrees",
        source: "its setup script runs in new worktrees",
        ko: "새 워크트리에서 설정 스크립트를 실행합니다",
    },
    Message {
        id: "settings.jis_yen_to_backslash",
        source: "JIS Yen (¥) to Backslash (\\\\)",
        ko: "JIS 엔(¥) 키를 백슬래시(\\\\)로 입력",
    },
    Message {
        id: "settings.jump_to_the_latest_output_when_you_type_in_a_scrolled",
        source: "Jump to the latest output when you type in a scrolled-up terminal.",
        ko: "위로 스크롤한 터미널에서 입력하면 최신 출력으로 이동합니다.",
    },
    Message {
        id: "settings.keep_at_phone_size_default",
        source: "Keep at phone size (default)",
        ko: "휴대폰 크기 유지 (기본)",
    },
    Message {
        id: "settings.keep_computer_awake",
        source: "Keep computer awake",
        ko: "컴퓨터 깨어 있게 유지",
    },
    Message {
        id: "settings.keep_the_automations_button_in_the_left_rail_the",
        source: "Keep the Automations button in the left rail. The Automations page stays in Settings.",
        ko: "왼쪽 레일에 자동화 버튼을 둡니다. 자동화 페이지는 설정에 남습니다.",
    },
    Message {
        id: "settings.keep_the_phone_size_to_avoid_reflowing_the_terminal",
        source: "Keep the phone size to avoid reflowing the terminal when you disconnect.",
        ko: "연결을 끊을 때 터미널이 다시 흐르지 않도록 휴대폰 크기를 유지합니다.",
    },
    Message {
        id: "settings.key_one_key_two",
        source: "key-one, key-two",
        ko: "key-one, key-two",
    },
    Message {
        id: "settings.key_storage",
        source: "API key storage",
        ko: "API 키 보관",
    },
    Message {
        id: "settings.key_value_pairs_headers_for_a_url",
        source: "KEY=VALUE pairs (headers for a URL).",
        ko: "KEY=VALUE 쌍 (URL이면 헤더)",
    },
    Message {
        id: "settings.keybindings_path",
        source: "Path to a keybindings.json file",
        ko: "keybindings.json 파일 경로",
    },
    Message {
        id: "settings.keyboard_shortcuts",
        source: "Keyboard shortcuts",
        ko: "키보드 단축키",
    },
    Message {
        id: "settings.language",
        source: "Language",
        ko: "언어",
    },
    Message {
        id: "settings.language_of_the_app_system_follows_your_locale",
        source: "Language of the app. System follows your locale.",
        ko: "앱 전체에 쓰는 언어입니다. 시스템은 로캘을 따릅니다.",
    },
    Message {
        id: "settings.language_of_the_settings_page",
        source: "Language of the Settings page.",
        ko: "설정 화면에 쓰는 언어입니다.",
    },
    Message {
        id: "settings.language_sleep_menu_bar_and_onboarding_for_this_app",
        source: "Language, sleep, menu bar and onboarding for this app.",
        ko: "이 앱의 언어, 절전, 메뉴 막대, 온보딩입니다.",
    },
    Message {
        id: "settings.last_seen_ago_ago",
        source: "last seen {ago} ago",
        ko: "마지막 접속 {ago} 전",
    },
    Message {
        id: "settings.layout",
        source: "Layout",
        ko: "레이아웃",
    },
    Message {
        id: "settings.layout_new_diffs_open_in_the_diff_header_toggle_still_switches_the_ope",
        source: "Layout new diffs open in. The diff header toggle still switches the open file.",
        ko: "새 diff가 열리는 배치입니다. diff 헤더 토글로 열린 파일을 바꿀 수 있습니다.",
    },
    Message {
        id: "settings.leave_the_pane_as_it_is",
        source: "Leave the pane as it is",
        ko: "창을 그대로 둠",
    },
    Message {
        id: "settings.left",
        source: "Left",
        ko: "왼쪽",
    },
    Message {
        id: "settings.let_terminal_apps_write_to_your_clipboard_like_tmux_and",
        source: "Let terminal apps write to your clipboard, like tmux and nvim copy commands.",
        ko: "tmux, nvim 복사 명령처럼 터미널 앱이 클립보드에 쓰도록 허용합니다.",
    },
    Message {
        id: "settings.license",
        source: "License",
        ko: "라이선스",
    },
    Message {
        id: "settings.light",
        source: "Light",
        ko: "라이트",
    },
    Message {
        id: "settings.limits_your_running_terminals_while_keeping_the_most",
        source: "Limits your running terminals while keeping the most recently used ones alive.",
        ko: "최근 사용한 터미널을 유지하며 실행 중인 터미널 수를 제한합니다.",
    },
    Message {
        id: "settings.line_endings",
        source: "Line endings",
        ko: "줄바꿈",
    },
    Message {
        id: "settings.listening_url",
        source: "Listening · {url}",
        ko: "수신 중 · {url}",
    },
    Message {
        id: "settings.local_discovery",
        source: "Local discovery",
        ko: "로컬 검색",
    },
    Message {
        id: "settings.local_discovery_info",
        source: "Advertised as _lumen._tcp on local while the companion runs, so the phone app and CLI can find it.",
        ko: "컴패니언이 실행되는 동안 로컬 네트워크에 _lumen._tcp로 광고되어 휴대폰 앱과 CLI가 찾을 수 있습니다.",
    },
    Message {
        id: "settings.local_discovery_missing",
        source: "No mDNS publisher found (dns-sd on macOS, avahi-publish-service on Linux).",
        ko: "mDNS 게시자를 찾을 수 없습니다 (macOS는 dns-sd, Linux는 avahi-publish-service).",
    },
    Message {
        id: "settings.local_discovery_not_advertised",
        source: "Not advertised: {error}",
        ko: "광고하지 않음: {error}",
    },
    Message {
        id: "settings.local_network",
        source: "Local network",
        ko: "로컬 네트워크",
    },
    Message {
        id: "settings.local_network_serves_plain_http_use_it_on_a_network_you_trust",
        source: "Local network serves HTTPS with a certificate from this computer's local CA; install that certificate on the phone once.",
        ko: "로컬 네트워크는 이 컴퓨터의 로컬 루트 인증서로 HTTPS를 제공합니다. 휴대폰에 그 인증서를 한 번 설치하세요.",
    },
    Message {
        id: "settings.local_time_the_do_not_disturb_schedule_ends",
        source: "Local time the do-not-disturb schedule ends.",
        ko: "방해 금지 일정이 끝나는 현지 시간입니다.",
    },
    Message {
        id: "settings.local_time_the_do_not_disturb_schedule_starts",
        source: "Local time the do-not-disturb schedule starts.",
        ko: "방해 금지 일정이 시작되는 현지 시간입니다.",
    },
    Message {
        id: "settings.lumen",
        source: "Lumen",
        ko: "Lumen",
    },
    Message {
        id: "settings.lumen_is_up_to_date_newest_release_latest",
        source: "Lumen is up to date · newest release {latest}",
        ko: "최신 버전입니다 · 최신 릴리스 {latest}",
    },
    Message {
        id: "settings.lumen_mobile_apk_is_not_published_yet",
        source: "Lumen Mobile APK is not published yet",
        ko: "Lumen Mobile APK는 아직 공개되지 않았습니다",
    },
    Message {
        id: "settings.lumen_mobile_is_in_beta_pair_it_with_this_computer_to",
        source: "Lumen Mobile is in beta. Pair it with this computer to read sessions and answer approvals.",
        ko: "Lumen Mobile은 베타입니다. 이 컴퓨터와 페어링해 세션을 읽고 승인을 처리합니다.",
    },
    Message {
        id: "settings.lumen_mobile_is_not_on_the_app_store_yet",
        source: "Lumen Mobile is not on the App Store yet",
        ko: "Lumen Mobile은 아직 App Store에 없습니다",
    },
    Message {
        id: "settings.lumen_sends_no_telemetry_analytics_or_crash_reports",
        source: "Lumen sends no telemetry, analytics or crash reports.",
        ko: "Lumen은 원격 측정, 분석, 충돌 보고를 보내지 않습니다.",
    },
    Message {
        id: "settings.machine_name",
        source: "Machine name",
        ko: "컴퓨터 이름",
    },
    Message {
        id: "settings.manage_sessions",
        source: "Manage sessions",
        ko: "세션 관리",
    },
    Message {
        id: "settings.markdown",
        source: "Markdown",
        ko: "Markdown",
    },
    Message {
        id: "settings.match_terminal_palette_to_app_theme",
        source: "Match terminal palette to app theme",
        ko: "터미널 팔레트를 앱 테마에 맞추기",
    },
    Message {
        id: "settings.maximum_running_terminals",
        source: "Maximum running terminals",
        ko: "최대 실행 터미널 수",
    },
    Message {
        id: "settings.mcp_servers",
        source: "MCP servers",
        ko: "MCP 서버",
    },
    Message {
        id: "settings.mcp_servers_configured_on_this_computer",
        source: "MCP servers configured on this computer.",
        ko: "이 컴퓨터에 설정된 MCP 서버입니다.",
    },
    Message {
        id: "settings.mcp_servers_defined_in_this_workspace_s_mcp_json",
        source: "MCP servers defined in this workspace's .mcp.json.",
        ko: "이 워크스페이스의 .mcp.json에 정의된 MCP 서버입니다.",
    },
    Message {
        id: "settings.mdns_service",
        source: "mDNS service",
        ko: "mDNS 서비스",
    },
    Message {
        id: "settings.menu_bar",
        source: "Menu bar",
        ko: "메뉴 막대",
    },
    Message {
        id: "settings.menu_bar.hidden",
        source: "Hidden",
        ko: "숨김",
    },
    Message {
        id: "settings.menu_bar.in_window",
        source: "In window",
        ko: "창 안",
    },
    Message {
        id: "settings.menu_bar.native",
        source: "Native",
        ko: "시스템",
    },
    Message {
        id: "settings.menu_bar_mode_description",
        source: "Choose where the File, Edit, View, Go, Window and Help menus appear: the system menu bar (macOS), inside the window, or nowhere.",
        ko: "파일, 편집, 보기, 이동, 창, 도움말 메뉴를 시스템 메뉴 막대(macOS), 창 안, 숨김 중 어디에 둘지 고릅니다.",
    },
    Message {
        id: "settings.microphone_permission",
        source: "Microphone",
        ko: "마이크",
    },
    Message {
        id: "settings.microphone_permission_note",
        source: "Asked by the system the first time dictation starts; Lumen records through ffmpeg or sox.",
        ko: "받아쓰기를 처음 시작할 때 시스템이 권한을 요청합니다. Lumen은 ffmpeg 또는 sox로 녹음합니다.",
    },
    Message {
        id: "settings.midnight",
        source: "Midnight",
        ko: "미드나이트",
    },
    Message {
        id: "settings.missing",
        source: "missing",
        ko: "없음",
    },
    Message {
        id: "settings.mobile",
        source: "Mobile",
        ko: "모바일",
    },
    Message {
        id: "settings.mobile_companion",
        source: "Mobile companion",
        ko: "모바일 컴패니언",
    },
    Message {
        id: "settings.mobile_emulator",
        source: "Mobile emulator",
        ko: "모바일 에뮬레이터",
    },
    Message {
        id: "settings.mobile_emulator_agent_control_hint",
        source: "Enables agents to use Android emulator tools through the Lumen CLI. Requires an installed Android SDK.",
        ko: "에이전트가 Lumen CLI로 Android 에뮬레이터 도구를 쓰게 합니다. Android SDK가 필요합니다.",
    },
    Message {
        id: "settings.mode",
        source: "Mode",
        ko: "모드",
    },
    Message {
        id: "settings.model",
        source: "Model",
        ko: "모델",
    },
    Message {
        id: "settings.model_id_selected_when_this_profile_is_chosen",
        source: "Model id selected when this profile is chosen.",
        ko: "이 프로필을 선택할 때 쓰는 모델 ID입니다.",
    },
    Message {
        id: "settings.model_new_messages_are_sent_to",
        source: "Model new messages are sent to.",
        ko: "새 메시지를 보내는 모델입니다.",
    },
    Message {
        id: "settings.model_picker",
        source: "Model picker",
        ko: "모델 선택기",
    },
    Message {
        id: "settings.model_reasoning_effort_mode_and_approval_for_new_chats",
        source: "Model, reasoning effort, mode and approval for new chats.",
        ko: "새 채팅의 모델, 추론 강도, 모드, 승인 정책입니다.",
    },
    Message {
        id: "settings.models",
        source: "Models",
        ko: "모델",
    },
    Message {
        id: "settings.monospace_family_for_the_terminal_grid_missing_fonts_fall_back_t",
        source: "Monospace family for the terminal grid. Missing fonts fall back to the built-in face.",
        ko: "터미널 격자용 고정폭 글꼴입니다. 없는 글꼴은 내장 글꼴로 대체합니다.",
    },
    Message {
        id: "settings.more_keep_typing_to_narrow",
        source: "more · keep typing to narrow",
        ko: "더 있음 · 계속 입력해 좁히세요",
    },
    Message {
        id: "settings.most_installed",
        source: "Most installed",
        ko: "설치 많은 순",
    },
    Message {
        id: "settings.mute_a_workspace_from_its_repository_settings",
        source: "Mute a workspace from its Repository settings.",
        ko: "워크스페이스 알림은 저장소 설정에서 끌 수 있습니다.",
    },
    Message {
        id: "settings.mute_notifications_and_inspect_files_copied_into_worktrees",
        source: "Mute notifications and inspect files copied into worktrees.",
        ko: "알림을 끄고 워크트리로 복사된 파일을 확인합니다.",
    },
    Message {
        id: "settings.mute_this_workspace",
        source: "Mute this workspace",
        ko: "이 워크스페이스 알림 끄기",
    },
    Message {
        id: "settings.mute_while_focused",
        source: "Mute while focused",
        ko: "창이 활성일 때 소리 끄기",
    },
    Message {
        id: "settings.muted_workspaces",
        source: "Muted workspaces",
        ko: "알림을 끈 워크스페이스",
    },
    Message {
        id: "settings.my_mac",
        source: "My Mac",
        ko: "내 Mac",
    },
    Message {
        id: "settings.n_plural_one_changed_file_other_changed_files",
        source: "{n, plural, one {# changed file} other {# changed files}}",
        ko: "변경된 파일 {n}개",
    },
    Message {
        id: "settings.n_plural_one_finding_other_findings_cargo_check",
        source: "{n, plural, one {# finding} other {# findings}} · cargo check",
        ko: "{n}개 항목 · cargo check",
    },
    Message {
        id: "settings.n_plural_one_workspace_muted_other_workspaces_muted",
        source: "{n, plural, one {# workspace muted} other {# workspaces muted}}",
        ko: "{n}개 워크스페이스 알림 끔",
    },
    Message {
        id: "settings.n_plural_one_worktree_other_worktrees",
        source: "{n, plural, one {# worktree} other {# worktrees}}",
        ko: "워크트리 {n}개",
    },
    Message {
        id: "settings.n_plural_one_worktreeinclude_lists_path_copied_into_new_worktree",
        source: "{n, plural, one {.worktreeinclude lists # path copied into new worktrees} other {.worktreeinclude lists # paths copied into new worktrees}}",
        ko: ".worktreeinclude: 새 워크트리에 복사할 경로 {n}개",
    },
    Message {
        id: "settings.n_registered",
        source: "{n} registered",
        ko: "{n}개 등록됨",
    },
    Message {
        id: "settings.name",
        source: "Name",
        ko: "이름",
    },
    Message {
        id: "settings.name_members_plural_one_repo_other_repos",
        source: "{name} · {members, plural, one {# repo} other {# repos}}",
        ko: "{name} · 저장소 {members}개",
    },
    Message {
        id: "settings.named_terminal_palette_for_background_text_and_the_sixteen_ansi",
        source: "Named terminal palette for background, text and the sixteen ANSI colours.",
        ko: "배경, 글자, 16가지 ANSI 색을 지정한 이름 있는 터미널 팔레트입니다.",
    },
    Message {
        id: "settings.narrow_sidebar",
        source: "Narrow sidebar",
        ko: "사이드바 좁히기",
    },
    Message {
        id: "settings.network",
        source: "Network",
        ko: "네트워크",
    },
    Message {
        id: "settings.network_access",
        source: "Network access",
        ko: "네트워크 접근",
    },
    Message {
        id: "settings.network_use",
        source: "Network use",
        ko: "네트워크 사용",
    },
    Message {
        id: "settings.new_blank",
        source: "New blank",
        ko: "새로 만들기",
    },
    Message {
        id: "settings.new_code",
        source: "New code",
        ko: "새 코드",
    },
    Message {
        id: "settings.new_profile",
        source: "New profile",
        ko: "새 프로필",
    },
    Message {
        id: "settings.next_colour_theme",
        source: "Next colour theme",
        ko: "다음 색상 테마",
    },
    Message {
        id: "settings.next_profile",
        source: "Next profile",
        ko: "다음 프로필",
    },
    Message {
        id: "settings.no_automations_yet",
        source: "No automations yet",
        ko: "아직 자동화가 없습니다",
    },
    Message {
        id: "settings.no_desktop_notifications_from_this_workspace",
        source: "No desktop notifications from this workspace.",
        ko: "이 워크스페이스에서는 데스크톱 알림을 보내지 않습니다.",
    },
    Message {
        id: "settings.no_file",
        source: "No file",
        ko: "파일 없음",
    },
    Message {
        id: "settings.no_key_configured",
        source: "no key configured",
        ko: "키가 설정되지 않음",
    },
    Message {
        id: "settings.no_lumen_hooks_json_in_this_workspace",
        source: "No .lumen/hooks.json in this workspace",
        ko: "이 워크스페이스에 .lumen/hooks.json이 없습니다",
    },
    Message {
        id: "settings.no_lumen_repo_json_in_this_repository",
        source: "No .lumen/repo.json in this repository",
        ko: "이 저장소에 .lumen/repo.json이 없습니다",
    },
    Message {
        id: "settings.no_mcp_json_in_this_workspace",
        source: "No mcp.json in this workspace",
        ko: "이 워크스페이스에 mcp.json이 없습니다",
    },
    Message {
        id: "settings.no_mcp_servers_configured",
        source: "No MCP servers configured",
        ko: "설정된 MCP 서버가 없습니다",
    },
    Message {
        id: "settings.no_mcp_servers_on_this_computer",
        source: "No MCP servers on this computer",
        ko: "이 컴퓨터에 MCP 서버가 없습니다",
    },
    Message {
        id: "settings.no_multi_repo_projects_yet",
        source: "No multi-repo projects yet",
        ko: "아직 다중 저장소 프로젝트가 없습니다",
    },
    Message {
        id: "settings.no_origin_remote",
        source: "No origin remote",
        ko: "origin 원격 없음",
    },
    Message {
        id: "settings.no_phone_is_paired_yet",
        source: "No phone is paired yet.",
        ko: "연결된 휴대폰이 없습니다.",
    },
    Message {
        id: "settings.no_plugins_found",
        source: "No plugins found",
        ko: "플러그인을 찾을 수 없습니다",
    },
    Message {
        id: "settings.no_plugins_installed_yet",
        source: "No plugins installed yet",
        ko: "설치된 플러그인이 없습니다",
    },
    Message {
        id: "settings.no_profiles_yet",
        source: "No profiles yet",
        ko: "아직 프로필이 없습니다",
    },
    Message {
        id: "settings.no_provider_endpoints_configured",
        source: "No provider endpoints are configured.",
        ko: "설정된 제공자 엔드포인트가 없습니다.",
    },
    Message {
        id: "settings.no_provider_env_vars_set",
        source: "None set",
        ko: "설정된 항목 없음",
    },
    Message {
        id: "settings.no_rate_limit_or_quota_event_in_the_sessions_header_figures_from",
        source: "No rate-limit or quota event in the sessions. Header figures from the last provider response appear above when the adapter returns them.",
        ko: "세션에 속도 제한이나 할당량 이벤트가 없습니다. 어댑터가 반환하면 마지막 제공자 응답의 헤더 수치가 위에 표시됩니다.",
    },
    Message {
        id: "settings.no_sessions_stop_sessions_or_restart_the_desktop_app_to",
        source: "No sessions. Stop sessions or restart the desktop app to apply changes.",
        ko: "세션이 없습니다. 세션을 중지하거나 데스크톱 앱을 다시 시작하면 변경이 적용됩니다.",
    },
    Message {
        id: "settings.no_settings_match",
        source: "No settings match",
        ko: "일치하는 설정이 없습니다",
    },
    Message {
        id: "settings.no_settings_match_query",
        source: "No settings match “{query}”",
        ko: "‘{query}’에 해당하는 설정이 없습니다",
    },
    Message {
        id: "settings.no_update_channel_configured",
        source: "no update channel configured",
        ko: "업데이트 채널이 설정되지 않았습니다",
    },
    Message {
        id: "settings.no_workspace_is_muted",
        source: "No workspace is muted.",
        ko: "알림을 끈 워크스페이스가 없습니다.",
    },
    Message {
        id: "settings.no_worktreeinclude_file",
        source: "No .worktreeinclude file",
        ko: ".worktreeinclude 파일 없음",
    },
    Message {
        id: "settings.none",
        source: "None",
        ko: "없음",
    },
    Message {
        id: "settings.none_yet_set_one_with_worktree_set_comment",
        source: "None yet · set one with /worktree set --comment",
        ko: "아직 없음 · /worktree set --comment 명령으로 설정",
    },
    Message {
        id: "settings.normal",
        source: "Normal",
        ko: "보통",
    },
    Message {
        id: "settings.not_found",
        source: "Not found",
        ko: "찾을 수 없음",
    },
    Message {
        id: "settings.not_inside_a_git_repository",
        source: "Not inside a git repository",
        ko: "git 저장소가 아닙니다",
    },
    Message {
        id: "settings.not_run",
        source: "Not run",
        ko: "실행 안 함",
    },
    Message {
        id: "settings.not_set",
        source: "Not set",
        ko: "설정되지 않음",
    },
    Message {
        id: "settings.notification_backend",
        source: "How banners are delivered",
        ko: "배너 전달 방식",
    },
    Message {
        id: "settings.notification_permission",
        source: "Notifications",
        ko: "알림",
    },
    Message {
        id: "settings.notification_permission_note_short",
        source: "system permission is checked by the host",
        ko: "시스템 권한은 호스트가 확인합니다",
    },
    Message {
        id: "settings.notification_sounds",
        source: "Notification sounds",
        ko: "알림 소리",
    },
    Message {
        id: "settings.notifications",
        source: "Notifications",
        ko: "알림",
    },
    Message {
        id: "settings.notify_and_flash_the_pane_when_a_bell_rings_in_an_unfocused_term",
        source: "Notify and flash the pane when a bell rings in an unfocused terminal.",
        ko: "포커스 없는 터미널에서 벨이 울리면 알리고 창을 깜빡입니다.",
    },
    Message {
        id: "settings.npm_ci",
        source: "npm ci",
        ko: "npm ci",
    },
    Message {
        id: "settings.npx_or_https",
        source: "npx or https://…",
        ko: "npx 또는 https://…",
    },
    Message {
        id: "settings.off",
        source: "Off",
        ko: "꺼짐",
    },
    Message {
        id: "settings.on",
        source: "On",
        ko: "켜짐",
    },
    Message {
        id: "settings.only_new_emulator_tabs",
        source: "Only new emulator tabs",
        ko: "새 에뮬레이터 탭만",
    },
    Message {
        id: "settings.only_new_emulator_tabs_on_this_computer_use_the",
        source: "Only new emulator tabs on this computer use the selected mode.",
        ko: "이 컴퓨터의 새 에뮬레이터 탭에만 선택한 모드를 사용합니다.",
    },
    Message {
        id: "settings.only_the_model_provider_you_choose_and_the_tools_you_run_are_con",
        source: "Only the model provider you choose and the tools you run are contacted.",
        ko: "선택한 모델 제공자와 직접 실행한 도구에만 연결합니다.",
    },
    Message {
        id: "settings.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "settings.open_files_in_side_panel",
        source: "Open files in side panel",
        ko: "파일을 사이드 패널에서 열기",
    },
    Message {
        id: "settings.open_files_in_side_panel_desc",
        source: "Show files, Markdown previews and diffs in the right panel instead of as tabs next to your chats and terminals.",
        ko: "파일, 마크다운 미리보기, diff를 채팅·터미널 옆 탭 대신 오른쪽 패널에 표시합니다.",
    },
    Message {
        id: "settings.open_system_settings",
        source: "Open system settings",
        ko: "시스템 설정 열기",
    },
    Message {
        id: "settings.opengateway_endpoint_for_this_profile_empty_uses_the_default",
        source: "OpenGateway endpoint for this profile; empty uses the default.",
        ko: "이 프로필의 OpenGateway 엔드포인트입니다. 비우면 기본값을 씁니다.",
    },
    Message {
        id: "settings.opening_files",
        source: "Opening files",
        ko: "파일 열기",
    },
    Message {
        id: "settings.option_as_alt",
        source: "Option as Alt",
        ko: "Option을 Alt로",
    },
    Message {
        id: "settings.optional_id_name_entries_comma_or_newline_separated",
        source: "Optional `id=Name` entries, comma or newline separated.",
        ko: "선택 사항: `id=Name` 항목 (쉼표 또는 줄바꿈으로 구분)",
    },
    Message {
        id: "settings.orchid",
        source: "Orchid",
        ko: "오키드",
    },
    Message {
        id: "settings.other_devices_and_hosts_see_this_name_in_the_pairing",
        source: "Other devices and hosts see this name in the pairing list.",
        ko: "페어링 목록에서 다른 기기와 호스트에 표시되는 이름입니다.",
    },
    Message {
        id: "settings.owner_only",
        source: "owner-only",
        ko: "소유자만 접근",
    },
    Message {
        id: "settings.pair_a_phone",
        source: "Pair a phone",
        ko: "휴대폰 페어링",
    },
    Message {
        id: "settings.pair_a_phone_to_read_sessions_and_answer_approvals_nothing_leave",
        source: "Pair a phone to read sessions and answer approvals. Nothing leaves this machine unless you allow the network.",
        ko: "휴대폰을 연결해 세션을 보고 승인에 응답합니다. 네트워크를 허용하지 않으면 이 컴퓨터 밖으로 나가지 않습니다.",
    },
    Message {
        id: "settings.pair_a_phone_with_this_computer_over_lan_or_tailscale",
        source: "Pair a phone with this computer over LAN or Tailscale.",
        ko: "LAN이나 Tailscale로 휴대폰을 이 컴퓨터에 연결합니다.",
    },
    Message {
        id: "settings.paired",
        source: "{n} paired",
        ko: "{n}개 연결됨",
    },
    Message {
        id: "settings.paired_devices",
        source: "Paired devices",
        ko: "연결된 기기",
    },
    Message {
        id: "settings.pairing_address",
        source: "Pairing address",
        ko: "페어링 주소",
    },
    Message {
        id: "settings.pairing_code",
        source: "Pairing code",
        ko: "페어링 코드",
    },
    Message {
        id: "settings.pairing_qr_code",
        source: "Pairing QR code",
        ko: "페어링 QR 코드",
    },
    Message {
        id: "settings.pane.privacy_security",
        source: "Privacy & security",
        ko: "개인정보 및 보안",
    },
    Message {
        id: "settings.pane.workspaces_input",
        source: "Workspaces & input",
        ko: "워크스페이스 및 입력",
    },
    Message {
        id: "settings.paper",
        source: "Paper",
        ko: "페이퍼",
    },
    Message {
        id: "settings.path_owner_only_permissions_never_inside_sessions_json",
        source: "{path} (owner-only permissions; never inside sessions.json)",
        ko: "{path} (소유자만 읽을 수 있는 권한, sessions.json 안에는 두지 않음)",
    },
    Message {
        id: "settings.path_to_an_iterm2_itermcolors_alacritty_toml_yaml_ghostty_kitty",
        source: "Path to an iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty or Lumen JSON file.",
        ko: "iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty 또는 Lumen JSON 파일 경로입니다.",
    },
    Message {
        id: "settings.pending_approval",
        source: "Pending approval",
        ko: "승인 대기",
    },
    Message {
        id: "settings.percent",
        source: "{percent}%",
        ko: "{percent}%",
    },
    Message {
        id: "settings.permissions",
        source: "Permissions",
        ko: "권한",
    },
    Message {
        id: "settings.phones_that_can_control_this_computer",
        source: "Phones that can control this computer.",
        ko: "이 컴퓨터를 제어할 수 있는 휴대폰입니다.",
    },
    Message {
        id: "settings.plan",
        source: "Plan",
        ko: "Plan",
    },
    Message {
        id: "settings.plan_reads_build_edits_with_approval_full_runs_without_a_pause",
        source: "Plan reads, Build edits with approval, Full runs without a pause.",
        ko: "Plan은 읽기만, Build는 승인 후 편집, Full은 멈춤 없이 실행합니다.",
    },
    Message {
        id: "settings.platform",
        source: "Platform",
        ko: "플랫폼",
    },
    Message {
        id: "settings.play_a_system_sound_with_desktop_notifications_macos",
        source: "Play a system sound with desktop notifications (macOS).",
        ko: "데스크톱 알림과 함께 시스템 소리를 냅니다(macOS).",
    },
    Message {
        id: "settings.plugin_sources_are_read_from_the_data_folder",
        source: "Plugin sources are read from the data folder",
        ko: "플러그인 소스는 데이터 폴더에서 읽습니다",
    },
    Message {
        id: "settings.plugins",
        source: "Plugins",
        ko: "플러그인",
    },
    Message {
        id: "settings.plugins_empty_hint",
        source: "Themes, languages, commands, and more. Use Add plugin to install one.",
        ko: "테마, 언어, 명령 등입니다. 플러그인 추가로 설치하세요.",
    },
    Message {
        id: "settings.plugins_no_match",
        source: "No plugin matches this search.",
        ko: "검색과 일치하는 플러그인이 없습니다.",
    },
    Message {
        id: "settings.predict_typing_in_remote_terminals",
        source: "Predict typing in remote terminals",
        ko: "원격 터미널 입력 예측",
    },
    Message {
        id: "settings.predicted_text_style",
        source: "Predicted text style",
        ko: "예측 텍스트 스타일",
    },
    Message {
        id: "settings.preferences",
        source: "Preferences",
        ko: "기본 설정",
    },
    Message {
        id: "settings.present",
        source: "present",
        ko: "있음",
    },
    Message {
        id: "settings.press_again_to_confirm",
        source: "Press again to confirm",
        ko: "한 번 더 눌러 확인",
    },
    Message {
        id: "settings.press_enter_in_a_field_or_use_save",
        source: "Press Enter in a field or use Save.",
        ko: "입력란에서 Enter를 누르거나 저장을 누르세요.",
    },
    Message {
        id: "settings.press_keys",
        source: "Press keys…",
        ko: "키를 누르세요…",
    },
    Message {
        id: "settings.press_shortcut_keys_for_name_escape_cancels",
        source: "Press shortcut keys for {name}. Escape cancels.",
        ko: "단축키를 누르세요: {name}. Esc로 취소합니다.",
    },
    Message {
        id: "settings.press_the_new_shortcut_esc_cancels",
        source: "Press the new shortcut. Esc cancels.",
        ko: "새 단축키를 누르세요. Esc로 취소합니다.",
    },
    Message {
        id: "settings.pressing_the_jis_yen_key_sends_a_backslash_instead",
        source: "Pressing the JIS Yen key sends a backslash instead.",
        ko: "JIS 엔화 키를 누르면 백슬래시를 보냅니다.",
    },
    Message {
        id: "settings.previous_colour_theme",
        source: "Previous colour theme",
        ko: "이전 색상 테마",
    },
    Message {
        id: "settings.privacy",
        source: "Privacy",
        ko: "개인정보",
    },
    Message {
        id: "settings.profile_file",
        source: "Profile file",
        ko: "프로필 파일",
    },
    Message {
        id: "settings.profile_name",
        source: "Profile name",
        ko: "프로필 이름",
    },
    Message {
        id: "settings.program_the_terminal_starts_empty_uses_your_account_s_shell",
        source: "Program the terminal starts. Empty uses your account's shell.",
        ko: "터미널이 시작하는 프로그램입니다. 비우면 계정의 셸을 씁니다.",
    },
    Message {
        id: "settings.projects",
        source: "Projects",
        ko: "프로젝트",
    },
    Message {
        id: "settings.projects_registered_on_this_computer_and_their_checkouts",
        source: "Projects registered on this computer and their checkouts.",
        ko: "이 컴퓨터에 등록된 프로젝트와 체크아웃입니다.",
    },
    Message {
        id: "settings.provider_accounts",
        source: "Provider accounts",
        ko: "제공자 계정",
    },
    Message {
        id: "settings.provider_accounts_file",
        source: "Provider accounts file",
        ko: "제공자 계정 파일",
    },
    Message {
        id: "settings.provider_endpoints",
        source: "Provider endpoints",
        ko: "제공자 엔드포인트",
    },
    Message {
        id: "settings.provider_endpoints_that_can_leave_this_computer",
        source: "Provider endpoints that can leave this computer.",
        ko: "이 컴퓨터 밖으로 나갈 수 있는 제공자 엔드포인트입니다.",
    },
    Message {
        id: "settings.provider_file_missing",
        source: "{path} — not created yet",
        ko: "{path} — 아직 생성되지 않음",
    },
    Message {
        id: "settings.provider_file_state",
        source: "{path} — {keys} profile keys, {mode}",
        ko: "{path} — 프로필 키 {keys}개, {mode}",
    },
    Message {
        id: "settings.provider_host_keys_plural_one_key_other_keys_model",
        source: "{provider} · {host} · {keys, plural, one {# key} other {# keys}} · {model}",
        ko: "{provider} · {host} · 키 {keys}개 · {model}",
    },
    Message {
        id: "settings.provider_profiles_and_the_api_keys_and_endpoints_they_use",
        source: "Provider profiles and the API keys and endpoints they use.",
        ko: "제공자 프로필과 사용하는 API 키 및 엔드포인트입니다.",
    },
    Message {
        id: "settings.provider_response_headers",
        source: "Provider response headers",
        ko: "제공자 응답 헤더",
    },
    Message {
        id: "settings.quiet_hours",
        source: "Quiet hours",
        ko: "조용한 시간",
    },
    Message {
        id: "settings.quiet_hours_end",
        source: "Quiet hours end",
        ko: "방해 금지 종료",
    },
    Message {
        id: "settings.quiet_hours_end_30_minutes_earlier",
        source: "Quiet hours end 30 minutes earlier",
        ko: "방해 금지 종료 30분 앞당기기",
    },
    Message {
        id: "settings.quiet_hours_end_30_minutes_later",
        source: "Quiet hours end 30 minutes later",
        ko: "방해 금지 종료 30분 늦추기",
    },
    Message {
        id: "settings.quiet_hours_start",
        source: "Quiet hours start",
        ko: "방해 금지 시작",
    },
    Message {
        id: "settings.quiet_hours_start_30_minutes_earlier",
        source: "Quiet hours start 30 minutes earlier",
        ko: "방해 금지 시작 30분 앞당기기",
    },
    Message {
        id: "settings.quiet_hours_start_30_minutes_later",
        source: "Quiet hours start 30 minutes later",
        ko: "방해 금지 시작 30분 늦추기",
    },
    Message {
        id: "settings.rate_limit_quota",
        source: "Rate limit & quota",
        ko: "속도 제한 및 할당량",
    },
    Message {
        id: "settings.readable_by_others",
        source: "readable by others",
        ko: "다른 사용자도 읽기 가능",
    },
    Message {
        id: "settings.reasoning_effort",
        source: "Reasoning effort",
        ko: "추론 강도",
    },
    Message {
        id: "settings.reduce_motion",
        source: "Reduce motion",
        ko: "모션 줄이기",
    },
    Message {
        id: "settings.reduced",
        source: "Reduced",
        ko: "줄임",
    },
    Message {
        id: "settings.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "settings.release_feed",
        source: "Release feed",
        ko: "릴리스 피드",
    },
    Message {
        id: "settings.reload",
        source: "Reload",
        ko: "다시 불러오기",
    },
    Message {
        id: "settings.reload_shortcuts_from_file",
        source: "Reload shortcuts from file",
        ko: "파일에서 단축키 다시 불러오기",
    },
    Message {
        id: "settings.remote",
        source: "Remote",
        ko: "원격",
    },
    Message {
        id: "settings.remove",
        source: "Remove",
        ko: "삭제",
    },
    Message {
        id: "settings.remove_account_profile_name",
        source: "Remove account profile {name}",
        ko: "{name} 계정 프로필 제거",
    },
    Message {
        id: "settings.remove_automation_name",
        source: "Remove automation {name}",
        ko: "{name} 자동화 제거",
    },
    Message {
        id: "settings.remove_filler_words",
        source: "Remove filler words",
        ko: "군더더기 말 제거",
    },
    Message {
        id: "settings.remove_mcp_server_name",
        source: "Remove MCP server {name}",
        ko: "{name} MCP 서버 제거",
    },
    Message {
        id: "settings.remove_only_the_shared_leading_spaces_when_copying",
        source: "Remove only the shared leading spaces when copying multiple lines. Relative indentation stays.",
        ko: "여러 줄을 복사할 때 공통 앞쪽 공백만 제거합니다. 상대 들여쓰기는 유지됩니다.",
    },
    Message {
        id: "settings.remove_spaces_and_tabs_at_the_end_of_each_line_when_you",
        source: "Remove spaces and tabs at the end of each line when you save. Off by default.",
        ko: "저장할 때 각 줄 끝의 공백과 탭을 지웁니다. 기본값은 꺼짐입니다.",
    },
    Message {
        id: "settings.remove_this_shortcut_of_name",
        source: "Remove this shortcut of {name}",
        ko: "{name}의 단축키 하나 제거",
    },
    Message {
        id: "settings.rendering",
        source: "Rendering",
        ko: "렌더링",
    },
    Message {
        id: "settings.repository",
        source: "Repository",
        ko: "저장소",
    },
    Message {
        id: "settings.repository_root",
        source: "Repository root",
        ko: "저장소 루트",
    },
    Message {
        id: "settings.repository_root_current_branch_and_origin_remote",
        source: "Repository root, current branch and origin remote.",
        ko: "저장소 루트, 현재 브랜치, origin 원격입니다.",
    },
    Message {
        id: "settings.repository_settings",
        source: "Repository settings",
        ko: "저장소 설정",
    },
    Message {
        id: "settings.repository_settings_file",
        source: "Repository settings file",
        ko: "저장소 설정 파일",
    },
    Message {
        id: "settings.repository_settings_trust",
        source: "Repository settings trust",
        ko: "저장소 설정 신뢰",
    },
    Message {
        id: "settings.reset",
        source: "Reset",
        ko: "초기화",
    },
    Message {
        id: "settings.reset_all",
        source: "Reset all",
        ko: "모두 초기화",
    },
    Message {
        id: "settings.reset_all_shortcuts_to_defaults",
        source: "Reset all shortcuts to defaults",
        ko: "모든 단축키를 기본값으로 초기화",
    },
    Message {
        id: "settings.reset_shortcut_for_name",
        source: "Reset shortcut for {name}",
        ko: "{name} 단축키 초기화",
    },
    Message {
        id: "settings.restart",
        source: "Restart",
        ko: "다시 시작",
    },
    Message {
        id: "settings.restart_the_terminal_session_or_open_a_new_one_when_a_pane_stops_respo",
        source: "Restart the terminal session or open a new one when a pane stops responding.",
        ko: "터미널 세션을 다시 시작하거나 응답하지 않는 창 대신 새 창을 엽니다.",
    },
    Message {
        id: "settings.restore_desktop_size",
        source: "Restore desktop size",
        ko: "데스크톱 크기로 복원",
    },
    Message {
        id: "settings.review_workspaces",
        source: "Review workspaces",
        ko: "워크스페이스 검토",
    },
    Message {
        id: "settings.revoke",
        source: "Revoke",
        ko: "해제",
    },
    Message {
        id: "settings.revoke_name",
        source: "Revoke {name}",
        ko: "{name} 연결 해제",
    },
    Message {
        id: "settings.right",
        source: "Right",
        ko: "오른쪽",
    },
    Message {
        id: "settings.right_click_pastes_the_clipboard_off_opens_the_context",
        source: "Right-click pastes the clipboard. Off opens the context menu instead.",
        ko: "오른쪽 클릭으로 클립보드 내용을 붙여넣습니다. 끄면 상황 메뉴를 엽니다.",
    },
    Message {
        id: "settings.right_click_to_paste",
        source: "Right-click to paste",
        ko: "오른쪽 클릭으로 붙여넣기",
    },
    Message {
        id: "settings.row_height_of_the_terminal_grid_in_pixels",
        source: "Row height of the terminal grid in pixels.",
        ko: "터미널 격자 행 높이(픽셀)입니다.",
    },
    Message {
        id: "settings.row_spacing_across_lists_and_the_settings_page",
        source: "Row spacing across lists and the Settings page.",
        ko: "목록과 설정 화면 전반의 행 간격입니다.",
    },
    Message {
        id: "settings.rows_of_history_kept_for_each_terminal",
        source: "Rows of history kept for each terminal.",
        ko: "터미널마다 보관하는 기록 행 수입니다.",
    },
    Message {
        id: "settings.run",
        source: "Run",
        ko: "실행",
    },
    Message {
        id: "settings.run_a_local_command_or_connect_to_a_url",
        source: "Run a local command or connect to a URL.",
        ko: "로컬 명령을 실행하거나 URL에 연결합니다.",
    },
    Message {
        id: "settings.run_automation_name",
        source: "Run automation {name}",
        ko: "{name} 자동화 실행",
    },
    Message {
        id: "settings.run_checks_on_the_files_lumen_reads",
        source: "Run checks on the files Lumen reads.",
        ko: "Lumen이 읽는 파일을 점검합니다.",
    },
    Message {
        id: "settings.run_the_project_formatter_on_manual_and_automatic_saves_off_by_d",
        source: "Run the project formatter on manual and automatic saves. Off by default.",
        ko: "수동 저장과 자동 저장 때 프로젝트 포매터를 실행합니다. 기본값은 꺼짐입니다.",
    },
    Message {
        id: "settings.running_terminal_limits_shell_history_and_keyboard_behavior",
        source: "Running terminal limits, shell history and keyboard behavior.",
        ko: "실행 중 터미널 제한, 셸 기록, 키보드 동작입니다.",
    },
    Message {
        id: "settings.runs_an_interactive_shell_in_the_current_workspace",
        source: "Runs an interactive shell in the current workspace.",
        ko: "현재 워크스페이스에서 대화형 셸을 실행합니다.",
    },
    Message {
        id: "settings.runs_on_the_events_it_names",
        source: "runs on the events it names",
        ko: "지정한 이벤트에서 실행됩니다",
    },
    Message {
        id: "settings.same_as_terminal_font",
        source: "Same as terminal font",
        ko: "터미널 글꼴과 같음",
    },
    Message {
        id: "settings.save",
        source: "Save",
        ko: "저장",
    },
    Message {
        id: "settings.save_changes",
        source: "Save changes",
        ko: "변경 사항 저장",
    },
    Message {
        id: "settings.save_profile",
        source: "Save profile",
        ko: "프로필 저장",
    },
    Message {
        id: "settings.save_settings",
        source: "Save settings",
        ko: "설정 저장",
    },
    Message {
        id: "settings.save_shell_history_by_workspace",
        source: "Save shell history by workspace",
        ko: "워크스페이스별 셸 기록 저장",
    },
    Message {
        id: "settings.saved_saved_on_enabled",
        source: "{saved} saved · {on} enabled",
        ko: "{saved}개 저장됨 · {on}개 사용 중",
    },
    Message {
        id: "settings.saved_to_your_mcp_json_used_on_the_next_tool_call",
        source: "Saved to your mcp.json; used on the next tool call.",
        ko: "mcp.json에 저장되며 다음 도구 호출부터 쓰입니다.",
    },
    Message {
        id: "settings.saving",
        source: "Saving",
        ko: "저장",
    },
    Message {
        id: "settings.saving_editor_diff_and_markdown_options",
        source: "Saving, editor, diff and Markdown options",
        ko: "저장, 편집기, diff, Markdown 옵션",
    },
    Message {
        id: "settings.scale_of_the_whole_interface_cmd_cmd_cmd_0",
        source: "Scale of the whole interface. Cmd+= / Cmd+- / Cmd+0.",
        ko: "전체 화면 배율입니다. Cmd+= / Cmd+- / Cmd+0.",
    },
    Message {
        id: "settings.scan_with_the_phone_to_open_the_pairing_address",
        source: "Scan with the phone to open the pairing address.",
        ko: "휴대폰으로 스캔해 연결 주소를 엽니다.",
    },
    Message {
        id: "settings.schedule_agent_runs_and_review_their_results_together",
        source: "Schedule agent runs and review their results together.",
        ko: "에이전트 실행을 예약하고 결과를 함께 검토합니다.",
    },
    Message {
        id: "settings.scheduled_hours_that_silence_banners_and_sound",
        source: "Scheduled hours that silence banners and sound.",
        ko: "배너와 소리를 끄는 예약 시간입니다.",
    },
    Message {
        id: "settings.scroll_speed",
        source: "Scroll speed",
        ko: "스크롤 속도",
    },
    Message {
        id: "settings.scroll_to_bottom_on_input",
        source: "Scroll to bottom on input",
        ko: "입력 시 아래로 스크롤",
    },
    Message {
        id: "settings.scrollback",
        source: "Scrollback",
        ko: "스크롤백",
    },
    Message {
        id: "settings.scrollback_wheel_multiplier",
        source: "Scrollback wheel multiplier.",
        ko: "스크롤백 휠 배율입니다.",
    },
    Message {
        id: "settings.scrolling_mouse_and_clipboard_behavior_for_terminal_panes",
        source: "Scrolling, mouse, and clipboard behavior for terminal panes.",
        ko: "터미널 창의 스크롤, 마우스, 클립보드 동작입니다.",
    },
    Message {
        id: "settings.search_plugins",
        source: "Search plugins",
        ko: "플러그인 검색",
    },
    Message {
        id: "settings.search_settings",
        source: "Search settings",
        ko: "설정 검색",
    },
    Message {
        id: "settings.seconds_the_setup_script_may_run_before_it_is_stopped",
        source: "Seconds the setup script may run before it is stopped.",
        ko: "설정 스크립트가 중지되기 전까지 실행할 수 있는 초입니다.",
    },
    Message {
        id: "settings.secrets",
        source: "Secrets",
        ko: "비밀 정보",
    },
    Message {
        id: "settings.send",
        source: "Send",
        ko: "보내기",
    },
    Message {
        id: "settings.send_a_test_notification",
        source: "Send a test notification",
        ko: "테스트 알림 보내기",
    },
    Message {
        id: "settings.serve_the_companion_over_tailscale_with_a_trusted_certificate",
        source: "Serve the companion over Tailscale with a trusted certificate.",
        ko: "신뢰할 수 있는 인증서와 함께 Tailscale로 컴패니언을 제공합니다.",
    },
    Message {
        id: "settings.servers",
        source: "Servers",
        ko: "서버",
    },
    Message {
        id: "settings.servers_start_when_a_tool_needs_them",
        source: "servers start when a tool needs them",
        ko: "도구가 필요할 때 서버가 시작됩니다",
    },
    Message {
        id: "settings.servers_this_workspace_s_own_mcp_json_defines_they_start_only_af",
        source: "Servers this workspace's own mcp.json defines. They start only after you trust them.",
        ko: "이 워크스페이스의 mcp.json이 정의한 서버입니다. 신뢰한 뒤에만 시작합니다.",
    },
    Message {
        id: "settings.sessions_agents_and_activity_on_the_left",
        source: "Sessions, agents and activity on the left.",
        ko: "왼쪽의 세션, 에이전트, 활동 목록입니다.",
    },
    Message {
        id: "settings.set_lumen_releases_url_or_updates_json_in_the_data_directory",
        source: "Set LUMEN_RELEASES_URL or updates.json in the data directory.",
        ko: "데이터 폴더의 updates.json 또는 LUMEN_RELEASES_URL 환경 변수로 릴리스 URL을 설정합니다.",
    },
    Message {
        id: "settings.set_wheel_speed_for_scrollback_and_interactive_apps",
        source: "Set wheel speed for scrollback and interactive apps.",
        ko: "스크롤백과 대화형 앱의 휠 속도를 설정합니다.",
    },
    Message {
        id: "settings.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "settings.setup_script",
        source: "Setup script",
        ko: "설정 스크립트",
    },
    Message {
        id: "settings.setup_timeout",
        source: "Setup timeout",
        ko: "설정 제한 시간",
    },
    Message {
        id: "settings.shape_ligatures_such_as_and_in_editors_and_diffs",
        source: "Shape ligatures such as => and !== in editors and diffs.",
        ko: "편집기와 diff에서 =>, !== 같은 합자를 표시합니다.",
    },
    Message {
        id: "settings.share_anonymous_usage_data",
        source: "Share anonymous usage data",
        ko: "익명 사용 데이터 공유",
    },
    Message {
        id: "settings.shell",
        source: "Shell",
        ko: "셸",
    },
    Message {
        id: "settings.shell_command_run_inside_each_new_worktree_once_this_file_is_tru",
        source: "Shell command run inside each new worktree once this file is trusted.",
        ko: "이 파일을 신뢰하면 새 워크트리마다 실행할 셸 명령입니다.",
    },
    Message {
        id: "settings.shell_program_used_for_new_terminal_panes",
        source: "Shell program used for new terminal panes.",
        ko: "새 터미널 창에 쓰는 셸 프로그램입니다.",
    },
    Message {
        id: "settings.shortcuts",
        source: "Shortcuts",
        ko: "단축키",
    },
    Message {
        id: "settings.shortcuts_actions_for",
        source: "Actions for {name}",
        ko: "{name} 작업",
    },
    Message {
        id: "settings.shortcuts_add_another_shortcut",
        source: "Add another shortcut",
        ko: "단축키 더 추가",
    },
    Message {
        id: "settings.shortcuts_add_shortcut",
        source: "Add shortcut",
        ko: "단축키 추가",
    },
    Message {
        id: "settings.shortcuts_built_in",
        source: "Built in",
        ko: "기본 제공",
    },
    Message {
        id: "settings.shortcuts_category",
        source: "Category",
        ko: "분류",
    },
    Message {
        id: "settings.shortcuts_category_shortcut",
        source: "{category} shortcut",
        ko: "{category} 단축키",
    },
    Message {
        id: "settings.shortcuts_chord_used",
        source: "{chord} is already used by {other}.",
        ko: "{chord, josa, 은, 는} {other}에서 이미 사용 중입니다.",
    },
    Message {
        id: "settings.shortcuts_conflict_note",
        source: "Shares a chord with another shortcut.",
        ko: "다른 단축키와 같은 키 조합을 씁니다.",
    },
    Message {
        id: "settings.shortcuts_customize_desc",
        source: "Customize shortcuts visually or edit {file} directly.",
        ko: "단축키를 시각적으로 바꾸거나 {file, josa, 을, 를} 직접 편집하세요.",
    },
    Message {
        id: "settings.shortcuts_disable",
        source: "Disable",
        ko: "끄기",
    },
    Message {
        id: "settings.shortcuts_disable_shortcut",
        source: "Disable shortcut",
        ko: "단축키 끄기",
    },
    Message {
        id: "settings.shortcuts_edit_chord",
        source: "Edit {chord}",
        ko: "{chord} 편집",
    },
    Message {
        id: "settings.shortcuts_edit_shortcut",
        source: "Edit shortcut",
        ko: "단축키 편집",
    },
    Message {
        id: "settings.shortcuts_enable",
        source: "Enable",
        ko: "켜기",
    },
    Message {
        id: "settings.shortcuts_enable_shortcut",
        source: "Enable shortcut",
        ko: "단축키 켜기",
    },
    Message {
        id: "settings.shortcuts_filter_all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "settings.shortcuts_filter_conflicts",
        source: "Conflicts",
        ko: "충돌",
    },
    Message {
        id: "settings.shortcuts_filter_label",
        source: "Filter shortcuts",
        ko: "단축키 필터",
    },
    Message {
        id: "settings.shortcuts_filter_modified",
        source: "Modified",
        ko: "변경됨",
    },
    Message {
        id: "settings.shortcuts_filter_unassigned",
        source: "Unassigned",
        ko: "할당 안 됨",
    },
    Message {
        id: "settings.shortcuts_find",
        source: "Find a shortcut",
        ko: "단축키 찾기",
    },
    Message {
        id: "settings.shortcuts_find_shortcuts",
        source: "Find shortcuts",
        ko: "단축키 찾기",
    },
    Message {
        id: "settings.shortcuts_needs_modifier",
        source: "A shortcut needs a modifier: hold {mods} with the key. Esc cancels.",
        ko: "단축키에는 보조 키가 필요합니다: {mods}와 함께 키를 누르세요. Esc로 취소합니다.",
    },
    Message {
        id: "settings.shortcuts_no_match",
        source: "No shortcuts match those filters.",
        ko: "필터에 맞는 단축키가 없습니다.",
    },
    Message {
        id: "settings.shortcuts_reassign",
        source: "Reassign",
        ko: "재할당",
    },
    Message {
        id: "settings.shortcuts_remove_chord",
        source: "Remove {chord}",
        ko: "{chord} 삭제",
    },
    Message {
        id: "settings.shortcuts_reset_all_confirm",
        source: "Reset all {n} changed shortcuts to their defaults?",
        ko: "변경된 단축키 {n}개를 모두 기본값으로 되돌릴까요?",
    },
    Message {
        id: "settings.shortcuts_reset_shortcuts",
        source: "Reset shortcuts",
        ko: "단축키 초기화",
    },
    Message {
        id: "settings.shortcuts_reset_to_default",
        source: "Reset to default",
        ko: "기본값으로 초기화",
    },
    Message {
        id: "settings.shortcuts_scope",
        source: "Scope",
        ko: "범위",
    },
    Message {
        id: "settings.shortcuts_search_command_or_keys",
        source: "Search command or keys",
        ko: "명령 또는 키 검색",
    },
    Message {
        id: "settings.shortcuts_shares_chord",
        source: "Shares a chord with {names}.",
        ko: "{names, josa, 과, 와} 같은 키를 씁니다.",
    },
    Message {
        id: "settings.shortcuts_swap",
        source: "Swap",
        ko: "바꾸기",
    },
    Message {
        id: "settings.show_automations_button",
        source: "Show Automations button",
        ko: "자동화 버튼 표시",
    },
    Message {
        id: "settings.show_lumen_mobile_button",
        source: "Show Lumen Mobile button",
        ko: "Lumen Mobile 버튼 표시",
    },
    Message {
        id: "settings.show_new_mobile_emulator_and_let_agents_drive_it",
        source: "Show New Mobile Emulator and let agents drive it.",
        ko: "새 모바일 에뮬레이터를 표시하고 에이전트가 조작하게 합니다.",
    },
    Message {
        id: "settings.show_recent_local_images_you_paste_or_drop",
        source: "Show recent local images you paste or drop.",
        ko: "붙여넣거나 드롭한 최근 로컬 이미지를 표시합니다.",
    },
    Message {
        id: "settings.show_settings_navigation",
        source: "Show settings navigation",
        ko: "설정 목록 보기",
    },
    Message {
        id: "settings.show_the_file_edit_view_go_window_and_help_menus_in_the_window",
        source: "Show the File, Edit, View, Go, Window and Help menus in the window.",
        ko: "창 안에 파일, 편집, 보기, 이동, 창, 도움말 메뉴를 표시합니다.",
    },
    Message {
        id: "settings.show_the_lumen_mobile_shortcut_in_the_sidebar",
        source: "Show the Lumen Mobile shortcut in the sidebar.",
        ko: "사이드바에 Lumen Mobile 바로가기를 표시합니다.",
    },
    Message {
        id: "settings.show_the_whole_file_with_unchanged_regions_folded_in_new_diffs",
        source: "Show the whole file with unchanged regions folded in new diffs.",
        ko: "새 diff에서 변경 없는 영역을 접어 전체 파일을 표시합니다.",
    },
    Message {
        id: "settings.side_by_side",
        source: "Side-by-side",
        ko: "나란히",
    },
    Message {
        id: "settings.sidebar",
        source: "Sidebar",
        ko: "사이드바",
    },
    Message {
        id: "settings.sidebar_width",
        source: "Sidebar width",
        ko: "사이드바 너비",
    },
    Message {
        id: "settings.silence_desktop_banners_and_sounds_keep_the_inbox",
        source: "Silence desktop banners and sounds; the inbox still records events.",
        ko: "데스크톱 배너와 소리를 끄지만 받은편지함에는 계속 기록합니다.",
    },
    Message {
        id: "settings.skip_desktop_banners_when_the_window_is_focused_the_inbox_still_record",
        source: "Skip desktop banners when the window is focused. The inbox still records events.",
        ko: "창이 활성일 때 데스크톱 배너를 건너뜁니다. 받은 알림에는 계속 기록됩니다.",
    },
    Message {
        id: "settings.slate",
        source: "Slate",
        ko: "슬레이트",
    },
    Message {
        id: "settings.sort",
        source: "Sort",
        ko: "정렬",
    },
    Message {
        id: "settings.sound_played_for_this_event",
        source: "Sound played for this event.",
        ko: "이 이벤트에 재생할 소리입니다.",
    },
    Message {
        id: "settings.space_separated_quote_ones_with_spaces",
        source: "Space-separated; quote ones with spaces.",
        ko: "공백으로 구분하며, 공백이 있는 항목은 따옴표로 감싸세요.",
    },
    Message {
        id: "settings.spacing_in_the_settings_page",
        source: "Spacing in the Settings page.",
        ko: "설정 화면의 행 간격입니다.",
    },
    Message {
        id: "settings.start",
        source: "Start",
        ko: "시작",
    },
    Message {
        id: "settings.start_the_companion_to_get_a_code",
        source: "Start the companion to get a code.",
        ko: "코드를 받으려면 컴패니언을 시작하세요.",
    },
    Message {
        id: "settings.start_the_companion_to_get_a_qr_code",
        source: "Start the companion to get a QR code.",
        ko: "QR 코드를 받으려면 컴패니언을 시작하세요.",
    },
    Message {
        id: "settings.status_cargo_check",
        source: "{status} · cargo check",
        ko: "{status} · cargo check",
    },
    Message {
        id: "settings.status_comment",
        source: "{status} · {comment}",
        ko: "{status} · {comment}",
    },
    Message {
        id: "settings.stop",
        source: "Stop",
        ko: "중지",
    },
    Message {
        id: "settings.stop_caret_blink_pet_animation_and_animated_transitions_system_f",
        source: "Stop caret blink, pet animation and animated transitions. System follows the OS.",
        ko: "커서 깜빡임, 펫 애니메이션, 전환 애니메이션을 끕니다. 시스템은 OS 설정을 따릅니다.",
    },
    Message {
        id: "settings.style_typed_text_until_the_remote_host_confirms_it",
        source: "Style typed text until the remote host confirms it.",
        ko: "원격 호스트가 확인할 때까지 입력한 텍스트의 스타일을 정합니다.",
    },
    Message {
        id: "settings.switch_profile_when_a_limit_is_hit",
        source: "Switch profile when a limit is hit",
        ko: "한도에 걸리면 프로필 전환",
    },
    Message {
        id: "settings.sync_copied_android_text_to_the_computer_clipboard",
        source: "Sync copied Android text to the computer clipboard.",
        ko: "Android에서 복사한 텍스트를 컴퓨터 클립보드로 동기화합니다.",
    },
    Message {
        id: "settings.system",
        source: "System",
        ko: "시스템",
    },
    Message {
        id: "settings.system_permissions_for_notifications_and_the_microphone",
        source: "System permissions for notifications and the microphone.",
        ko: "알림과 마이크에 대한 시스템 권한입니다.",
    },
    Message {
        id: "settings.system_shell_bin_zsh",
        source: "System shell (/bin/zsh)",
        ko: "시스템 셸 (/bin/zsh)",
    },
    Message {
        id: "settings.tailscale",
        source: "Tailscale",
        ko: "Tailscale",
    },
    Message {
        id: "settings.tailscale_access",
        source: "Tailscale access",
        ko: "Tailscale 연결",
    },
    Message {
        id: "settings.tailscale_cert",
        source: "Tailscale certificate",
        ko: "Tailscale 인증서",
    },
    Message {
        id: "settings.tailscale_check",
        source: "Check",
        ko: "확인",
    },
    Message {
        id: "settings.tailscale_cli_missing",
        source: "tailscale CLI not found. Install Tailscale to use a MagicDNS name.",
        ko: "tailscale CLI를 찾을 수 없습니다. MagicDNS 이름을 쓰려면 Tailscale을 설치하세요.",
    },
    Message {
        id: "settings.tailscale_connected_as",
        source: "Connected as {name}",
        ko: "연결된 이름 {name}",
    },
    Message {
        id: "settings.tailscale_desc",
        source: "MagicDNS gives the companion a real certificate so phones need no CA profile.",
        ko: "MagicDNS를 쓰면 컴패니언이 신뢰할 수 있는 인증서를 받아 휴대폰에 CA 프로필이 필요 없습니다.",
    },
    Message {
        id: "settings.tailscale_desc_line",
        source: "{status} {desc}",
        ko: "{status} {desc}",
    },
    Message {
        id: "settings.tailscale_fetch_cert",
        source: "Get certificate",
        ko: "인증서 받기",
    },
    Message {
        id: "settings.tailscale_help",
        source: "Serve runs tailscale serve in front of the loopback listener; Get certificate fetches a certificate with tailscale cert and serves it directly.",
        ko: "제공은 루프백 리스너 앞에 tailscale serve를 두고, 인증서 받기는 tailscale cert로 받은 인증서를 직접 제공합니다.",
    },
    Message {
        id: "settings.tailscale_no_dns",
        source: "No MagicDNS name for this machine. Enable MagicDNS and HTTPS certificates in the tailnet admin console.",
        ko: "이 기기의 MagicDNS 이름이 없습니다. 테일넷 관리 콘솔에서 MagicDNS와 HTTPS 인증서를 켜세요.",
    },
    Message {
        id: "settings.tailscale_not_checked",
        source: "Not checked yet.",
        ko: "아직 확인하지 않았습니다.",
    },
    Message {
        id: "settings.tailscale_not_running",
        source: "Tailscale is not running ({state}).",
        ko: "Tailscale이 실행 중이 아닙니다 ({state}).",
    },
    Message {
        id: "settings.tailscale_remove_cert",
        source: "Remove certificate",
        ko: "인증서 제거",
    },
    Message {
        id: "settings.tailscale_serve",
        source: "Serve on tailnet",
        ko: "테일넷에서 제공",
    },
    Message {
        id: "settings.tailscale_serving_cert",
        source: "Serving with a tailscale certificate: {url}",
        ko: "tailscale 인증서로 제공 중: {url}",
    },
    Message {
        id: "settings.tailscale_serving_serve",
        source: "Serving on the tailnet: {url}",
        ko: "테일넷에서 제공 중: {url}",
    },
    Message {
        id: "settings.tailscale_stop",
        source: "Stop serving",
        ko: "제공 중지",
    },
    Message {
        id: "settings.tailscale_url",
        source: "Tailscale address",
        ko: "Tailscale 주소",
    },
    Message {
        id: "settings.target_n_plural_one_arg_other_args",
        source: "{target} · {n, plural, one {# arg} other {# args}}",
        ko: "{target} · 인자 {n}개",
    },
    Message {
        id: "settings.telemetry",
        source: "Telemetry",
        ko: "원격 측정",
    },
    Message {
        id: "settings.telemetry_off",
        source: "Off",
        ko: "꺼짐",
    },
    Message {
        id: "settings.telemetry_on",
        source: "On",
        ko: "켜짐",
    },
    Message {
        id: "settings.telemetry_state_note",
        source: "Telemetry is {state}. Off by default; Lumen sends no usage data.",
        ko: "텔레메트리: {state}. 기본값은 꺼짐이며 Lumen은 사용 데이터를 보내지 않습니다.",
    },
    Message {
        id: "settings.terminal",
        source: "Terminal",
        ko: "터미널",
    },
    Message {
        id: "settings.terminal.behaviour",
        source: "Behaviour",
        ko: "동작",
    },
    Message {
        id: "settings.terminal_appearance",
        source: "Terminal appearance",
        ko: "터미널 화면",
    },
    Message {
        id: "settings.terminal_bell",
        source: "Terminal bell",
        ko: "터미널 벨",
    },
    Message {
        id: "settings.terminal_bell_notifications",
        source: "Terminal bell notifications",
        ko: "터미널 벨 알림",
    },
    Message {
        id: "settings.terminal_font_family",
        source: "Terminal font family",
        ko: "터미널 글꼴 패밀리",
    },
    Message {
        id: "settings.terminal_font_size",
        source: "Terminal font size",
        ko: "터미널 글꼴 크기",
    },
    Message {
        id: "settings.terminal_interaction",
        source: "Terminal interaction",
        ko: "터미널 상호 작용",
    },
    Message {
        id: "settings.terminal_line_height",
        source: "Terminal line height",
        ko: "터미널 줄 높이",
    },
    Message {
        id: "settings.terminal_palette",
        source: "Terminal palette",
        ko: "터미널 팔레트",
    },
    Message {
        id: "settings.terminal_renderer_behavior_for_live_panes_and_new_panes",
        source: "Terminal renderer behavior for live panes and new panes.",
        ko: "실행 중인 창과 새 창의 터미널 렌더러 동작입니다.",
    },
    Message {
        id: "settings.terminal_session",
        source: "Terminal session",
        ko: "터미널 세션",
    },
    Message {
        id: "settings.terminal_shell",
        source: "Terminal shell",
        ko: "터미널 셸",
    },
    Message {
        id: "settings.terminal_size_after_leaving_mobile",
        source: "Terminal size after leaving mobile",
        ko: "모바일을 나간 뒤 터미널 크기",
    },
    Message {
        id: "settings.test",
        source: "Test",
        ko: "테스트",
    },
    Message {
        id: "settings.text_session_session_age_the_figure_comes_from_the_provider_s_fa",
        source: "{text} · session \"{session}\" · {age}. The figure comes from the provider's failure text; response header figures are shown above when the last turn returned them.",
        ko: "{text} · 세션 \"{session}\" · {age}. 이 수치는 제공자의 실패 문구에서 가져오며, 마지막 턴이 반환하면 응답 헤더 수치가 위에 표시됩니다.",
    },
    Message {
        id: "settings.text_size_of_the_file_viewer_and_editor",
        source: "Text size of the file viewer and editor.",
        ko: "파일 뷰어와 편집기의 글꼴 크기입니다.",
    },
    Message {
        id: "settings.text_size_of_the_terminal_grid",
        source: "Text size of the terminal grid.",
        ko: "터미널 격자의 글꼴 크기입니다.",
    },
    Message {
        id: "settings.theme",
        source: "Theme",
        ko: "테마",
    },
    Message {
        id: "settings.this_machine_only",
        source: "This machine only",
        ko: "이 컴퓨터만",
    },
    Message {
        id: "settings.this_workspace",
        source: "This workspace",
        ko: "이 워크스페이스",
    },
    Message {
        id: "settings.title_context",
        source: "{title}, {context}",
        ko: "{title}, {context}",
    },
    Message {
        id: "settings.tls_http_this_machine",
        source: "Plain HTTP on this machine",
        ko: "이 컴퓨터에서만 일반 HTTP",
    },
    Message {
        id: "settings.tls_https_local_ca",
        source: "HTTPS with local certificate authority",
        ko: "로컬 루트 인증서를 사용한 HTTPS",
    },
    Message {
        id: "settings.tls_https_proxy",
        source: "HTTPS behind a reverse proxy",
        ko: "역방향 프록시 뒤의 HTTPS",
    },
    Message {
        id: "settings.tls_mode",
        source: "Connection security",
        ko: "연결 보안",
    },
    Message {
        id: "settings.token",
        source: "TOKEN=…",
        ko: "TOKEN=…",
    },
    Message {
        id: "settings.tools_lumen_relies_on_found_the_way_a_new_terminal_finds_them",
        source: "Tools Lumen relies on, found the way a new terminal finds them.",
        ko: "Lumen이 쓰는 도구를 새 터미널과 같은 방식으로 찾습니다.",
    },
    Message {
        id: "settings.trim_indentation_on_copy",
        source: "Trim indentation on copy",
        ko: "복사 시 들여쓰기 정리",
    },
    Message {
        id: "settings.trim_trailing_whitespace",
        source: "Trim trailing whitespace",
        ko: "줄 끝 공백 제거",
    },
    Message {
        id: "settings.trust",
        source: "Trust",
        ko: "신뢰",
    },
    Message {
        id: "settings.trusted",
        source: "Trusted",
        ko: "신뢰함",
    },
    Message {
        id: "settings.trusted_detail",
        source: "{trusted} · {detail}",
        ko: "{trusted} · {detail}",
    },
    Message {
        id: "settings.tui",
        source: "TUI",
        ko: "TUI",
    },
    Message {
        id: "settings.tundra",
        source: "Tundra",
        ko: "툰드라",
    },
    Message {
        id: "settings.turn_complete",
        source: "Turn complete",
        ko: "턴 완료",
    },
    Message {
        id: "settings.turn_complete_sound",
        source: "Turn complete sound",
        ko: "턴 완료 소리",
    },
    Message {
        id: "settings.type_this_code_on_the_phone_it_works_once",
        source: "Type this code on the phone. It works once.",
        ko: "휴대폰에 이 코드를 입력하세요. 한 번만 쓸 수 있습니다.",
    },
    Message {
        id: "settings.type_this_code_on_the_phone_it_works_once_for_minutes_more_min",
        source: "Type this code on the phone. It works once, for {minutes} more min.",
        ko: "휴대폰에 이 코드를 입력하세요. 한 번만 쓸 수 있으며 {minutes}분 남았습니다.",
    },
    Message {
        id: "settings.typography",
        source: "Typography",
        ko: "글꼴",
    },
    Message {
        id: "settings.ui_zoom",
        source: "UI zoom",
        ko: "화면 확대",
    },
    Message {
        id: "settings.unassigned",
        source: "Unassigned",
        ko: "할당 안 됨",
    },
    Message {
        id: "settings.underline",
        source: "Underline",
        ko: "밑줄",
    },
    Message {
        id: "settings.unmute",
        source: "Unmute",
        ko: "알림 켜기",
    },
    Message {
        id: "settings.unmute_path",
        source: "Unmute {path}",
        ko: "{path} 알림 켜기",
    },
    Message {
        id: "settings.untrust",
        source: "Untrust",
        ko: "신뢰 해제",
    },
    Message {
        id: "settings.untrusted",
        source: "untrusted",
        ko: "신뢰 안 함",
    },
    Message {
        id: "settings.update_available_lumen_latest",
        source: "Update available: Lumen {latest}",
        ko: "업데이트 있음: Lumen {latest}",
    },
    Message {
        id: "settings.update_available_lumen_latest_url",
        source: "Update available: Lumen {latest} · {url}",
        ko: "업데이트 있음: Lumen {latest} · {url}",
    },
    Message {
        id: "settings.update_channel",
        source: "Update channel",
        ko: "업데이트 채널",
    },
    Message {
        id: "settings.updates",
        source: "Updates",
        ko: "업데이트",
    },
    Message {
        id: "settings.usage_data_sharing_and_what_leaves_this_computer",
        source: "Usage data sharing and what leaves this computer.",
        ko: "사용 데이터 공유와 이 컴퓨터 밖으로 나가는 정보입니다.",
    },
    Message {
        id: "settings.use",
        source: "Use",
        ko: "사용",
    },
    Message {
        id: "settings.use_account_profile_name",
        source: "Use account profile {name}",
        ko: "{name} 계정 프로필 사용",
    },
    Message {
        id: "settings.use_brighter_versions_of_the_eight_base_ansi_colors_for",
        source: "Use brighter versions of the eight base ANSI colors for bold text.",
        ko: "굵은 글씨에 기본 ANSI 8색의 밝은 버전을 사용합니다.",
    },
    Message {
        id: "settings.use_paper_on_light_themes_and_midnight_on_dark_themes_whichever_palett",
        source: "Use Paper on light themes and Midnight on dark themes, whichever palette is chosen.",
        ko: "밝은 테마에 Paper, 어두운 테마에 Midnight를 씁니다. 선택한 팔레트와 관계없습니다.",
    },
    Message {
        id: "settings.use_project_name",
        source: "Use project: {name}",
        ko: "{name} 프로젝트 사용",
    },
    Message {
        id: "settings.use_the_form_below_to_save_an_api_key_set_base_url_and_default_m",
        source: "Use the form below to save an API key set, base URL and default model.",
        ko: "아래 양식으로 API 키 세트, 기본 URL, 기본 모델을 저장하세요.",
    },
    Message {
        id: "settings.use_vim_motions_and_commands_in_editable_files_and_diffs",
        source: "Use Vim motions and commands in editable files and diffs.",
        ko: "편집 가능한 파일과 diff에서 Vim 모션과 명령을 씁니다.",
    },
    Message {
        id: "settings.used_or_expired_press_new_code_for_another",
        source: "Used or expired. Press New code for another.",
        ko: "사용했거나 만료되었습니다. ‘새 코드’를 눌러 새로 받으세요.",
    },
    Message {
        id: "settings.user_name_and_user_email_as_git_sees_them_here",
        source: "user.name and user.email as git sees them here.",
        ko: "여기서 git이 보는 user.name과 user.email입니다.",
    },
    Message {
        id: "settings.value_ms",
        source: "{value} ms",
        ko: "{value} ms",
    },
    Message {
        id: "settings.value_multiplier",
        source: "{value}×",
        ko: "{value}×",
    },
    Message {
        id: "settings.value_px",
        source: "{value} px",
        ko: "{value} px",
    },
    Message {
        id: "settings.vendor_model",
        source: "vendor/model",
        ko: "vendor/model",
    },
    Message {
        id: "settings.vendor_model_label",
        source: "vendor/model=Label",
        ko: "vendor/model=Label",
    },
    Message {
        id: "settings.version",
        source: "Version",
        ko: "버전",
    },
    Message {
        id: "settings.version_platform_and_release_feed",
        source: "Version, platform and build.",
        ko: "버전, 플랫폼 및 빌드입니다.",
    },
    Message {
        id: "settings.vim",
        source: "Vim",
        ko: "Vim",
    },
    Message {
        id: "settings.voice_input",
        source: "Voice input",
        ko: "음성 입력",
    },
    Message {
        id: "settings.when_a_long_file_operation_finishes",
        source: "When a long file operation finishes.",
        ko: "긴 파일 작업이 끝나면 알립니다.",
    },
    Message {
        id: "settings.when_a_reply_finishes",
        source: "When a reply finishes.",
        ko: "답변이 끝나면 알립니다.",
    },
    Message {
        id: "settings.when_a_scout_reviewer_worker_or_tester_finishes",
        source: "When a scout, reviewer, worker or tester finishes.",
        ko: "스카우트, 리뷰어, 워커, 테스터가 끝나면 알립니다.",
    },
    Message {
        id: "settings.when_a_terminal_emits_a_bell_character",
        source: "When a terminal emits a bell character.",
        ko: "터미널이 벨 문자를 내면 알립니다.",
    },
    Message {
        id: "settings.when_a_tool_call_waits_for_your_answer",
        source: "When a tool call waits for your answer.",
        ko: "도구 호출이 답을 기다리면 알립니다.",
    },
    Message {
        id: "settings.when_a_turn_file_job_or_background_command_fails",
        source: "When a turn, file job or background command fails.",
        ko: "턴, 파일 작업 또는 백그라운드 명령이 실패하면 알립니다.",
    },
    Message {
        id: "settings.when_opening",
        source: "When opening",
        ko: "열 때",
    },
    Message {
        id: "settings.where_api_keys_and_account_files_are_stored_and_who_can_read_them",
        source: "Where API keys and account files are stored, and who can read them.",
        ko: "API 키와 계정 파일이 저장되는 위치와 읽을 수 있는 사용자입니다.",
    },
    Message {
        id: "settings.where_lumen_keeps_your_settings_sessions_and_files",
        source: "Where Lumen keeps your settings, sessions and files.",
        ko: "Lumen이 설정, 세션, 파일을 보관하는 위치입니다.",
    },
    Message {
        id: "settings.wide_inspector",
        source: "Wide inspector",
        ko: "넓은 인스펙터",
    },
    Message {
        id: "settings.widen_sidebar",
        source: "Widen sidebar",
        ko: "사이드바 넓히기",
    },
    Message {
        id: "settings.width_for_files_that_show_none_files_keep_the_indentation_they_a",
        source: "Width for files that show none. Files keep the indentation they already use.",
        ko: "들여쓰기가 없는 파일에 쓰는 너비입니다. 기존 파일은 쓰던 들여쓰기를 유지합니다.",
    },
    Message {
        id: "settings.width_of_the_left_sidebar_in_pixels_drag_its_edge_or_focus_it_for_arro",
        source: "Width of the left sidebar in pixels. Drag its edge or focus it for arrow keys.",
        ko: "왼쪽 사이드바의 너비(픽셀)입니다. 가장자리를 끌거나 포커스해 방향 키로 조절합니다.",
    },
    Message {
        id: "settings.window_sidebar",
        source: "Window & sidebar",
        ko: "창과 사이드바",
    },
    Message {
        id: "settings.window_translucency",
        source: "Window translucency",
        ko: "창 투명도",
    },
    Message {
        id: "settings.window_translucency_blocked_apply_failed",
        source: "The system refused the blur request, so the window stays opaque.",
        ko: "시스템이 흐림 요청을 거부하여 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_no_alpha_surface",
        source: "The graphics driver offers no transparent surface for this window, so it stays opaque.",
        ko: "그래픽 드라이버가 이 창에 투명 표면을 제공하지 않아 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_no_session",
        source: "No Wayland or X11 session could be reached, so the window stays opaque.",
        ko: "Wayland나 X11 세션에 연결할 수 없어 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_opaque_window",
        source: "This window has no transparent surface, so it stays opaque.",
        ko: "이 창에는 투명 표면이 없어 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_wayland_ext_only",
        source: "This compositor offers only the standard ext-background-effect blur protocol, which this build cannot use yet.",
        ko: "이 컴포지터는 표준 ext-background-effect 흐림 프로토콜만 제공하며, 이 빌드는 아직 사용할 수 없습니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_wayland_no_blur",
        source: "This compositor offers no background blur protocol, so the window stays opaque.",
        ko: "이 컴포지터는 배경 흐림 프로토콜을 제공하지 않아 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_windows_too_old",
        source: "Needs Windows 11 version 22H2 (build 22621) or newer for the Mica backdrop.",
        ko: "Mica 배경에는 Windows 11 22H2(빌드 22621) 이상이 필요합니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_windows_unknown",
        source: "The Windows build number could not be read, so the window stays opaque.",
        ko: "Windows 빌드 번호를 읽지 못해 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_blocked_x11_no_blur_hint",
        source: "This window manager does not offer the KDE blur hint (KWin does), so the window stays opaque.",
        ko: "이 창 관리자는 KDE 흐림 힌트(KWin이 제공)를 지원하지 않아 창은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_description",
        source: "Blur the desktop behind the sidebar and window frame. Chat, editor and terminal stay opaque.",
        ko: "사이드바와 창 프레임 뒤의 바탕화면을 흐리게 비춥니다. 채팅, 편집기, 터미널은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_restart",
        source: "Takes effect after you restart Lumen: the window has to be created with a transparent surface.",
        ko: "Lumen을 다시 시작하면 적용됩니다. 창을 투명 표면으로 새로 만들어야 합니다.",
    },
    Message {
        id: "settings.window_translucency_unavailable",
        source: "Blurred translucency is not available on this system, so this setting has no effect.",
        ko: "이 시스템에서는 흐린 투명 효과를 쓸 수 없어 이 설정은 적용되지 않습니다.",
    },
    Message {
        id: "settings.window_translucency_via_kde_wayland",
        source: "Blur the desktop behind the sidebar and window frame through the KDE blur protocol. Chat, editor and terminal stay opaque.",
        ko: "KDE 흐림 프로토콜로 사이드바와 창 프레임 뒤의 바탕화면을 흐리게 비춥니다. 채팅, 편집기, 터미널은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_via_kde_x11",
        source: "Blur the desktop behind the sidebar and window frame through the KWin blur hint. Chat, editor and terminal stay opaque.",
        ko: "KWin 흐림 힌트로 사이드바와 창 프레임 뒤의 바탕화면을 흐리게 비춥니다. 채팅, 편집기, 터미널은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.window_translucency_via_windows_mica",
        source: "Show the Windows 11 Mica backdrop behind the sidebar and window frame. Chat, editor and terminal stay opaque.",
        ko: "사이드바와 창 프레임 뒤에 Windows 11 Mica 배경을 보여 줍니다. 채팅, 편집기, 터미널은 불투명하게 유지됩니다.",
    },
    Message {
        id: "settings.word_wrap",
        source: "Word wrap",
        ko: "줄 바꿈",
    },
    Message {
        id: "settings.work",
        source: "Work",
        ko: "업무",
    },
    Message {
        id: "settings.working_directory",
        source: "Working directory",
        ko: "작업 디렉터리",
    },
    Message {
        id: "settings.workspace",
        source: "Workspace",
        ko: "워크스페이스",
    },
    Message {
        id: "settings.workspace_cleanup",
        source: "Workspace cleanup",
        ko: "워크스페이스 정리",
    },
    Message {
        id: "settings.workspace_hooks",
        source: "Workspace hooks",
        ko: "워크스페이스 훅",
    },
    Message {
        id: "settings.workspace_mcp_servers",
        source: "Workspace MCP servers",
        ko: "워크스페이스 MCP 서버",
    },
    Message {
        id: "settings.workspace_mcp_trust",
        source: "Workspace MCP trust",
        ko: "워크스페이스 MCP 신뢰",
    },
    Message {
        id: "settings.workspace_muted",
        source: "workspace muted",
        ko: "개 워크스페이스 알림 끔",
    },
    Message {
        id: "settings.workspace_servers",
        source: "Workspace servers",
        ko: "워크스페이스 서버",
    },
    Message {
        id: "settings.workspaces_muted",
        source: "workspaces muted",
        ko: "개 워크스페이스 알림 끔",
    },
    Message {
        id: "settings.workspaces_whose_notifications_are_turned_off",
        source: "Workspaces whose notifications are turned off.",
        ko: "알림이 꺼진 워크스페이스입니다.",
    },
    Message {
        id: "settings.worktree_include_file",
        source: "Worktree include file",
        ko: "워크트리 포함 파일",
    },
    Message {
        id: "settings.worktrees",
        source: "Worktrees",
        ko: "워크트리",
    },
    Message {
        id: "settings.worktrees_changed",
        source: "{worktrees} · {changed}",
        ko: "{worktrees} · {changed}",
    },
    Message {
        id: "settings.wrap_lines_in_diffs",
        source: "Wrap lines in diffs",
        ko: "diff 줄 바꿈",
    },
    Message {
        id: "settings.wrap_lines_in_the_editor",
        source: "Wrap lines in the editor",
        ko: "편집기에서 줄 바꿈",
    },
    Message {
        id: "settings.wrap_long_lines_in_file_editors_instead_of_requiring_horizontal_scroll",
        source: "Wrap long lines in file editors instead of requiring horizontal scrolling.",
        ko: "가로 스크롤 대신 파일 편집기에서 긴 줄을 바꿉니다.",
    },
    Message {
        id: "settings.wrap_long_lines_in_new_diffs_instead_of_scrolling_sideways",
        source: "Wrap long lines in new diffs instead of scrolling sideways.",
        ko: "옆으로 스크롤하는 대신 새 diff에서 긴 줄을 바꿉니다.",
    },
    Message {
        id: "settings.wrap_long_lines_off_scrolls_wide_lines_sideways",
        source: "Wrap long lines. Off scrolls wide lines sideways.",
        ko: "긴 줄을 다음 줄로 넘깁니다. 끄면 긴 줄을 가로로 스크롤합니다.",
    },
    Message {
        id: "settings.y_scope_server",
        source: "-y @scope/server",
        ko: "-y @scope/server",
    },
    Message {
        id: "settings.yours",
        source: "Yours",
        ko: "내 서버",
    },
    Message {
        id: "settings.zoom_in",
        source: "Zoom in",
        ko: "확대",
    },
    Message {
        id: "settings.zoom_out",
        source: "Zoom out",
        ko: "축소",
    },
    Message {
        id: "setup.browser.action",
        source: "Open the browser",
        ko: "브라우저 열기",
    },
    Message {
        id: "setup.browser.desc",
        source: "Open the built-in browser to preview your app and let agents drive pages.",
        ko: "내장 브라우저로 앱을 미리 보고 에이전트가 페이지를 조작하게 하세요.",
    },
    Message {
        id: "setup.browser.title",
        source: "Use Lumen's browser",
        ko: "Lumen 브라우저 사용",
    },
    Message {
        id: "setup.default_agent.action",
        source: "Choose a model",
        ko: "모델 선택",
    },
    Message {
        id: "setup.default_agent.desc",
        source: "Start new work faster with your preferred model already selected.",
        ko: "선호하는 모델을 미리 골라 두면 새 작업을 더 빨리 시작할 수 있습니다.",
    },
    Message {
        id: "setup.default_agent.fact",
        source: "Current model: {value}",
        ko: "현재 모델: {value}",
    },
    Message {
        id: "setup.default_agent.title",
        source: "Choose your default agent",
        ko: "기본 에이전트 선택",
    },
    Message {
        id: "setup.done",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "setup.group.milestones",
        source: "Milestones",
        ko: "마일스톤",
    },
    Message {
        id: "setup.group.setup",
        source: "Setup",
        ko: "설정",
    },
    Message {
        id: "setup.hide",
        source: "Hide checklist",
        ko: "체크리스트 숨기기",
    },
    Message {
        id: "setup.integrations.action",
        source: "Open MCP settings",
        ko: "MCP 설정 열기",
    },
    Message {
        id: "setup.integrations.desc",
        source: "Connect MCP servers and issue trackers so agents can read tickets and use your tools.",
        ko: "MCP 서버와 이슈 트래커를 연결하면 에이전트가 티켓을 읽고 도구를 사용할 수 있습니다.",
    },
    Message {
        id: "setup.integrations.fact",
        source: "Connected: {value}",
        ko: "연결됨: {value}",
    },
    Message {
        id: "setup.integrations.title",
        source: "Connect integrations",
        ko: "연동 연결",
    },
    Message {
        id: "setup.multiple_repos.action",
        source: "Add a project",
        ko: "프로젝트 추가",
    },
    Message {
        id: "setup.multiple_repos.desc",
        source: "Add a second project and switch between repositories without losing context.",
        ko: "두 번째 프로젝트를 추가하고 맥락을 잃지 않은 채 저장소 사이를 오가세요.",
    },
    Message {
        id: "setup.multiple_repos.fact",
        source: "Projects added: {value}",
        ko: "추가한 프로젝트: {value}",
    },
    Message {
        id: "setup.multiple_repos.title",
        source: "Start work in multiple repos",
        ko: "여러 저장소에서 작업 시작",
    },
    Message {
        id: "setup.notifications.action",
        source: "Open notification settings",
        ko: "알림 설정 열기",
    },
    Message {
        id: "setup.notifications.desc",
        source: "Hear back when an agent finishes, needs approval or fails, even while you work elsewhere.",
        ko: "에이전트가 끝나거나 승인이 필요하거나 실패할 때 다른 곳에서 작업 중이어도 알려 줍니다.",
    },
    Message {
        id: "setup.notifications.title",
        source: "Turn on notifications",
        ko: "알림 켜기",
    },
    Message {
        id: "setup.progress_hint",
        source: "{done} of {total} milestones done",
        ko: "마일스톤 {total}개 중 {done}개 완료",
    },
    Message {
        id: "setup.show",
        source: "Show checklist in the sidebar",
        ko: "사이드바에 체크리스트 표시",
    },
    Message {
        id: "setup.skills.action",
        source: "Open Skills",
        ko: "스킬 열기",
    },
    Message {
        id: "setup.skills.desc",
        source: "Skills are reusable instructions an agent loads on demand: code review, release notes, your own playbooks.",
        ko: "스킬은 에이전트가 필요할 때 불러오는 재사용 지침입니다. 코드 리뷰, 릴리스 노트, 나만의 플레이북 등.",
    },
    Message {
        id: "setup.skills.fact",
        source: "Enabled skills: {value}",
        ko: "사용 중인 스킬: {value}",
    },
    Message {
        id: "setup.skills.title",
        source: "Give agents Lumen skills",
        ko: "에이전트에 Lumen 스킬 주기",
    },
    Message {
        id: "setup.subtitle",
        source: "Finish the core workflows that make Lumen useful for parallel agent work.",
        ko: "여러 에이전트를 병렬로 쓰기 위한 핵심 작업을 마무리하세요.",
    },
    Message {
        id: "setup.title",
        source: "Getting started",
        ko: "시작하기",
    },
    Message {
        id: "setup.todo",
        source: "Not done yet",
        ko: "아직 완료하지 않음",
    },
    Message {
        id: "setup.two_tasks.action",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "setup.two_tasks.desc",
        source: "Start a second workspace while the first agent is still working.",
        ko: "첫 에이전트가 작업하는 동안 두 번째 워크스페이스를 시작하세요.",
    },
    Message {
        id: "setup.two_tasks.fact",
        source: "Agents working now: {value}",
        ko: "지금 작업 중인 에이전트: {value}",
    },
    Message {
        id: "setup.two_tasks.title",
        source: "Work on two tasks at once",
        ko: "두 작업을 동시에 진행",
    },
    Message {
        id: "setup.workspace_setup.action",
        source: "Open repository settings",
        ko: "저장소 설정 열기",
    },
    Message {
        id: "setup.workspace_setup.desc",
        source: "Run a setup script and copy local files into every new worktree, so a fresh workspace is ready to work in.",
        ko: "설정 스크립트를 실행하고 로컬 파일을 새 워크트리마다 복사해 새 워크스페이스를 바로 쓸 수 있게 합니다.",
    },
    Message {
        id: "setup.workspace_setup.title",
        source: "Automate workspace setup",
        ko: "워크스페이스 설정 자동화",
    },
    Message {
        id: "sheet.category.all",
        source: "All",
        ko: "전체",
    },
    Message {
        id: "shell.agents.diag",
        source: "{n} diag",
        ko: "진단 {n}개",
    },
    Message {
        id: "shell.agents.main",
        source: "Main agent",
        ko: "메인 에이전트",
    },
    Message {
        id: "shell.agents.meta",
        source: "{duration} · {tokens} tok",
        ko: "{duration} · {tokens} 토큰",
    },
    Message {
        id: "shell.agents.no_output",
        source: "No output yet",
        ko: "아직 출력 없음",
    },
    Message {
        id: "shell.agents.ready",
        source: "Ready",
        ko: "준비됨",
    },
    Message {
        id: "shell.agents.running",
        source: "Agents running",
        ko: "에이전트 실행 중",
    },
    Message {
        id: "shell.agents.stop",
        source: "Stop agent",
        ko: "에이전트 중지",
    },
    Message {
        id: "shell.agents.thinking",
        source: "Thinking",
        ko: "생각 중",
    },
    Message {
        id: "shell.agents.waiting",
        source: "Waiting for approval",
        ko: "승인 대기",
    },
    Message {
        id: "shell.agents.working",
        source: "Working",
        ko: "작업 중",
    },
    Message {
        id: "shell.dock.resize_cols",
        source: "Resize split columns",
        ko: "분할 열 크기 조정",
    },
    Message {
        id: "shell.dock.resize_rows",
        source: "Resize split rows",
        ko: "분할 행 크기 조정",
    },
    Message {
        id: "shell.dock.split_here",
        source: "Split here",
        ko: "여기에 분할",
    },
    Message {
        id: "shell.header.inbox",
        source: "Inbox",
        ko: "받은 알림",
    },
    Message {
        id: "shell.header.inbox_n",
        source: "Inbox {n}",
        ko: "받은 알림 {n}",
    },
    Message {
        id: "shell.header.inspector",
        source: "Inspector",
        ko: "인스펙터",
    },
    Message {
        id: "shell.header.toggle_inspector",
        source: "Toggle inspector",
        ko: "인스펙터 전환",
    },
    Message {
        id: "shell.newtab.agent_settings",
        source: "Agent settings…",
        ko: "에이전트 설정…",
    },
    Message {
        id: "shell.newtab.create_browser",
        source: "New Browser Tab",
        ko: "새 브라우저 탭",
    },
    Message {
        id: "shell.newtab.create_chat",
        source: "New chat",
        ko: "새 채팅",
    },
    Message {
        id: "shell.newtab.create_file",
        source: "New Markdown",
        ko: "새 마크다운",
    },
    Message {
        id: "shell.newtab.create_settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "shell.newtab.create_terminal",
        source: "New Terminal",
        ko: "새 터미널",
    },
    Message {
        id: "shell.newtab.launch_agent",
        source: "Launch {name}",
        ko: "{name} 실행",
    },
    Message {
        id: "shell.newtab.launch_agent_menu",
        source: "Launch agent",
        ko: "에이전트 실행",
    },
    Message {
        id: "shell.newtab.launch_model",
        source: "{name} · {model}",
        ko: "{name} · {model}",
    },
    Message {
        id: "shell.newtab.launched",
        source: "Launched {name}",
        ko: "{name} 실행됨",
    },
    Message {
        id: "shell.newtab.new_browser",
        source: "New browser",
        ko: "새 브라우저",
    },
    Message {
        id: "shell.newtab.new_chat",
        source: "New chat",
        ko: "새 채팅",
    },
    Message {
        id: "shell.newtab.new_file",
        source: "New file",
        ko: "새 파일",
    },
    Message {
        id: "shell.newtab.new_terminal",
        source: "New terminal",
        ko: "새 터미널",
    },
    Message {
        id: "shell.newtab.new_workspace",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "shell.newtab.no_agents",
        source: "No agents detected",
        ko: "감지된 에이전트 없음",
    },
    Message {
        id: "shell.newtab.recent",
        source: "Recent",
        ko: "최근 항목",
    },
    Message {
        id: "shell.newtab.search_placeholder",
        source: "Search, e.g. Opus 5.5…",
        ko: "검색, 예: Opus 5.5…",
    },
    Message {
        id: "shell.newtab.session",
        source: "Session",
        ko: "세션",
    },
    Message {
        id: "shell.newtab.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "shell.newtab.tasks",
        source: "Tasks",
        ko: "작업",
    },
    Message {
        id: "shell.panes.chat",
        source: "Chat",
        ko: "채팅",
    },
    Message {
        id: "shell.panes.chat_readonly",
        source: "Chat (read-only)",
        ko: "채팅 (읽기 전용)",
    },
    Message {
        id: "shell.panes.empty",
        source: "Empty pane",
        ko: "빈 창",
    },
    Message {
        id: "shell.panes.readonly",
        source: "Read-only · open in primary to reply",
        ko: "읽기 전용 · 답장하려면 기본 창에서 열기",
    },
    Message {
        id: "shell.panes.session_missing",
        source: "Session not found",
        ko: "세션을 찾을 수 없음",
    },
    Message {
        id: "shell.percent",
        source: "{pct}%",
        ko: "{pct}%",
    },
    Message {
        id: "shell.pet.aria",
        source: "Pet, {mood}",
        ko: "펫, {mood}",
    },
    Message {
        id: "shell.pet.hide_suffix",
        source: " — hide",
        ko: " — 숨기기",
    },
    Message {
        id: "shell.popovers.cached_tokens",
        source: "Cached tokens",
        ko: "캐시된 토큰",
    },
    Message {
        id: "shell.popovers.close_menu",
        source: "Close menu",
        ko: "메뉴 닫기",
    },
    Message {
        id: "shell.popovers.cost",
        source: "Cost",
        ko: "비용",
    },
    Message {
        id: "shell.popovers.disconnected",
        source: "Disconnected",
        ko: "연결 끊김",
    },
    Message {
        id: "shell.popovers.label_desc",
        source: "{label} · {desc}",
        ko: "{label} · {desc}",
    },
    Message {
        id: "shell.popovers.listening",
        source: "{n} listening",
        ko: "{n}개 수신 중",
    },
    Message {
        id: "shell.popovers.manage_quick",
        source: "Manage quick commands…",
        ko: "빠른 명령 관리…",
    },
    Message {
        id: "shell.popovers.model",
        source: "Model",
        ko: "모델",
    },
    Message {
        id: "shell.popovers.name_detail",
        source: "{name} · {detail}",
        ko: "{name} · {detail}",
    },
    Message {
        id: "shell.popovers.no_ports",
        source: "No listening ports in your workspaces",
        ko: "워크스페이스에 수신 중인 포트가 없습니다",
    },
    Message {
        id: "shell.popovers.open",
        source: "open",
        ko: "열기",
    },
    Message {
        id: "shell.popovers.open_port",
        source: "Open localhost:{port} in browser",
        ko: "브라우저에서 localhost:{port} 열기",
    },
    Message {
        id: "shell.popovers.port_kill_failed",
        source: "Couldn't stop the process on :{port}",
        ko: ":{port} 프로세스를 중지하지 못했습니다",
    },
    Message {
        id: "shell.popovers.port_killed",
        source: "Stopped the process on :{port}",
        ko: ":{port} 프로세스 중지됨",
    },
    Message {
        id: "shell.popovers.ports",
        source: "Ports",
        ko: "포트",
    },
    Message {
        id: "shell.popovers.provider",
        source: "Provider",
        ko: "제공자",
    },
    Message {
        id: "shell.popovers.quick_commands",
        source: "Quick commands",
        ko: "빠른 명령",
    },
    Message {
        id: "shell.popovers.quick_count",
        source: "{n} saved",
        ko: "{n}개 저장됨",
    },
    Message {
        id: "shell.popovers.quick_run",
        source: "Run",
        ko: "실행",
    },
    Message {
        id: "shell.popovers.quick_run_aria",
        source: "Run most recent quick command",
        ko: "최근 빠른 명령 실행",
    },
    Message {
        id: "shell.popovers.span_hours_minutes",
        source: "{hours}h {rest}m",
        ko: "{hours}시간 {rest}분",
    },
    Message {
        id: "shell.popovers.span_under_minute",
        source: "<1m",
        ko: "<1분",
    },
    Message {
        id: "shell.popovers.ssh_detail",
        source: "{user}@{host}:{port} · {status}",
        ko: "{user}@{host}:{port} · {status}",
    },
    Message {
        id: "shell.popovers.stop_port",
        source: "Stop process on :{port}",
        ko: ":{port} 프로세스 중지",
    },
    Message {
        id: "shell.popovers.tokens",
        source: "Tokens",
        ko: "토큰",
    },
    Message {
        id: "shell.popovers.total",
        source: "Total",
        ko: "합계",
    },
    Message {
        id: "shell.popovers.usage",
        source: "Usage",
        ko: "사용량",
    },
    Message {
        id: "shell.popovers.usage_app",
        source: "This app",
        ko: "이 앱",
    },
    Message {
        id: "shell.popovers.usage_empty",
        source: "No usage yet",
        ko: "아직 사용량이 없습니다",
    },
    Message {
        id: "shell.popovers.usage_session",
        source: "This session",
        ko: "이 세션",
    },
    Message {
        id: "shell.rail.automations",
        source: "Automations",
        ko: "자동화",
    },
    Message {
        id: "shell.rail.checkpoint",
        source: "{status} · {comment}",
        ko: "{status} · {comment}",
    },
    Message {
        id: "shell.rail.clear_search",
        source: "Clear search",
        ko: "검색어 지우기",
    },
    Message {
        id: "shell.rail.go_back",
        source: "Go back",
        ko: "뒤로",
    },
    Message {
        id: "shell.rail.go_forward",
        source: "Go forward",
        ko: "앞으로",
    },
    Message {
        id: "shell.rail.inbox",
        source: "Inbox",
        ko: "받은 알림",
    },
    Message {
        id: "shell.rail.inbox_unread",
        source: "Inbox, {n} unread",
        ko: "받은 알림, 읽지 않음 {n}개",
    },
    Message {
        id: "shell.rail.launch_agent",
        source: "Launch agent",
        ko: "에이전트 실행",
    },
    Message {
        id: "shell.rail.more",
        source: "More",
        ko: "더 보기",
    },
    Message {
        id: "shell.rail.reveal",
        source: "Reveal current workspace",
        ko: "현재 워크스페이스 보기",
    },
    Message {
        id: "shell.rail.search",
        source: "Search",
        ko: "검색",
    },
    Message {
        id: "shell.rail.search_placeholder",
        source: "Search sessions and workspaces…",
        ko: "세션과 워크스페이스 검색…",
    },
    Message {
        id: "shell.rail.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "shell.rail.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "shell.rail.split_terminal",
        source: "Split with terminal",
        ko: "터미널로 분할",
    },
    Message {
        id: "shell.rail.tasks",
        source: "Tasks",
        ko: "작업",
    },
    Message {
        id: "shell.rail.terminal",
        source: "Terminal",
        ko: "터미널",
    },
    Message {
        id: "shell.rail.toggle_sidebar",
        source: "Toggle sidebar",
        ko: "사이드바 전환",
    },
    Message {
        id: "shell.rail.usage",
        source: "Usage",
        ko: "사용량",
    },
    Message {
        id: "shell.resize_inspector",
        source: "Resize inspector",
        ko: "인스펙터 크기 조절",
    },
    Message {
        id: "shell.resize_pane",
        source: "Resize pane",
        ko: "창 크기 조절",
    },
    Message {
        id: "shell.resize_sidebar",
        source: "Resize sidebar",
        ko: "사이드바 크기 조절",
    },
    Message {
        id: "shell.sidebar.activity",
        source: "Activity",
        ko: "활동",
    },
    Message {
        id: "shell.sidebar.agents",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "shell.sidebar.agents_summary",
        source: "{active} active · {total} total",
        ko: "{active}개 활성 · 전체 {total}개",
    },
    Message {
        id: "shell.sidebar.checklist",
        source: "Onboarding checklist",
        ko: "온보딩 체크리스트",
    },
    Message {
        id: "shell.sidebar.checklist_hide",
        source: "Hide",
        ko: "숨기기",
    },
    Message {
        id: "shell.sidebar.collapse_section",
        source: "Collapse {title}",
        ko: "{title} 접기",
    },
    Message {
        id: "shell.sidebar.expand_section",
        source: "Expand {title}",
        ko: "{title} 펼치기",
    },
    Message {
        id: "shell.sidebar.no_sessions",
        source: "No sessions match",
        ko: "일치하는 세션이 없습니다",
    },
    Message {
        id: "shell.sidebar.recent",
        source: "{n} recent",
        ko: "최근 {n}개",
    },
    Message {
        id: "shell.sidebar.remote_hosts",
        source: "Remote hosts",
        ko: "원격 호스트",
    },
    Message {
        id: "shell.sidebar.remote_row",
        source: "{label} · {status}",
        ko: "{label} · {status}",
    },
    Message {
        id: "shell.sidebar.scroll_above",
        source: "{n} more above · scroll",
        ko: "위에 {n}개 더 있음 · 스크롤",
    },
    Message {
        id: "shell.sidebar.scroll_below",
        source: "{n} more below · scroll",
        ko: "아래에 {n}개 더 있음 · 스크롤",
    },
    Message {
        id: "shell.sidebar.scroll_both",
        source: "{above} above · {below} below · scroll",
        ko: "위 {above}개 · 아래 {below}개 · 스크롤",
    },
    Message {
        id: "shell.sidebar.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "shell.sidebar.sessions_filtered",
        source: "{shown} of {total}",
        ko: "{total}개 중 {shown}개",
    },
    Message {
        id: "shell.sidebar.sessions_total",
        source: "{n} total",
        ko: "전체 {n}개",
    },
    Message {
        id: "shell.status.accounts",
        source: "Accounts: {name}",
        ko: "계정: {name}",
    },
    Message {
        id: "shell.status.accounts_title",
        source: "Accounts",
        ko: "계정",
    },
    Message {
        id: "shell.status.agents_busy",
        source: "{n, plural, one {# agent} other {# agents}} · {status}",
        ko: "에이전트 {n}개 · {status}",
    },
    Message {
        id: "shell.status.agents_count",
        source: "Agents",
        ko: "에이전트",
    },
    Message {
        id: "shell.status.attention",
        source: "{n} need attention",
        ko: "{n}개 확인 필요",
    },
    Message {
        id: "shell.status.attention_pill",
        source: "Agents needing you",
        ko: "확인 필요한 에이전트",
    },
    Message {
        id: "shell.status.attention_title",
        source: "Needs you",
        ko: "확인 필요",
    },
    Message {
        id: "shell.status.caffeinate",
        source: "Keep computer awake: {mode}",
        ko: "컴퓨터 절전 방지: {mode}",
    },
    Message {
        id: "shell.status.caffeinate_title",
        source: "Keep computer awake",
        ko: "컴퓨터 절전 방지",
    },
    Message {
        id: "shell.status.cwd",
        source: "Files · {cwd}",
        ko: "파일 · {cwd}",
    },
    Message {
        id: "shell.status.hide_pet",
        source: "Hide pet",
        ko: "펫 숨기기",
    },
    Message {
        id: "shell.status.keepawake_always",
        source: "On",
        ko: "켜짐",
    },
    Message {
        id: "shell.status.keepawake_always_desc",
        source: "Keep this computer awake continuously",
        ko: "이 컴퓨터를 계속 깨어 있게 유지",
    },
    Message {
        id: "shell.status.keepawake_busy",
        source: "Auto",
        ko: "자동",
    },
    Message {
        id: "shell.status.keepawake_busy_desc",
        source: "Stay awake while an agent is working",
        ko: "에이전트가 작업하는 동안 깨어 있기",
    },
    Message {
        id: "shell.status.keepawake_off",
        source: "Off",
        ko: "꺼짐",
    },
    Message {
        id: "shell.status.keepawake_off_desc",
        source: "Allow normal system sleep behavior",
        ko: "일반 절전 동작 허용",
    },
    Message {
        id: "shell.status.listening_ports",
        source: "Listening ports: {text}",
        ko: "수신 중인 포트: {text}",
    },
    Message {
        id: "shell.status.memory",
        source: "Memory",
        ko: "메모리",
    },
    Message {
        id: "shell.status.no_attention",
        source: "Nothing needs you",
        ko: "확인할 항목 없음",
    },
    Message {
        id: "shell.status.open_commit",
        source: "Open commit · {commit}",
        ko: "커밋 열기 · {commit}",
    },
    Message {
        id: "shell.status.pet_label",
        source: "{label} · {text}",
        ko: "{label} · {text}",
    },
    Message {
        id: "shell.status.ports",
        source: "{n, plural, one {1 port} other {# ports}}",
        ko: "{n}개 포트",
    },
    Message {
        id: "shell.status.ports_zero",
        source: "Ports — {n} listening",
        ko: "포트 — {n}개 수신 중",
    },
    Message {
        id: "shell.status.remaining_left",
        source: "{remaining} left",
        ko: "{remaining}개 남음",
    },
    Message {
        id: "shell.status.resources",
        source: "Resources",
        ko: "리소스",
    },
    Message {
        id: "shell.status.resources_title",
        source: "Resource usage",
        ko: "리소스 사용량",
    },
    Message {
        id: "shell.status.sessions_count",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "shell.status.show_files",
        source: "Show workspace files: {cwd}",
        ko: "워크스페이스 파일 보기: {cwd}",
    },
    Message {
        id: "shell.status.show_pet",
        source: "Show pet",
        ko: "펫 보기",
    },
    Message {
        id: "shell.status.ssh",
        source: "SSH",
        ko: "SSH",
    },
    Message {
        id: "shell.status.ssh_none",
        source: "No SSH hosts saved",
        ko: "저장된 SSH 호스트 없음",
    },
    Message {
        id: "shell.status.ssh_status_connected",
        source: "connected",
        ko: "연결됨",
    },
    Message {
        id: "shell.status.ssh_status_disconnected",
        source: "disconnected",
        ko: "연결 안 됨",
    },
    Message {
        id: "shell.status.ssh_title",
        source: "SSH hosts",
        ko: "SSH 호스트",
    },
    Message {
        id: "shell.status.terminals_count",
        source: "Terminal processes",
        ko: "터미널 프로세스",
    },
    Message {
        id: "shell.status.tokens_total",
        source: "Tokens: {value}",
        ko: "토큰: {value}",
    },
    Message {
        id: "shell.status.usage",
        source: "Usage: {text}",
        ko: "사용량: {text}",
    },
    Message {
        id: "shell.status.usage_accounts",
        source: "Profiles",
        ko: "프로필",
    },
    Message {
        id: "shell.status.usage_cost",
        source: "Cost",
        ko: "비용",
    },
    Message {
        id: "shell.status.usage_limit_active",
        source: "{kind} · {status}",
        ko: "{kind} · {status}",
    },
    Message {
        id: "shell.status.usage_no_limit",
        source: "No provider rate-limit headers yet",
        ko: "공급자 요청 한도 헤더 없음",
    },
    Message {
        id: "shell.status.usage_provider",
        source: "Provider",
        ko: "공급자",
    },
    Message {
        id: "shell.status.usage_quota",
        source: "Rate limit",
        ko: "요청 한도",
    },
    Message {
        id: "shell.status.usage_remaining",
        source: "{remaining} of {limit} remaining",
        ko: "{limit}개 중 {remaining}개 남음",
    },
    Message {
        id: "shell.status.usage_remaining_only",
        source: "{remaining} remaining",
        ko: "{remaining}개 남음",
    },
    Message {
        id: "shell.status.usage_reset",
        source: "Resets in {time}",
        ko: "{time} 후 재설정",
    },
    Message {
        id: "shell.status.usage_reset_label",
        source: "Reset",
        ko: "재설정",
    },
    Message {
        id: "shell.status.usage_retry",
        source: "Retry in {n}s",
        ko: "{n}초 후 재시도",
    },
    Message {
        id: "shell.status.usage_retry_label",
        source: "Retry",
        ko: "재시도",
    },
    Message {
        id: "shell.status.usage_tokens",
        source: "Tokens",
        ko: "토큰",
    },
    Message {
        id: "shell.status.usage_used",
        source: "{pct}% used",
        ko: "{pct}% 사용",
    },
    Message {
        id: "shell.status.usage_used_unit",
        source: "Used",
        ko: "사용",
    },
    Message {
        id: "shell.tabs.close_split",
        source: "Close split pane: {title}",
        ko: "분할 창 닫기: {title}",
    },
    Message {
        id: "shell.tabs.close_tab",
        source: "Close tab {title}",
        ko: "탭 닫기: {title}",
    },
    Message {
        id: "shell.tabs.new_session",
        source: "New session",
        ko: "새 세션",
    },
    Message {
        id: "shell.tabs.new_tab",
        source: "New tab",
        ko: "새 탭",
    },
    Message {
        id: "shell.tabs.session_tabs",
        source: "Session tabs",
        ko: "세션 탭",
    },
    Message {
        id: "shell.tabs.show_more",
        source: "{n, plural, one {Show # more tab} other {Show # more tabs}}",
        ko: "탭 {n}개 더 보기",
    },
    Message {
        id: "shell.tabs.split_pane",
        source: "split pane",
        ko: "분할 창",
    },
    Message {
        id: "shell.tabs.tabs",
        source: "Tabs",
        ko: "탭",
    },
    Message {
        id: "shell.tabs.toggle_split",
        source: "Toggle split orientation",
        ko: "분할 방향 전환",
    },
    Message {
        id: "shell.window.close",
        source: "Close window",
        ko: "창 닫기",
    },
    Message {
        id: "shell.window.fullscreen",
        source: "Toggle full screen",
        ko: "전체 화면 전환",
    },
    Message {
        id: "shell.window.maximize",
        source: "Maximize window",
        ko: "창 최대화",
    },
    Message {
        id: "shell.window.minimize",
        source: "Minimize window",
        ko: "창 최소화",
    },
    Message {
        id: "shell.workspaces.agent_working",
        source: "Agent working",
        ko: "에이전트 작업 중",
    },
    Message {
        id: "shell.workspaces.agents_running",
        source: "{n, plural, one {# agent running} other {# agents running}}",
        ko: "에이전트 {n}개 실행 중",
    },
    Message {
        id: "shell.workspaces.board",
        source: "Workspace board",
        ko: "워크스페이스 보드",
    },
    Message {
        id: "shell.workspaces.card_aria",
        source: "{name}, {branch}{current}{pr}",
        ko: "{name}, {branch}{current}{pr}",
    },
    Message {
        id: "shell.workspaces.cleanup",
        source: "Clean up workspaces",
        ko: "워크스페이스 정리",
    },
    Message {
        id: "shell.workspaces.collapse",
        source: "Collapse",
        ko: "접기",
    },
    Message {
        id: "shell.workspaces.current",
        source: ", current",
        ko: ", 현재",
    },
    Message {
        id: "shell.workspaces.detached",
        source: "detached HEAD",
        ko: "분리된 HEAD",
    },
    Message {
        id: "shell.workspaces.empty_active",
        source: "No workspaces match",
        ko: "일치하는 워크스페이스가 없습니다",
    },
    Message {
        id: "shell.workspaces.empty_archived",
        source: "No archived workspaces",
        ko: "보관된 워크스페이스가 없습니다",
    },
    Message {
        id: "shell.workspaces.empty_sleeping",
        source: "No sleeping workspaces",
        ko: "절전 중인 워크스페이스가 없습니다",
    },
    Message {
        id: "shell.workspaces.expand",
        source: "Expand",
        ko: "펼치기",
    },
    Message {
        id: "shell.workspaces.filter_active",
        source: "Active",
        ko: "활성",
    },
    Message {
        id: "shell.workspaces.filter_archived",
        source: "Archived",
        ko: "보관",
    },
    Message {
        id: "shell.workspaces.filter_sleeping",
        source: "Sleeping",
        ko: "절전",
    },
    Message {
        id: "shell.workspaces.group_aria",
        source: "{action} {name}, {n} workspaces",
        ko: "{action} {name}, 워크스페이스 {n}개",
    },
    Message {
        id: "shell.workspaces.group_repo",
        source: "Group by repository",
        ko: "저장소별로 묶기",
    },
    Message {
        id: "shell.workspaces.mark_aria",
        source: "{agent} {state}",
        ko: "{agent} {state}",
    },
    Message {
        id: "shell.workspaces.mark_done",
        source: "done",
        ko: "완료",
    },
    Message {
        id: "shell.workspaces.mark_failed",
        source: "failed",
        ko: "실패",
    },
    Message {
        id: "shell.workspaces.mark_waiting",
        source: "waiting for you",
        ko: "확인 대기 중",
    },
    Message {
        id: "shell.workspaces.mark_working",
        source: "working",
        ko: "작업 중",
    },
    Message {
        id: "shell.workspaces.missing",
        source: "folder missing",
        ko: "폴더 없음",
    },
    Message {
        id: "shell.workspaces.more",
        source: "{n} more · collapse groups",
        ko: "{n}개 더 있음 · 그룹 접기",
    },
    Message {
        id: "shell.workspaces.needs_you",
        source: "Needs you",
        ko: "확인 필요",
    },
    Message {
        id: "shell.workspaces.new",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "shell.workspaces.none_found",
        source: "No workspaces found",
        ko: "워크스페이스가 없습니다",
    },
    Message {
        id: "shell.workspaces.pr_aria",
        source: ", PR {label} {state}{checks}",
        ko: ", PR {label} {state}{checks}",
    },
    Message {
        id: "shell.workspaces.pr_checks",
        source: ", checks {checks}",
        ko: ", 검사 {checks}",
    },
    Message {
        id: "shell.workspaces.projects",
        source: "Projects",
        ko: "프로젝트",
    },
    Message {
        id: "shell.workspaces.show_active",
        source: "Show active workspaces",
        ko: "활성 워크스페이스 보기",
    },
    Message {
        id: "shell.workspaces.show_archived",
        source: "Show archived workspaces",
        ko: "보관된 워크스페이스 보기",
    },
    Message {
        id: "shell.workspaces.show_flat",
        source: "Show a flat list",
        ko: "평면 목록으로 보기",
    },
    Message {
        id: "shell.workspaces.show_sleeping",
        source: "Show sleeping workspaces",
        ko: "절전 워크스페이스 보기",
    },
    Message {
        id: "shell.workspaces.title",
        source: "Workspaces",
        ko: "워크스페이스",
    },
    Message {
        id: "skills.args",
        source: "args: {hint}",
        ko: "인수: {hint}",
    },
    Message {
        id: "skills.clear",
        source: "Clear",
        ko: "지우기",
    },
    Message {
        id: "skills.disable",
        source: "Disable",
        ko: "비활성화",
    },
    Message {
        id: "skills.disabled",
        source: "disabled",
        ko: "비활성",
    },
    Message {
        id: "skills.empty_hint",
        source: "Add a SKILL.md under .claude/skills, .agents/skills or .lumen/skills, or a markdown file under commands.",
        ko: ".claude/skills, .agents/skills 또는 .lumen/skills에 SKILL.md를 두거나 commands 폴더 아래에 마크다운 파일을 추가하세요.",
    },
    Message {
        id: "skills.empty_new_hint",
        source: "New skill and New command create a templated file in this workspace's .lumen folder.",
        ko: "새 스킬과 새 명령은 이 워크스페이스의 .lumen 폴더에 템플릿 파일을 만듭니다.",
    },
    Message {
        id: "skills.empty_title",
        source: "No skills or commands yet",
        ko: "아직 스킬이나 명령이 없습니다",
    },
    Message {
        id: "skills.enable",
        source: "Enable",
        ko: "활성화",
    },
    Message {
        id: "skills.enabled_n",
        source: "{enabled}/{total} enabled",
        ko: "{total}개 중 {enabled}개 활성",
    },
    Message {
        id: "skills.filter",
        source: "Show: {label}",
        ko: "표시: {label}",
    },
    Message {
        id: "skills.freshness.up_to_date",
        source: "Up to date",
        ko: "최신",
    },
    Message {
        id: "skills.freshness.update_available",
        source: "Update available",
        ko: "업데이트 가능",
    },
    Message {
        id: "skills.install",
        source: "Install",
        ko: "설치",
    },
    Message {
        id: "skills.install_cancel",
        source: "Cancel",
        ko: "취소",
    },
    Message {
        id: "skills.install_confirm",
        source: "Install skill",
        ko: "스킬 설치",
    },
    Message {
        id: "skills.install_detail",
        source: "Install a skill from a git URL or a local folder into this workspace.",
        ko: "git URL 또는 로컬 폴더에서 이 작업 공간으로 스킬을 설치합니다.",
    },
    Message {
        id: "skills.install_hint",
        source: "Accepts https://host/repo.git or /path/to/skill-folder",
        ko: "https://host/repo.git 또는 /스킬-폴더/경로",
    },
    Message {
        id: "skills.install_placeholder",
        source: "git URL or local path",
        ko: "git URL 또는 로컬 경로",
    },
    Message {
        id: "skills.install_title",
        source: "Install skill",
        ko: "스킬 설치",
    },
    Message {
        id: "skills.list_label",
        source: "Skills and commands",
        ko: "스킬과 명령",
    },
    Message {
        id: "skills.new_command",
        source: "New command",
        ko: "새 명령",
    },
    Message {
        id: "skills.new_skill",
        source: "New skill",
        ko: "새 스킬",
    },
    Message {
        id: "skills.no_description",
        source: "(no description)",
        ko: "(설명 없음)",
    },
    Message {
        id: "skills.off",
        source: "Off",
        ko: "꺼짐",
    },
    Message {
        id: "skills.on",
        source: "On",
        ko: "켜짐",
    },
    Message {
        id: "skills.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "skills.refresh",
        source: "Refresh",
        ko: "새로고침",
    },
    Message {
        id: "skills.row_aria",
        source: "{kind} {name}",
        ko: "{kind} {name}",
    },
    Message {
        id: "skills.scope.user",
        source: "user",
        ko: "사용자",
    },
    Message {
        id: "skills.scope.workspace",
        source: "workspace",
        ko: "워크스페이스",
    },
    Message {
        id: "skills.search_placeholder",
        source: "Search skills and commands (type to filter)",
        ko: "스킬과 명령 검색(입력해서 필터)",
    },
    Message {
        id: "skills.share",
        source: "Share",
        ko: "공유",
    },
    Message {
        id: "skills.share_close",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "skills.share_detail",
        source: "A shareable copy of the skill was written and its path copied to the clipboard.",
        ko: "공유용 스킬 사본을 저장하고 경로를 클립보드에 복사했습니다.",
    },
    Message {
        id: "skills.share_title",
        source: "Share skill",
        ko: "스킬 공유",
    },
    Message {
        id: "skills.shown_n",
        source: "{n} shown · type to search names, descriptions and roots",
        ko: "{n}개 표시 · 이름, 설명, 위치를 검색하려면 입력하세요",
    },
    Message {
        id: "skills.update",
        source: "Update",
        ko: "업데이트",
    },
    Message {
        id: "state.dictation.cancelled",
        source: "Dictation cancelled",
        ko: "받아쓰기를 취소했습니다",
    },
    Message {
        id: "state.dictation.discarded",
        source: "Dictation finished after the active session changed; the text was discarded.",
        ko: "활성 세션이 바뀐 뒤 받아쓰기가 끝나 텍스트를 버렸습니다.",
    },
    Message {
        id: "state.dictation.done",
        source: "Dictated {chars} characters",
        ko: "{chars}자를 받아쓰기했습니다",
    },
    Message {
        id: "state.dictation.endpoint_failed",
        source: "Transcription failed: {problem}",
        ko: "전사 실패: {problem}",
    },
    Message {
        id: "state.dictation.endpoint_no_key",
        source: "No provider API key is configured for transcription. Set OPENGATEWAY_API_KEY or OPENAI_API_KEY, or use local Whisper.",
        ko: "전사에 쓸 제공자 API 키가 없습니다. OPENGATEWAY_API_KEY 또는 OPENAI_API_KEY를 설정하거나 로컬 Whisper를 사용하세요.",
    },
    Message {
        id: "state.dictation.endpoint_problem",
        source: "Transcription endpoint problem: {problem}",
        ko: "전사 엔드포인트 문제: {problem}",
    },
    Message {
        id: "state.dictation.endpoint_saved",
        source: "Transcription endpoint saved",
        ko: "전사 엔드포인트를 저장했습니다",
    },
    Message {
        id: "state.dictation.engine_set",
        source: "Dictation engine: {engine}",
        ko: "받아쓰기 엔진: {engine}",
    },
    Message {
        id: "state.dictation.hold_too_short",
        source: "Hold the shortcut longer to dictate.",
        ko: "받아쓰려면 단축키를 더 오래 누르세요.",
    },
    Message {
        id: "state.dictation.language_set",
        source: "Dictation language: {language}",
        ko: "받아쓰기 언어: {language}",
    },
    Message {
        id: "state.dictation.local_failed",
        source: "Local transcription failed: {detail}",
        ko: "로컬 전사 실패: {detail}",
    },
    Message {
        id: "state.dictation.local_model_missing",
        source: "Whisper model not found at {path}. Check the path in Settings > Chat & agent.",
        ko: "{path}에서 Whisper 모델을 찾을 수 없습니다. 설정 → 채팅 및 에이전트에서 경로를 확인하세요.",
    },
    Message {
        id: "state.dictation.local_no_binary",
        source: "Local Whisper is not installed. Install whisper.cpp so whisper-cli is on PATH, or set an endpoint.",
        ko: "로컬 Whisper가 설치되어 있지 않습니다. whisper-cli가 PATH에 있도록 whisper.cpp를 설치하거나 엔드포인트를 설정하세요.",
    },
    Message {
        id: "state.dictation.local_no_model",
        source: "Local Whisper has no model path. Set the Whisper model path in Settings > Chat & agent.",
        ko: "로컬 Whisper 모델 경로가 없습니다. 설정 → 채팅 및 에이전트에서 Whisper 모델 경로를 지정하세요.",
    },
    Message {
        id: "state.dictation.local_start_failed",
        source: "Could not start whisper-cli: {detail}",
        ko: "whisper-cli를 시작할 수 없습니다: {detail}",
    },
    Message {
        id: "state.dictation.local_timeout",
        source: "Local transcription timed out.",
        ko: "로컬 전사 시간이 초과되었습니다.",
    },
    Message {
        id: "state.dictation.local_unavailable",
        source: "Local Whisper is unavailable.",
        ko: "로컬 Whisper를 사용할 수 없습니다.",
    },
    Message {
        id: "state.dictation.model_saved",
        source: "Transcription model saved",
        ko: "전사 모델을 저장했습니다",
    },
    Message {
        id: "state.dictation.no_microphone",
        source: "No microphone was found. Connect a microphone and check the system input device.",
        ko: "마이크를 찾을 수 없습니다. 마이크를 연결하고 시스템 입력 장치를 확인하세요.",
    },
    Message {
        id: "state.dictation.no_recorder",
        source: "No audio recorder found. Install ffmpeg or sox (arecord or parecord on Linux) and try again.",
        ko: "오디오 녹음기를 찾을 수 없습니다. ffmpeg 또는 sox(Linux에서는 arecord나 parecord)를 설치한 뒤 다시 시도하세요.",
    },
    Message {
        id: "state.dictation.no_speech",
        source: "No speech was recognized.",
        ko: "인식된 말이 없습니다.",
    },
    Message {
        id: "state.dictation.permission_linux",
        source: "Microphone access is blocked or no audio server is reachable. Check PipeWire or PulseAudio and audio device permissions.",
        ko: "마이크 접근이 차단되었거나 오디오 서버에 연결할 수 없습니다. PipeWire 또는 PulseAudio와 오디오 장치 권한을 확인하세요.",
    },
    Message {
        id: "state.dictation.permission_macos",
        source: "Microphone access is blocked. Open System Settings > Privacy & Security > Microphone, allow Lumen and the recorder or terminal, then try again.",
        ko: "마이크 접근이 차단되었습니다. 시스템 설정 > 개인정보 보호 및 보안 > 마이크에서 Lumen과 녹음기 또는 터미널을 허용한 뒤 다시 시도하세요.",
    },
    Message {
        id: "state.dictation.permission_other",
        source: "Microphone access is blocked. Allow microphone access in system privacy settings.",
        ko: "마이크 접근이 차단되었습니다. 시스템 개인정보 설정에서 마이크 접근을 허용하세요.",
    },
    Message {
        id: "state.dictation.permission_windows",
        source: "Microphone access is blocked. Open Settings > Privacy & security > Microphone, allow desktop apps, then try again.",
        ko: "마이크 접근이 차단되었습니다. 설정 > 개인 정보 및 보안 > 마이크에서 데스크톱 앱을 허용한 뒤 다시 시도하세요.",
    },
    Message {
        id: "state.dictation.read_failed",
        source: "Could not read the recording: {detail}",
        ko: "녹음 파일을 읽을 수 없습니다: {detail}",
    },
    Message {
        id: "state.dictation.recorder_failed",
        source: "Audio recording failed: {detail}",
        ko: "오디오 녹음 실패: {detail}",
    },
    Message {
        id: "state.dictation.recorder_produced_nothing",
        source: "{program} produced no audio.",
        ko: "{program, josa, 이, 가} 오디오를 만들지 않았습니다.",
    },
    Message {
        id: "state.dictation.recorder_start_failed",
        source: "Could not start the audio recorder: {detail}",
        ko: "오디오 녹음기를 시작할 수 없습니다: {detail}",
    },
    Message {
        id: "state.dictation.recording_hint",
        source: "Recording… Press Ctrl+Shift+M or Stop to transcribe, Esc to cancel.",
        ko: "녹음 중… Ctrl+Shift+M 또는 중지를 눌러 전사하고, Esc로 취소하세요.",
    },
    Message {
        id: "state.dictation.silence_stop_off",
        source: "Silence auto-stop off",
        ko: "무음 자동 종료 끔",
    },
    Message {
        id: "state.dictation.silence_stop_on",
        source: "Silence auto-stop on",
        ko: "무음 자동 종료 켬",
    },
    Message {
        id: "state.dictation.thread_failed",
        source: "Could not start dictation: {err}",
        ko: "받아쓰기를 시작하지 못했습니다: {err}",
    },
    Message {
        id: "state.dictation.too_long",
        source: "The recording is too large to transcribe (limit {limit} bytes).",
        ko: "녹음 파일이 너무 커서 전사할 수 없습니다(한도 {limit}바이트).",
    },
    Message {
        id: "state.dictation.transcribing",
        source: "Transcribing…",
        ko: "전사 중…",
    },
    Message {
        id: "state.dictation.whisper_model_saved",
        source: "Whisper model path saved",
        ko: "Whisper 모델 경로를 저장했습니다",
    },
    Message {
        id: "state.msg.a_commit_message_is_already_being_drafted",
        source: "A commit message is already being drafted",
        ko: "커밋 메시지를 이미 작성 중입니다",
    },
    Message {
        id: "state.msg.a_file_operation_stopped_unexpectedly",
        source: "A file operation stopped unexpectedly",
        ko: "파일 작업이 예기치 않게 중지되었습니다",
    },
    Message {
        id: "state.msg.a_file_operation_stopped_unexpectedly_2",
        source: "A file operation stopped unexpectedly.",
        ko: "파일 작업이 예기치 않게 중지되었습니다.",
    },
    Message {
        id: "state.msg.a_forge_action_is_already_running",
        source: "A forge action is already running",
        ko: "포지 작업이 이미 실행 중입니다",
    },
    Message {
        id: "state.msg.a_native_program_must_be_built_first_debug_lldb_dap_prog_5bbcd20",
        source: "A native program must be built first: /debug lldb-dap <program>, or a launch.json",
        ko: "네이티브 프로그램은 먼저 빌드해야 합니다: /debug lldb-dap <program> 또는 launch.json",
    },
    Message {
        id: "state.msg.a_skill_with_that_name_already_exists",
        source: "A skill with that name already exists",
        ko: "같은 이름의 스킬이 이미 있습니다",
    },
    Message {
        id: "state.msg.account_profile_name",
        source: "Account profile: {name}",
        ko: "계정 프로필: {name}",
    },
    Message {
        id: "state.msg.active_project_id",
        source: "Active project: {id}",
        ko: "활성 프로젝트: {id}",
    },
    Message {
        id: "state.msg.add_a_name_rel",
        source: "Add a name: {rel}",
        ko: "이름을 추가하세요: {rel}",
    },
    Message {
        id: "state.msg.added_a_review_note",
        source: "Added a review note",
        ko: "리뷰 노트 추가됨",
    },
    Message {
        id: "state.msg.added_automation_arg0_disabled",
        source: "Added automation {arg0} (disabled)",
        ko: "자동화 {arg0} 추가됨 (비활성화)",
    },
    Message {
        id: "state.msg.address_is_empty",
        source: "address is empty",
        ko: "주소가 비었습니다",
    },
    Message {
        id: "state.msg.agent_cli_detection_failed",
        source: "Agent CLI detection failed",
        ko: "에이전트 CLI 감지 실패",
    },
    Message {
        id: "state.msg.agent_is_turned_off_in_settings",
        source: "{name} is turned off in Settings",
        ko: "{name, josa, 은, 는} 설정에서 꺼져 있습니다",
    },
    Message {
        id: "state.msg.all_breakpoints_removed",
        source: "All breakpoints removed",
        ko: "모든 중단점 제거됨",
    },
    Message {
        id: "state.msg.already_at_first_history_entry",
        source: "Already at first history entry",
        ko: "이미 첫 기록 항목입니다",
    },
    Message {
        id: "state.msg.already_at_latest_history_entry",
        source: "Already at latest history entry",
        ko: "이미 최신 기록 항목입니다",
    },
    Message {
        id: "state.msg.amended_and_pushed",
        source: "Amended and pushed",
        ko: "수정하고 푸시했습니다",
    },
    Message {
        id: "state.msg.amended_the_last_commit",
        source: "Amended the last commit",
        ko: "마지막 커밋을 수정했습니다",
    },
    Message {
        id: "state.msg.annotation_error_err",
        source: "Annotation error: {err}",
        ko: "주석 오류: {err}",
    },
    Message {
        id: "state.msg.another_automation_is_still_running_its_precheck",
        source: "another automation is still running its precheck",
        ko: "다른 자동화가 아직 사전 검사를 실행 중입니다",
    },
    Message {
        id: "state.msg.another_edit_is_still_being_applied",
        source: "another edit is still being applied",
        ko: "다른 편집이 아직 적용 중입니다",
    },
    Message {
        id: "state.msg.another_git_command_is_running",
        source: "Another git command is running",
        ko: "다른 git 명령이 실행 중입니다",
    },
    Message {
        id: "state.msg.appended",
        source: "appended",
        ko: "추가됨",
    },
    Message {
        id: "state.msg.approval_id_is_no_longer_pending",
        source: "Approval #{id} is no longer pending",
        ko: "승인 #{id, josa, 은, 는} 더 이상 대기 중이 아닙니다",
    },
    Message {
        id: "state.msg.approval_needed_tool",
        source: "Approval needed · {tool}",
        ko: "승인 필요 · {tool}",
    },
    Message {
        id: "state.msg.approvals_arg0",
        source: "Approvals: {arg0}",
        ko: "승인: {arg0}",
    },
    Message {
        id: "state.msg.approved_n_hunk_s_of_tool_call_id",
        source: "Approved {n} hunk(s) of tool call #{id}",
        ko: "도구 호출 #{id}의 {n}개 변경 구간을 승인했습니다",
    },
    Message {
        id: "state.msg.approved_tool_call_id",
        source: "Approved tool call #{id}",
        ko: "도구 호출 #{id, josa, 을, 를} 승인했습니다",
    },
    Message {
        id: "state.msg.arg0",
        source: "{arg0}…",
        ko: "{arg0}…",
    },
    Message {
        id: "state.msg.arg0_arg1",
        source: "{arg0} {arg1}",
        ko: "{arg0} {arg1}",
    },
    Message {
        id: "state.msg.arg0_arg1_arg2",
        source: "{arg0} {arg1} · {arg2}",
        ko: "{arg0} {arg1} · {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_arg2_2",
        source: "{arg0}:{arg1} {arg2}",
        ko: "{arg0}:{arg1} {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_running_arg2",
        source: "{arg0} #{arg1} running · {arg2}",
        ko: "{arg0} #{arg1} 실행 중 · {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_selected_note_text_to_send_feedback",
        source: "{arg0}:{arg1} selected · /note <text> to send feedback",
        ko: "{arg0}:{arg1} 선택됨 · 피드백을 보내려면 /note <text>",
    },
    Message {
        id: "state.msg.arg0_arg1_stopped",
        source: "{arg0} #{arg1} stopped",
        ko: "{arg0} #{arg1} 중지됨",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_overwrite_or_reload",
        source: "{arg0} changed on disk · Overwrite or Reload",
        ko: "{arg0, josa, 이, 가} 디스크에서 변경됨 · 덮어쓰기 또는 다시 불러오기",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_reloaded",
        source: "{arg0} changed on disk · reloaded",
        ko: "{arg0, josa, 이, 가} 디스크에서 변경됨 · 다시 불러옴",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_save_to_overwrite_reload_to_reload",
        source: "{arg0} changed on disk · /save! to overwrite · /reload to reload",
        ko: "{arg0, josa, 이, 가} 디스크에서 변경됨 · 덮어쓰려면 /save! · 다시 불러오려면 /reload",
    },
    Message {
        id: "state.msg.arg0_count_items",
        source: "{arg0} · {count} items",
        ko: "{arg0} · {count}개 항목",
    },
    Message {
        id: "state.msg.arg0_cursors",
        source: "{arg0} cursors",
        ko: "커서 {arg0}개",
    },
    Message {
        id: "state.msg.arg0_cursors_arg1_selected",
        source: "{arg0} cursors · {arg1} selected",
        ko: "커서 {arg0}개 · {arg1} 선택됨",
    },
    Message {
        id: "state.msg.arg0_failed_summary",
        source: "{arg0} failed · {summary}",
        ko: "{arg0} 실패 · {summary}",
    },
    Message {
        id: "state.msg.arg0_for_arg1",
        source: "{arg0} for '{arg1}'",
        ko: "'{arg1}'에 대한 {arg0}",
    },
    Message {
        id: "state.msg.arg0_has_nothing_to_run",
        source: "{arg0} has nothing to run",
        ko: "{arg0}에 실행할 항목이 없습니다",
    },
    Message {
        id: "state.msg.arg0_is_larger_than_arg1_kb_it_stays_read_only_in_the_vi_3287ef3",
        source: "{arg0} is larger than {arg1} KB: it stays read-only in the viewer (no editing, no language server)",
        ko: "{arg0, josa, 이, 가} {arg1} KB보다 커서 뷰어에서 읽기 전용으로 유지됩니다 (편집 불가, 언어 서버 없음)",
    },
    Message {
        id: "state.msg.arg0_is_not_available_reason",
        source: "{arg0} is not available: {reason}",
        ko: "{arg0, josa, 을, 를} 사용할 수 없습니다: {reason}",
    },
    Message {
        id: "state.msg.arg0_isn_t_installed_arg1",
        source: "{arg0} isn't installed · {arg1}",
        ko: "{arg0, josa, 이, 가} 설치되어 있지 않습니다 · {arg1}",
    },
    Message {
        id: "state.msg.arg0_match_arg1_arg2_at_line_arg3",
        source: "{arg0}: match {arg1}/{arg2} at line {arg3}",
        ko: "{arg0}: {arg1}/{arg2} 일치, {arg3}번째 줄",
    },
    Message {
        id: "state.msg.arg0_notifications_arg1",
        source: "{arg0} notifications {arg1}",
        ko: "{arg0} 알림 {arg1}",
    },
    Message {
        id: "state.msg.arg0_sound_arg1",
        source: "{arg0} sound: {arg1}",
        ko: "{arg0} 소리: {arg1}",
    },
    Message {
        id: "state.msg.arg0_workspace_changed_bridge_not_attached",
        source: "{arg0} · workspace changed, bridge not attached",
        ko: "{arg0} · 워크스페이스가 바뀌어 브리지가 연결되지 않음",
    },
    Message {
        id: "state.msg.at_most_max_images_per_message_images_per_message",
        source: "At most {MAX_IMAGES_PER_MESSAGE} images per message",
        ko: "메시지당 최대 {MAX_IMAGES_PER_MESSAGE}개 이미지",
    },
    Message {
        id: "state.msg.attach_picker_unavailable",
        source: "No file chooser is available on this system.",
        ko: "이 시스템에서는 파일 선택 창을 쓸 수 없습니다.",
    },
    Message {
        id: "state.msg.attached_arg0",
        source: "Attached {arg0}",
        ko: "{arg0} 첨부됨",
    },
    Message {
        id: "state.msg.attached_image_name",
        source: "Attached image {name}",
        ko: "이미지 {name} 첨부됨",
    },
    Message {
        id: "state.msg.automation_deleted_id",
        source: "Deleted automation {id}",
        ko: "자동화 {id} 삭제됨",
    },
    Message {
        id: "state.msg.automation_error_err",
        source: "Automation error: {err}",
        ko: "자동화 오류: {err}",
    },
    Message {
        id: "state.msg.automation_id_arg0",
        source: "Automation {id} {arg0}",
        ko: "자동화 {id} {arg0}",
    },
    Message {
        id: "state.msg.automation_id_checking",
        source: "Automation {id} · checking",
        ko: "자동화 {id} · 확인 중",
    },
    Message {
        id: "state.msg.automation_id_status_detail",
        source: "Automation {id} · {status}{detail}",
        ko: "자동화 {id} · {status}{detail}",
    },
    Message {
        id: "state.msg.automation_id_status_workspace_workspace",
        source: "Automation {id} · {status} · workspace {workspace}",
        ko: "자동화 {id} · {status} · 워크스페이스 {workspace}",
    },
    Message {
        id: "state.msg.automation_saved_name",
        source: "Saved automation {name}",
        ko: "자동화 {name} 저장됨",
    },
    Message {
        id: "state.msg.automation_workspace_could_not_be_activated_path",
        source: "automation workspace could not be activated: {path}",
        ko: "자동화 워크스페이스를 활성화하지 못했습니다: {path}",
    },
    Message {
        id: "state.msg.automation_workspace_is_not_a_directory_path",
        source: "automation workspace is not a directory: {path}",
        ko: "자동화 워크스페이스가 디렉터리가 아닙니다: {path}",
    },
    Message {
        id: "state.msg.automations_refreshed",
        source: "Automations refreshed",
        ko: "자동화를 새로 고쳤습니다",
    },
    Message {
        id: "state.msg.background_command_failed",
        source: "Background command failed",
        ko: "백그라운드 명령 실패",
    },
    Message {
        id: "state.msg.background_command_failed_arg0",
        source: "Background command failed: {arg0}",
        ko: "백그라운드 명령 실패: {arg0}",
    },
    Message {
        id: "state.msg.bell_in_cwd",
        source: "Bell in {cwd}",
        ko: "{cwd}에서 벨",
    },
    Message {
        id: "state.msg.bell_in_terminal",
        source: "Bell in terminal",
        ko: "터미널에서 벨",
    },
    Message {
        id: "state.msg.binary_file_copy_is_unavailable",
        source: "Binary file: copy is unavailable",
        ko: "바이너리 파일: 복사할 수 없습니다",
    },
    Message {
        id: "state.msg.binary_files_cannot_be_edited",
        source: "Binary files cannot be edited",
        ko: "바이너리 파일은 편집할 수 없습니다",
    },
    Message {
        id: "state.msg.blocked_outside_workspace_path",
        source: "Blocked (outside workspace): {path}",
        ko: "차단됨 (워크스페이스 밖): {path}",
    },
    Message {
        id: "state.msg.blocked_secret_file_path",
        source: "Blocked (secret file): {path}",
        ko: "차단됨 (비밀 파일): {path}",
    },
    Message {
        id: "state.msg.blocked_secret_path_path",
        source: "Blocked (secret path): {path}",
        ko: "차단됨 (비밀 경로): {path}",
    },
    Message {
        id: "state.msg.bookmark_removed",
        source: "Bookmark removed",
        ko: "북마크를 삭제했습니다",
    },
    Message {
        id: "state.msg.bookmark_saved",
        source: "Bookmark saved",
        ko: "북마크를 저장했습니다",
    },
    Message {
        id: "state.msg.breakpoint_removed_from_line_arg0",
        source: "Breakpoint removed from line {arg0}",
        ko: "{arg0}번 줄에서 중단점 제거됨",
    },
    Message {
        id: "state.msg.breakpoint_set_on_line_arg0",
        source: "Breakpoint set on line {arg0}",
        ko: "{arg0}번 줄에 중단점 설정됨",
    },
    Message {
        id: "state.msg.breakpoints_were_not_saved_err",
        source: "Breakpoints were not saved: {err}",
        ko: "중단점을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.broadcast_input_off_for_this_terminal_pane",
        source: "Broadcast input off for this terminal pane",
        ko: "이 터미널 창에 입력 브로드캐스트 꺼짐",
    },
    Message {
        id: "state.msg.broadcast_input_on_for_this_terminal_pane",
        source: "Broadcast input on for this terminal pane",
        ko: "이 터미널 창에 입력 브로드캐스트 켜짐",
    },
    Message {
        id: "state.msg.browser",
        source: "Browser",
        ko: "브라우저",
    },
    Message {
        id: "state.msg.browser_bridge_detached",
        source: "Browser bridge detached",
        ko: "브라우저 브리지 분리됨",
    },
    Message {
        id: "state.msg.browser_err",
        source: "Browser: {err}",
        ko: "브라우저: {err}",
    },
    Message {
        id: "state.msg.browser_history_error_err",
        source: "Browser history error: {err}",
        ko: "브라우저 기록 오류: {err}",
    },
    Message {
        id: "state.msg.browser_new_tab",
        source: "New tab",
        ko: "새 탭",
    },
    Message {
        id: "state.msg.browser_open_external_failed",
        source: "Could not open the default browser",
        ko: "기본 브라우저를 열 수 없습니다",
    },
    Message {
        id: "state.msg.browser_opened_external",
        source: "Opened in the default browser",
        ko: "기본 브라우저에서 열었습니다",
    },
    Message {
        id: "state.msg.busy_press_esc_or_stop_first",
        source: "Busy — press Esc or /stop first",
        ko: "사용 중 — 먼저 Esc 또는 /stop을 누르세요",
    },
    Message {
        id: "state.msg.busy_stop_or_wait_first",
        source: "Busy — stop or wait first",
        ko: "사용 중 — 먼저 중지하거나 기다리세요",
    },
    Message {
        id: "state.msg.cancelled",
        source: "Cancelled",
        ko: "취소됨",
    },
    Message {
        id: "state.msg.cancelled_count_items_of_shown_were_already_deleted",
        source: "Cancelled · {count} items of {shown} were already deleted",
        ko: "취소됨 · {shown} 중 {count}개 항목은 이미 삭제됨",
    },
    Message {
        id: "state.msg.cancelled_shown_was_not_created",
        source: "Cancelled · {shown} was not created",
        ko: "취소됨 · {shown, josa, 이, 가} 만들어지지 않았습니다",
    },
    Message {
        id: "state.msg.cannot_duplicate_a_link_rel",
        source: "Cannot duplicate a link: {rel}",
        ko: "링크는 복제할 수 없습니다: {rel}",
    },
    Message {
        id: "state.msg.cannot_inspect_path",
        source: "Cannot inspect: {path}",
        ko: "확인할 수 없습니다: {path}",
    },
    Message {
        id: "state.msg.cannot_move_path_into_itself",
        source: "Cannot move {path} into itself",
        ko: "{path, josa, 을, 를} 자기 안으로 옮길 수 없습니다",
    },
    Message {
        id: "state.msg.cannot_move_the_only_primary_tab_into_a_split_pane",
        source: "Cannot move the only primary tab into a split pane",
        ko: "유일한 기본 탭은 분할 창으로 옮길 수 없습니다",
    },
    Message {
        id: "state.msg.cannot_read_path_err",
        source: "Cannot read {path}: {err}",
        ko: "{path, josa, 을, 를} 읽지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.cannot_rename_here_err",
        source: "Cannot rename here: {err}",
        ko: "여기서 이름을 바꿀 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.cannot_restore_a_file_over_directory_path",
        source: "cannot restore a file over directory: {path}",
        ko: "디렉터리 위에 파일을 복원할 수 없습니다: {path}",
    },
    Message {
        id: "state.msg.cannot_split_a_single_tab_pane_by_itself",
        source: "Cannot split a single-tab pane by itself",
        ko: "탭이 하나뿐인 창은 분할할 수 없습니다",
    },
    Message {
        id: "state.msg.captured_annotation_id",
        source: "Captured annotation {id}",
        ko: "주석 {id} 캡처됨",
    },
    Message {
        id: "state.msg.captured_design_annotation_id",
        source: "Captured design annotation {id}",
        ko: "디자인 주석 {id} 캡처됨",
    },
    Message {
        id: "state.msg.changed_verb_arg0",
        source: "{changed_verb} {arg0}",
        ko: "{changed_verb} {arg0}",
    },
    Message {
        id: "state.msg.chat_is_running_close_the_tab_again_to_stop_it",
        source: "Chat is running · close the tab again to stop it",
        ko: "채팅이 실행 중입니다 · 중지하려면 탭을 다시 닫으세요",
    },
    Message {
        id: "state.msg.check_out_a_branch_before_pushing",
        source: "Check out a branch before pushing",
        ko: "푸시하기 전에 브랜치를 체크아웃하세요",
    },
    Message {
        id: "state.msg.checkpoint_arg0_arg1",
        source: "Checkpoint {arg0} · {arg1}",
        ko: "체크포인트 {arg0} · {arg1}",
    },
    Message {
        id: "state.msg.checkpoint_path_has_a_file_as_a_parent_relative",
        source: "checkpoint path has a file as a parent: {relative}",
        ko: "체크포인트 경로의 상위에 파일이 있습니다: {relative}",
    },
    Message {
        id: "state.msg.checks_failed_err",
        source: "Checks failed: {err}",
        ko: "검사 실패: {err}",
    },
    Message {
        id: "state.msg.checks_loaded_count",
        source: "Checks loaded: {count}",
        ko: "검사 {count}개 불러옴",
    },
    Message {
        id: "state.msg.cleared_console_and_network_logs",
        source: "Cleared console and network logs",
        ko: "콘솔 및 네트워크 로그 지움",
    },
    Message {
        id: "state.msg.cleared_finished_agents",
        source: "Cleared finished agents",
        ko: "완료된 에이전트 지움",
    },
    Message {
        id: "state.msg.cleared_what",
        source: "Cleared {what}",
        ko: "{what} 지움",
    },
    Message {
        id: "state.msg.click_a_line_of_the_diff_first",
        source: "Click a line of the diff first",
        ko: "먼저 diff의 한 줄을 클릭하세요",
    },
    Message {
        id: "state.msg.clipboard_holds_no_image",
        source: "Clipboard holds no image",
        ko: "클립보드에 이미지가 없습니다",
    },
    Message {
        id: "state.msg.clipboard_image_paste_failed_error",
        source: "Clipboard image paste failed: {error}",
        ko: "클립보드 이미지 붙여넣기 실패: {error}",
    },
    Message {
        id: "state.msg.clipboard_image_reader_stopped",
        source: "Clipboard image reader stopped",
        ko: "클립보드 이미지 판독기가 중지되었습니다",
    },
    Message {
        id: "state.msg.clipboard_is_empty",
        source: "Clipboard is empty",
        ko: "클립보드가 비었습니다",
    },
    Message {
        id: "state.msg.clipboard_unavailable",
        source: "Clipboard unavailable",
        ko: "클립보드를 쓸 수 없습니다",
    },
    Message {
        id: "state.msg.closed_arg0_other_tabs",
        source: "Closed {arg0} other tabs",
        ko: "다른 탭 {arg0}개 닫음",
    },
    Message {
        id: "state.msg.closed_arg0_tabs",
        source: "Closed {arg0} tabs",
        ko: "탭 {arg0}개 닫음",
    },
    Message {
        id: "state.msg.closed_buffer",
        source: "Closed buffer",
        ko: "버퍼 닫힘",
    },
    Message {
        id: "state.msg.closed_terminal_tab",
        source: "Closed terminal tab",
        ko: "터미널 탭 닫힘",
    },
    Message {
        id: "state.msg.code_action_discarded_the_buffer_changed_meanwhile",
        source: "Code action discarded · the buffer changed meanwhile",
        ko: "코드 작업 버림 · 그 사이 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.code_actions_enter_runs_esc_closes",
        source: "Code actions · Enter runs · Esc closes",
        ko: "코드 작업 · Enter 실행 · Esc 닫기",
    },
    Message {
        id: "state.msg.collapsed_folders",
        source: "Collapsed folders",
        ko: "폴더 접음",
    },
    Message {
        id: "state.msg.column_selection_cleared",
        source: "Column selection cleared",
        ko: "열 선택 지움",
    },
    Message {
        id: "state.msg.command_done",
        source: "Command done",
        ko: "명령 완료",
    },
    Message {
        id: "state.msg.command_is_not_on_path_install",
        source: "`{command}` is not on PATH: {install}",
        ko: "PATH에 없는 명령 `{command}`: {install}",
    },
    Message {
        id: "state.msg.comment_failed_err",
        source: "Comment failed: {err}",
        ko: "댓글 실패: {err}",
    },
    Message {
        id: "state.msg.comment_posted",
        source: "Comment posted",
        ko: "댓글 게시됨",
    },
    Message {
        id: "state.msg.commented_lines",
        source: "Commented lines",
        ko: "줄을 주석 처리했습니다",
    },
    Message {
        id: "state.msg.commit",
        source: "Commit",
        ko: "커밋",
    },
    Message {
        id: "state.msg.commit_commit_is_empty",
        source: "Commit {commit} is empty",
        ko: "커밋 {commit, josa, 이, 가} 비어 있습니다",
    },
    Message {
        id: "state.msg.commit_message_request_failed_detail",
        source: "Commit message request failed: {detail}",
        ko: "커밋 메시지 요청 실패: {detail}",
    },
    Message {
        id: "state.msg.commit_view_finished_after_the_workspace_changed",
        source: "Commit view finished after the workspace changed",
        ko: "워크스페이스 변경 후 커밋 보기 완료됨",
    },
    Message {
        id: "state.msg.committed",
        source: "Committed",
        ko: "커밋했습니다",
    },
    Message {
        id: "state.msg.committed_and_pushed",
        source: "Committed and pushed",
        ko: "커밋하고 푸시했습니다",
    },
    Message {
        id: "state.msg.compacted_context",
        source: "Compacted context",
        ko: "컨텍스트 압축됨",
    },
    Message {
        id: "state.msg.compacted_session_context_before_after_messages",
        source: "Compacted session context: {before} → {after} messages",
        ko: "세션 컨텍스트를 압축했습니다: {before} → {after}개 메시지",
    },
    Message {
        id: "state.msg.compacted_session_context_locally_before_after_messages",
        source: "Compacted session context locally: {before} → {after} messages",
        ko: "세션 컨텍스트를 로컬에서 압축했습니다: {before} → {after}개 메시지",
    },
    Message {
        id: "state.msg.compacting_context",
        source: "Compacting context…",
        ko: "컨텍스트 압축 중…",
    },
    Message {
        id: "state.msg.compacting_context_2",
        source: "Compacting context",
        ko: "컨텍스트 압축 중",
    },
    Message {
        id: "state.msg.compaction_already_running",
        source: "Compaction already running…",
        ko: "압축이 이미 실행 중…",
    },
    Message {
        id: "state.msg.compaction_model_failed_error_using_a_local_summary",
        source: "Compaction model failed ({error}); using a local summary",
        ko: "압축 모델 실패 ({error}); 로컬 요약 사용",
    },
    Message {
        id: "state.msg.compaction_stopped_session_no_longer_exists",
        source: "Compaction stopped: session no longer exists",
        ko: "압축 중지됨: 세션이 더 이상 없습니다",
    },
    Message {
        id: "state.msg.companion_did_not_start_err",
        source: "Companion did not start: {err}",
        ko: "컴패니언이 시작되지 않았습니다: {err}",
    },
    Message {
        id: "state.msg.companion_started_enter_the_code_on_your_phone",
        source: "Companion started · enter the code on your phone",
        ko: "컴패니언 시작됨 · 휴대폰에 코드를 입력하세요",
    },
    Message {
        id: "state.msg.companion_stopped",
        source: "Companion stopped",
        ko: "컴패니언 중지됨",
    },
    Message {
        id: "state.msg.compound_arg0_lists_no_configurations",
        source: "Compound `{arg0}` lists no configurations",
        ko: "컴파운드 `{arg0}`에 나열된 구성이 없습니다",
    },
    Message {
        id: "state.msg.compound_arg0_no_launch_configuration_named_member",
        source: "Compound `{arg0}`: no launch configuration named `{member}`",
        ko: "컴파운드 `{arg0}`: `{member}` 실행 구성이 없습니다",
    },
    Message {
        id: "state.msg.configuration_arg0_no_debug_adapter_for_type_arg1_arg2",
        source: "Configuration `{arg0}`: no debug adapter for type `{arg1}` ({arg2})",
        ko: "구성 `{arg0}`: `{arg1}` 유형의 디버그 어댑터 없음 ({arg2})",
    },
    Message {
        id: "state.msg.confirm_merge_of_arg0_click_merge_again",
        source: "Confirm merge of #{arg0}: click Merge again",
        ko: "#{arg0} 병합 확인: 병합을 다시 클릭하세요",
    },
    Message {
        id: "state.msg.console_and_network_logs_cleared",
        source: "Console and network logs cleared",
        ko: "콘솔 및 네트워크 로그 지움",
    },
    Message {
        id: "state.msg.copied_arg0_characters_from_the_terminal",
        source: "Copied {arg0} characters from the terminal",
        ko: "터미널에서 {arg0}자 복사함",
    },
    Message {
        id: "state.msg.copied_chars_characters",
        source: "Copied {chars} characters",
        ko: "{chars}자를 복사했습니다",
    },
    Message {
        id: "state.msg.copied_count_characters",
        source: "Copied {count} characters",
        ko: "{count}자를 복사했습니다",
    },
    Message {
        id: "state.msg.copied_file",
        source: "Copied file",
        ko: "파일을 복사했습니다",
    },
    Message {
        id: "state.msg.copied_last_command_output_count_characters",
        source: "Copied last command output ({count} characters)",
        ko: "마지막 명령 출력을 복사했습니다 ({count}자)",
    },
    Message {
        id: "state.msg.copied_link",
        source: "Copied link",
        ko: "링크를 복사했습니다",
    },
    Message {
        id: "state.msg.copied_name_install_command",
        source: "Copied {name} install command",
        ko: "{name} 설치 명령을 복사했습니다",
    },
    Message {
        id: "state.msg.copied_terminal_output",
        source: "Copied terminal output",
        ko: "터미널 출력을 복사했습니다",
    },
    Message {
        id: "state.msg.copied_the_review_notes",
        source: "Copied the review notes",
        ko: "리뷰 노트를 복사했습니다",
    },
    Message {
        id: "state.msg.copied_to_clipboard",
        source: " · copied to clipboard",
        ko: " · 클립보드에 복사됨",
    },
    Message {
        id: "state.msg.copied_what",
        source: "Copied {what}",
        ko: "{what, josa, 을, 를} 복사했습니다",
    },
    Message {
        id: "state.msg.copying_to_shown",
        source: "Copying to {shown}",
        ko: "{shown, josa, 으로, 로} 복사 중",
    },
    Message {
        id: "state.msg.could_not_create_config_folder_err",
        source: "Could not create config folder: {err}",
        ko: "설정 폴더를 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_file_err",
        source: "Could not create file: {err}",
        ko: "파일을 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_folder_err",
        source: "Could not create folder: {err}",
        ko: "폴더를 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_note_err",
        source: "Could not create note: {err}",
        ko: "노트를 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_notes_folder_err",
        source: "Could not create notes folder: {err}",
        ko: "노트 폴더를 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_rel_err",
        source: "Could not create {rel}: {err}",
        ko: "{rel, josa, 을, 를} 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_create_the_attachment_folder",
        source: "could not create the attachment folder",
        ko: "첨부 파일 폴더를 만들지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_create_themes_folder_err",
        source: "Could not create themes folder: {err}",
        ko: "테마 폴더를 만들지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_shown",
        source: "Could not delete {shown}",
        ko: "{shown, josa, 을, 를} 삭제하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_delete_shown_err",
        source: "Could not delete {shown}: {err}",
        ko: "{shown, josa, 을, 를} 삭제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_target_err",
        source: "Could not delete {target}: {err}",
        ko: "{target, josa, 을, 를} 삭제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_target_folders_with_content_need_rm_r",
        source: "Could not delete {target}: folders with content need /rm -r",
        ko: "{target, josa, 을, 를} 삭제하지 못했습니다: 내용이 있는 폴더는 /rm -r이 필요합니다",
    },
    Message {
        id: "state.msg.could_not_duplicate_to_shown",
        source: "Could not duplicate to {shown}",
        ko: "{shown, josa, 으로, 로} 복제하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_duplicate_to_shown_err",
        source: "Could not duplicate to {shown}: {err}",
        ko: "{shown, josa, 으로, 로} 복제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_export_usage_err",
        source: "Could not export usage: {err}",
        ko: "사용량을 내보내지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_forget_trust_err",
        source: "Could not forget trust: {err}",
        ko: "신뢰를 지우지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_import_keybindings_err",
        source: "Could not import keybindings: {err}",
        ko: "단축키를 가져오지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_import_stem_err",
        source: "Could not import {stem}: {err}",
        ko: "{stem, josa, 을, 를} 가져오지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_list_workspace_error",
        source: "Could not list workspace: {error}",
        ko: "워크스페이스를 나열하지 못했습니다: {error}",
    },
    Message {
        id: "state.msg.could_not_move_from_err",
        source: "Could not move {from}: {err}",
        ko: "{from, josa, 을, 를} 옮기지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_open_arg0",
        source: "Could not open {arg0}",
        ko: "{arg0, josa, 을, 를} 열지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_open_in_arg0",
        source: "Could not open in {arg0}",
        ko: "{arg0}에서 열지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_open_target",
        source: "Could not open {target}",
        ko: "{target, josa, 을, 를} 열지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_open_the_file_manager",
        source: "Could not open the file manager",
        ko: "파일 관리자를 열지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_open_url",
        source: "Could not open {url}",
        ko: "{url, josa, 을, 를} 열지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_read_snapshot_object_hash_err",
        source: "could not read snapshot object {hash}: {err}",
        ko: "스냅샷 객체 {hash, josa, 을, 를} 읽지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_read_target_err",
        source: "Could not read {target}: {err}",
        ko: "{target, josa, 을, 를} 읽지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_read_the_workspace_err",
        source: "Could not read the workspace: {err}",
        ko: "워크스페이스를 읽지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_read_the_workspace_plugins",
        source: "Could not read the workspace plugins",
        ko: "워크스페이스 플러그인을 읽지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_read_trimmed_as_a_text_file",
        source: "Could not read {trimmed} as a text file",
        ko: "{trimmed, josa, 을, 를} 텍스트 파일로 읽지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_remove_name_err",
        source: "Could not remove {name}: {err}",
        ko: "{name, josa, 을, 를} 제거하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_restore_err",
        source: "Could not restore: {err}",
        ko: "복원하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_revoke_err",
        source: "Could not revoke: {err}",
        ko: "해제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_accounts_err",
        source: "Could not save accounts: {err}",
        ko: "계정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_agent_settings_err",
        source: "Could not save agent settings: {err}",
        ko: "에이전트 설정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_pet_preferences_err",
        source: "Could not save pet preferences: {err}",
        ko: "펫 설정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_quick_commands_err",
        source: "Could not save quick commands: {err}",
        ko: "빠른 명령을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_repository_settings_err",
        source: "Could not save repository settings: {err}",
        ko: "저장소 설정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_review_notes_said",
        source: "Could not save review notes: {said}",
        ko: "리뷰 노트를 저장하지 못했습니다: {said}",
    },
    Message {
        id: "state.msg.could_not_save_shortcuts_why",
        source: "Could not save shortcuts: {why}",
        ko: "단축키를 저장하지 못했습니다: {why}",
    },
    Message {
        id: "state.msg.could_not_save_skill_state_err",
        source: "Could not save skill state: {err}",
        ko: "스킬 상태를 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_workflow_settings",
        source: "Could not save workflow settings: {err}",
        ko: "워크플로 설정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_save_workspace_list_err",
        source: "Could not save workspace list: {err}",
        ko: "워크스페이스 목록을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_split_pane",
        source: "Could not split pane",
        ko: "창을 분할하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_start_clipboard_image_reader",
        source: "Could not start clipboard image reader",
        ko: "클립보드 이미지 판독기를 시작하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_start_the_agent_for_the_commit_message",
        source: "Could not start the agent for the commit message",
        ko: "커밋 메시지용 에이전트를 시작하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_switch_to_path",
        source: "Could not switch to {path}",
        ko: "{path, josa, 으로, 로} 전환하지 못했습니다",
    },
    Message {
        id: "state.msg.could_not_trust_repository_settings_err",
        source: "Could not trust repository settings: {err}",
        ko: "저장소 설정을 신뢰하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_trust_the_hooks_err",
        source: "Could not trust the hooks: {err}",
        ko: "훅을 신뢰하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_trust_the_mcp_servers_err",
        source: "Could not trust the MCP servers: {err}",
        ko: "MCP 서버를 신뢰하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_withdraw_repository_settings_trust_err",
        source: "Could not withdraw repository settings trust: {err}",
        ko: "저장소 설정 신뢰를 해제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_withdraw_trust_err",
        source: "Could not withdraw trust: {err}",
        ko: "신뢰를 해제하지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_write_image_err",
        source: "could not write image: {err}",
        ko: "이미지를 쓰지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.could_not_write_theme_err",
        source: "Could not write theme: {err}",
        ko: "테마를 쓰지 못했습니다: {err}",
    },
    Message {
        id: "state.msg.count_diagnostics",
        source: "{count} diagnostics",
        ko: "진단 항목 {count}개",
    },
    Message {
        id: "state.msg.count_items_copied",
        source: "{count} items copied.",
        ko: "{count}개 항목 복사됨.",
    },
    Message {
        id: "state.msg.count_items_removed",
        source: "{count} items removed.",
        ko: "{count}개 항목 삭제됨.",
    },
    Message {
        id: "state.msg.count_messages_queued",
        source: "{count} messages queued",
        ko: "{count}개 메시지가 대기열에 추가됨",
    },
    Message {
        id: "state.msg.created_arg0_arg1",
        source: "Created {arg0}: {arg1}",
        ko: "{arg0} 만듦: {arg1}",
    },
    Message {
        id: "state.msg.created_rel",
        source: "Created {rel}",
        ko: "{rel} 만듦",
    },
    Message {
        id: "state.msg.created_shown",
        source: "Created {shown}",
        ko: "{shown} 만듦",
    },
    Message {
        id: "state.msg.creating_path",
        source: "creating {path}",
        ko: "{path} 만드는 중",
    },
    Message {
        id: "state.msg.creating_what",
        source: "creating {what}",
        ko: "{what} 만드는 중",
    },
    Message {
        id: "state.msg.cut_editor_selection",
        source: "Cut editor selection",
        ko: "편집기 선택 내용 잘라냄",
    },
    Message {
        id: "state.msg.cut_selection",
        source: "Cut selection",
        ko: "선택 내용 잘라냄",
    },
    Message {
        id: "state.msg.dap_spawn_failed_err",
        source: "DAP spawn failed: {err}",
        ko: "DAP 시작 실패: {err}",
    },
    Message {
        id: "state.msg.dap_starting_program_via_adapter",
        source: "DAP starting {program} via {adapter}",
        ko: "DAP가 {adapter}를 통해 {program} 시작 중",
    },
    Message {
        id: "state.msg.dap_stdin_unavailable",
        source: "DAP stdin unavailable",
        ko: "DAP 표준 입력을 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.dap_stdout_unavailable",
        source: "DAP stdout unavailable",
        ko: "DAP 표준 출력을 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.dap_stopped",
        source: "DAP stopped",
        ko: "DAP 중지됨",
    },
    Message {
        id: "state.msg.dap_stopped_reason",
        source: "DAP stopped: {reason}",
        ko: "DAP 중지됨: {reason}",
    },
    Message {
        id: "state.msg.dap_terminated",
        source: "DAP terminated",
        ko: "DAP 종료됨",
    },
    Message {
        id: "state.msg.dap_write_failed",
        source: "DAP write failed",
        ko: "DAP 쓰기 실패",
    },
    Message {
        id: "state.msg.debug_adapters_adapters_debug_run_configuration_debug_ad_0f4b683",
        source: "Debug adapters: {adapters} · /debug run [configuration] · /debug <adapter> <program> [args] · /debug attach <adapter> <pid|host:port> · /debug continue|next|in|out|pause|stop|restart|eval <expr>",
        ko: "디버그 어댑터: {adapters} · /debug run [configuration] · /debug <adapter> <program> [args] · /debug attach <adapter> <pid|host:port> · /debug continue|next|in|out|pause|stop|restart|eval <expr>",
    },
    Message {
        id: "state.msg.debug_attach_adapter_pid_host_port_program",
        source: "/debug attach <adapter> <pid | host:port | program>",
        ko: "/debug attach <adapter> <pid | host:port | program>",
    },
    Message {
        id: "state.msg.debug_fbreak_function_if_expression",
        source: "/debug fbreak <function> [if <expression>]",
        ko: "/debug fbreak <function> [if <expression>]",
    },
    Message {
        id: "state.msg.debug_frame_number",
        source: "/debug frame <number>",
        ko: "/debug frame <number>",
    },
    Message {
        id: "state.msg.debug_session_finished_code",
        source: "Debug session finished{code}",
        ko: "디버그 세션 종료됨{code}",
    },
    Message {
        id: "state.msg.debug_session_label",
        source: "Debug session: {label}",
        ko: "디버그 세션: {label}",
    },
    Message {
        id: "state.msg.debug_session_label_ended",
        source: "Debug session: {label} (ended)",
        ko: "디버그 세션: {label} (종료됨)",
    },
    Message {
        id: "state.msg.debug_session_stopped",
        source: "Debug session stopped",
        ko: "디버그 세션 중지됨",
    },
    Message {
        id: "state.msg.debug_thread_id",
        source: "/debug thread <id>",
        ko: "/debug thread <id>",
    },
    Message {
        id: "state.msg.debug_unwatch_number_or_expression",
        source: "/debug unwatch <number or expression>",
        ko: "/debug unwatch <번호 또는 식>",
    },
    Message {
        id: "state.msg.debug_watch_expression",
        source: "/debug watch <expression>",
        ko: "/debug watch <식>",
    },
    Message {
        id: "state.msg.debugger_disconnected",
        source: "Debugger disconnected",
        ko: "디버거 연결 해제됨",
    },
    Message {
        id: "state.msg.debugger_text",
        source: "Debugger: {text}",
        ko: "디버거: {text}",
    },
    Message {
        id: "state.msg.debugging_arg0",
        source: "Debugging {arg0}",
        ko: "{arg0} 디버깅 중",
    },
    Message {
        id: "state.msg.debugging_could_not_start_text",
        source: "Debugging could not start: {text}",
        ko: "디버깅을 시작하지 못했습니다: {text}",
    },
    Message {
        id: "state.msg.debugging_ended_reason",
        source: "Debugging ended: {reason}",
        ko: "디버깅 종료됨: {reason}",
    },
    Message {
        id: "state.msg.debugging_name",
        source: "debugging {name}",
        ko: "{name} 디버깅 중",
    },
    Message {
        id: "state.msg.deleted_count_session",
        source: "Deleted {count} session",
        ko: "세션 {count}개 삭제됨",
    },
    Message {
        id: "state.msg.deleted_count_sessions",
        source: "Deleted {count} sessions",
        ko: "세션 {count}개 삭제됨",
    },
    Message {
        id: "state.msg.deleted_files",
        source: "Deleted {files}",
        ko: "{files} 삭제됨",
    },
    Message {
        id: "state.msg.deleted_shown",
        source: "Deleted {shown}",
        ko: "{shown} 삭제됨",
    },
    Message {
        id: "state.msg.deleting_count_items",
        source: "deleting {count} items",
        ko: "항목 {count}개 삭제 중",
    },
    Message {
        id: "state.msg.deleting_path",
        source: "deleting {path}",
        ko: "{path} 삭제 중",
    },
    Message {
        id: "state.msg.deleting_shown",
        source: "Deleting {shown}",
        ko: "{shown} 삭제 중",
    },
    Message {
        id: "state.msg.denied_tool_call_id",
        source: "Denied tool call #{id}",
        ko: "도구 호출 #{id, josa, 을, 를} 거부했습니다",
    },
    Message {
        id: "state.msg.desktop_notifications_are_off",
        source: "desktop notifications are off",
        ko: "데스크톱 알림 꺼짐",
    },
    Message {
        id: "state.msg.device_emulation_cleared",
        source: "Device emulation cleared",
        ko: "기기 에뮬레이션을 해제했습니다",
    },
    Message {
        id: "state.msg.device_revoked",
        source: "Device revoked",
        ko: "기기 해제됨",
    },
    Message {
        id: "state.msg.diagnostics_failed_worker_stopped_without_results",
        source: "Diagnostics failed: worker stopped without results",
        ko: "진단 실패: 작업자가 결과 없이 중지되었습니다",
    },
    Message {
        id: "state.msg.discarded_changes_in_files",
        source: "Discarded changes in {files}",
        ko: "{files}의 변경을 버렸습니다",
    },
    Message {
        id: "state.msg.discarded_unsaved_edits",
        source: "Discarded unsaved edits",
        ko: "저장되지 않은 편집 내용 버림",
    },
    Message {
        id: "state.msg.do_not_disturb_off",
        source: "Do not disturb off",
        ko: "방해 금지 꺼짐",
    },
    Message {
        id: "state.msg.do_not_disturb_on",
        source: "Do not disturb on",
        ko: "방해 금지 켜짐",
    },
    Message {
        id: "state.msg.done_arg0",
        source: "{done} · {arg0}",
        ko: "{done} · {arg0}",
    },
    Message {
        id: "state.msg.done_in_the_previous_workspace",
        source: "{done} (in the previous workspace)",
        ko: "{done} (이전 워크스페이스)",
    },
    Message {
        id: "state.msg.drafted_a_commit_message",
        source: "Drafted a commit message",
        ko: "커밋 메시지를 작성했습니다",
    },
    Message {
        id: "state.msg.dropped_path_typed_in_the_terminal",
        source: "Dropped path typed in the terminal",
        ko: "끌어다 놓은 경로를 터미널에 입력했습니다",
    },
    Message {
        id: "state.msg.duplicated_to_shown",
        source: "Duplicated to {shown}",
        ko: "{shown, josa, 으로, 로} 복제됨",
    },
    Message {
        id: "state.msg.e13_file_exists_add_to_override",
        source: "E13: File exists (add ! to override)",
        ko: "E13: 파일이 이미 있습니다 (!를 붙여 덮어쓰기",
    },
    Message {
        id: "state.msg.e212_can_t_open_file_for_writing",
        source: "E212: Can't open file for writing",
        ko: "E212: 쓰기용으로 파일을 열 수 없습니다",
    },
    Message {
        id: "state.msg.e212_can_t_open_file_for_writing_err",
        source: "E212: Can't open file for writing: {err}",
        ko: "E212: 쓰기용으로 파일을 열 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.e212_can_t_write_path_w_file_only_writes_inside_the_workspace",
        source: "E212: Can't write \"{path}\": `:w <file>` only writes inside the workspace",
        ko: "E212: \"{path}\"에 쓰기 실패: `:w <file>`로는 워크스페이스 안에만 쓸 수 있습니다",
    },
    Message {
        id: "state.msg.e212_can_t_write_path_w_only_writes_inside_the_workspace_why",
        source: "E212: Can't write \"{path}\": `:w` only writes inside the workspace ({why})",
        ko: "E212: \"{path}\"에 쓰기 실패: `:w`로는 워크스페이스 안에만 쓸 수 있습니다 ({why})",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_error",
        source: "E484: Can't open file {path}: {error}",
        ko: "E484: 파일 {path, josa, 을, 를} 열 수 없습니다: {error}",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_over_8_mib",
        source: "E484: Can't open file {path} (over 8 MiB)",
        ko: "E484: 파일 {path, josa, 을, 를} 열 수 없습니다 (8 MiB 초과)",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_why",
        source: "E484: Can't open file {path} ({why})",
        ko: "E484: 파일 {path, josa, 을, 를} 열 수 없습니다 ({why})",
    },
    Message {
        id: "state.msg.e502_path_is_a_directory",
        source: "E502: \"{path}\" is a directory",
        ko: "E502: \"{path}\" 경로는 디렉터리입니다",
    },
    Message {
        id: "state.msg.earlier_files_were_rolled_back",
        source: "earlier files were rolled back",
        ko: "이전 파일을 되돌렸습니다",
    },
    Message {
        id: "state.msg.edit_failed_err",
        source: "Edit failed: {err}",
        ko: "편집 실패: {err}",
    },
    Message {
        id: "state.msg.edit_the_command_then_press_enter",
        source: "Edit the command, then press Enter",
        ko: "명령을 편집한 뒤 Enter를 누르세요",
    },
    Message {
        id: "state.msg.edit_the_message_and_press_enter_to_resend",
        source: "Edit the message and press Enter to resend",
        ko: "메시지를 편집한 뒤 Enter를 눌러 다시 보내세요",
    },
    Message {
        id: "state.msg.edit_the_title_and_press_enter",
        source: "Edit the title and press Enter",
        ko: "제목을 편집하고 Enter를 누르세요",
    },
    Message {
        id: "state.msg.editing_arg0_esc_to_leave_arg1_s_to_save",
        source: "Editing {arg0} · Esc to leave · {arg1}+S to save",
        ko: "{arg0} 편집 중 · 나가려면 Esc · 저장하려면 {arg1}+S",
    },
    Message {
        id: "state.msg.editing_arg0_unsaved_esc_to_leave_arg1_s_to_save",
        source: "Editing {arg0} · unsaved · Esc to leave · {arg1}+S to save",
        ko: "{arg0} 편집 중 · 저장 안 됨 · 나가려면 Esc · 저장하려면 {arg1}+S",
    },
    Message {
        id: "state.msg.editing_arg0_unsaved_save_or_reload_to_refresh",
        source: "Editing {arg0} · unsaved · /save or /reload to refresh",
        ko: "{arg0} 편집 중 · 저장 안 됨 · 새로고침하려면 /save 또는 /reload",
    },
    Message {
        id: "state.msg.editing_path",
        source: "Editing {path}",
        ko: "편집 중: {path}",
    },
    Message {
        id: "state.msg.editing_path_unsaved",
        source: "Editing {path} · unsaved",
        ko: "편집 중: {path} · 저장 안 됨",
    },
    Message {
        id: "state.msg.empty_file_path",
        source: "Empty file path",
        ko: "파일 경로가 비어 있습니다",
    },
    Message {
        id: "state.msg.emulating_name",
        source: "Emulating {name}",
        ko: "{name} 에뮬레이션 중",
    },
    Message {
        id: "state.msg.enabled",
        source: "Enabled",
        ko: "켜짐",
    },
    Message {
        id: "state.msg.enter_a_colour_scheme_file_path",
        source: "Enter a colour-scheme file path",
        ko: "색상 구성 파일 경로를 입력하세요",
    },
    Message {
        id: "state.msg.enter_a_commit_message",
        source: "Enter a commit message",
        ko: "커밋 메시지를 입력하세요",
    },
    Message {
        id: "state.msg.enter_a_host_name_or_address",
        source: "Enter a host name or address",
        ko: "호스트 이름이나 주소를 입력하세요",
    },
    Message {
        id: "state.msg.enter_an_http_or_https_url",
        source: "enter an http:// or https:// URL",
        ko: "http:// 또는 https:// URL을 입력하세요",
    },
    Message {
        id: "state.msg.enter_edit_mode_to_undo_file_edits",
        source: "Enter edit mode to undo file edits",
        ko: "파일 편집을 되돌리려면 편집 모드에 들어가세요",
    },
    Message {
        id: "state.msg.environment_doctor_every_tool_found",
        source: "Environment doctor: every tool found",
        ko: "환경 점검: 모든 도구를 찾았습니다",
    },
    Message {
        id: "state.msg.environment_doctor_n_not_found",
        source: "Environment doctor: {n} not found",
        ko: "환경 점검: {n}개를 찾지 못했습니다",
    },
    Message {
        id: "state.msg.environment_line_line_expected_key_value",
        source: "Environment line {line}: expected KEY=VALUE",
        ko: "환경 {line}번 줄: KEY=VALUE 형식이어야 합니다",
    },
    Message {
        id: "state.msg.environment_line_line_invalid_variable_name_key",
        source: "Environment line {line}: invalid variable name '{key}'",
        ko: "환경 {line}번 줄: 잘못된 변수 이름 '{key}'",
    },
    Message {
        id: "state.msg.environment_line_line_value_contains_nul",
        source: "Environment line {line}: value contains NUL",
        ko: "환경 {line}번 줄: 값에 NUL 문자가 있습니다",
    },
    Message {
        id: "state.msg.error",
        source: " · {error}",
        ko: " · {error}",
    },
    Message {
        id: "state.msg.error_arg0",
        source: "Error: {arg0}",
        ko: "오류: {arg0}",
    },
    Message {
        id: "state.msg.error_n_more",
        source: " · {error} (+{n} more)",
        ko: " · {error} (+{n}개 더)",
    },
    Message {
        id: "state.msg.evaluate_needs_a_stopped_program_debug_eval_expression",
        source: "Evaluate needs a stopped program: /debug eval <expression>",
        ko: "평가하려면 프로그램이 중지 상태여야 합니다: /debug eval <expression>",
    },
    Message {
        id: "state.msg.exception_filters_filters_debug_exception_filter_off",
        source: "Exception filters: {filters} · /debug exception <filter>|off",
        ko: "예외 필터: {filters} · /debug exception <filter>|off",
    },
    Message {
        id: "state.msg.export_failed_err",
        source: "Export failed: {err}",
        ko: "내보내기 실패: {err}",
    },
    Message {
        id: "state.msg.exported_n_sessions",
        source: "Exported {n} sessions",
        ko: "세션 {n}개 내보냄",
    },
    Message {
        id: "state.msg.exported_shown",
        source: "Exported {shown}",
        ko: "{shown} 내보냄",
    },
    Message {
        id: "state.msg.exported_usage_to_shown",
        source: "Exported usage to {shown}",
        ko: "사용량을 {shown, josa, 으로, 로} 내보냄",
    },
    Message {
        id: "state.msg.failed_workspaces_could_not_be_removed",
        source: "{failed} workspaces could not be removed",
        ko: "워크스페이스 {failed}개를 제거하지 못했습니다",
    },
    Message {
        id: "state.msg.file",
        source: "file",
        ko: "파일",
    },
    Message {
        id: "state.msg.file_is_not_readable_err",
        source: "File is not readable: {err}",
        ko: "파일을 읽을 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.file_not_found_path",
        source: "File not found: {path}",
        ko: "파일을 찾을 수 없습니다: {path}",
    },
    Message {
        id: "state.msg.file_operation_failed",
        source: "File operation failed",
        ko: "파일 작업 실패",
    },
    Message {
        id: "state.msg.file_reader_unavailable",
        source: "File reader unavailable",
        ko: "파일 판독기를 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.file_restore_cancelled",
        source: "File restore cancelled",
        ko: "파일 복원 취소됨",
    },
    Message {
        id: "state.msg.filter_cleared",
        source: "Filter cleared",
        ko: "필터 지움",
    },
    Message {
        id: "state.msg.filter_files_enter_to_apply_esc_to_clear",
        source: "Filter files · Enter to apply, Esc to clear",
        ko: "파일 필터 · Enter 적용, Esc 지우기",
    },
    Message {
        id: "state.msg.find_arg0",
        source: "Find · {arg0}",
        ko: "찾기 · {arg0}",
    },
    Message {
        id: "state.msg.find_count_match_es",
        source: "Find: {count} match(es)",
        ko: "찾기: {count}개 일치",
    },
    Message {
        id: "state.msg.find_enter_next_shift_enter_previous_esc_closes",
        source: "Find · Enter next · Shift+Enter previous · Esc closes",
        ko: "찾기 · Enter 다음 · Shift+Enter 이전 · Esc 닫기",
    },
    Message {
        id: "state.msg.find_error",
        source: "Find · {error}",
        ko: "찾기 · {error}",
    },
    Message {
        id: "state.msg.find_in_page_type_a_query_and_press_enter",
        source: "Find in page: type a query and press Enter",
        ko: "페이지에서 찾기: 검색어를 입력하고 Enter를 누르세요",
    },
    Message {
        id: "state.msg.find_no_match_for_query",
        source: "Find · no match for {query}",
        ko: "찾기 · '{query}' 일치 항목 없음",
    },
    Message {
        id: "state.msg.find_position",
        source: "Find · {position}",
        ko: "찾기 · {position}",
    },
    Message {
        id: "state.msg.find_query",
        source: "Find: {query}",
        ko: "찾기: {query}",
    },
    Message {
        id: "state.msg.find_wrapped_around_position",
        source: "Find · wrapped around · {position}",
        ko: "찾기 · 처음부터 다시 감쌌음 · {position}",
    },
    Message {
        id: "state.msg.folder",
        source: "folder",
        ko: "폴더",
    },
    Message {
        id: "state.msg.folder_missing_path",
        source: "Folder missing: {path}",
        ko: "폴더 없음: {path}",
    },
    Message {
        id: "state.msg.force_pushed_with_lease",
        source: "Force-pushed with lease",
        ko: "--force-with-lease로 강제 푸시했습니다",
    },
    Message {
        id: "state.msg.forked_session_title",
        source: "Forked session: {title}",
        ko: "포크한 세션: {title}",
    },
    Message {
        id: "state.msg.format_discarded_buffer_changed",
        source: "Format discarded · buffer changed",
        ko: "포맷 결과 버림 · 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.format_discarded_editor_closed",
        source: "Format discarded · editor closed",
        ko: "포맷 결과 버림 · 편집기가 닫혔습니다",
    },
    Message {
        id: "state.msg.format_failed_err",
        source: "Format failed: {err}",
        ko: "포맷 실패: {err}",
    },
    Message {
        id: "state.msg.format_failed_save_aborted_err",
        source: "Format failed; save aborted: {err}",
        ko: "포맷 실패, 저장 중단됨: {err}",
    },
    Message {
        id: "state.msg.formatting",
        source: "Formatting…",
        ko: "포맷 중…",
    },
    Message {
        id: "state.msg.from_does_not_exist",
        source: "{from} does not exist",
        ko: "{from, josa, 이, 가} 없습니다",
    },
    Message {
        id: "state.msg.function_breakpoint_name_removed",
        source: "Function breakpoint {name} removed",
        ko: "함수 중단점 {name} 제거됨",
    },
    Message {
        id: "state.msg.function_breakpoint_on_name",
        source: "Function breakpoint on {name}",
        ko: "{name}에 함수 중단점 설정됨",
    },
    Message {
        id: "state.msg.generated_output_cannot_be_edited",
        source: "Generated output cannot be edited",
        ko: "생성된 출력은 편집할 수 없습니다",
    },
    Message {
        id: "state.msg.git_diff_failed_err",
        source: "Git diff failed: {err}",
        ko: "Git diff 실패: {err}",
    },
    Message {
        id: "state.msg.git_show_failed_err",
        source: "Git show failed: {err}",
        ko: "git show 실패: {err}",
    },
    Message {
        id: "state.msg.go_to_line_text_is_not_a_line_number",
        source: "Go to line: `{text}` is not a line number",
        ko: "줄로 이동: `{text}` 값은 줄 번호가 아닙니다",
    },
    Message {
        id: "state.msg.go_to_line_type_a_number_enter_jumps",
        source: "Go to line · type a number, Enter jumps",
        ko: "줄로 이동 · 번호를 입력하고 Enter",
    },
    Message {
        id: "state.msg.go_to_symbol_count_symbols_type_to_filter_enter_jumps",
        source: "Go to symbol · {count} symbols · type to filter · Enter jumps",
        ko: "기호로 이동 · 기호 {count}개 · 입력해서 필터 · Enter로 이동",
    },
    Message {
        id: "state.msg.goal_cleared",
        source: "Goal cleared",
        ko: "목표를 해제했습니다",
    },
    Message {
        id: "state.msg.goal_current",
        source: "Goal: {goal}",
        ko: "목표: {goal}",
    },
    Message {
        id: "state.msg.goal_none",
        source: "No goal set. Use /goal <objective>.",
        ko: "설정된 목표가 없습니다. /goal <목표> 로 설정합니다.",
    },
    Message {
        id: "state.msg.goal_set",
        source: "Goal set: {goal}",
        ko: "목표 설정: {goal}",
    },
    Message {
        id: "state.msg.hiding_dotfiles",
        source: "Hiding dotfiles",
        ko: "숨김 파일 감춤",
    },
    Message {
        id: "state.msg.hiding_git_ignored_files",
        source: "Hiding git-ignored files",
        ko: "git 무시 파일 감춤",
    },
    Message {
        id: "state.msg.hover",
        source: "Hover…",
        ko: "호버…",
    },
    Message {
        id: "state.msg.ignored_stale_approval_id",
        source: "Ignored stale approval #{id}",
        ko: "오래된 승인 #{id} 무시됨",
    },
    Message {
        id: "state.msg.image_copied",
        source: "Image copied",
        ko: "이미지를 복사했습니다",
    },
    Message {
        id: "state.msg.image_copy_failed",
        source: "Could not copy the image",
        ko: "이미지를 복사하지 못했습니다",
    },
    Message {
        id: "state.msg.image_not_attached_reason",
        source: "Image not attached: {reason}",
        ko: "이미지를 첨부하지 못했습니다: {reason}",
    },
    Message {
        id: "state.msg.image_storage_is_full",
        source: "image storage is full",
        ko: "이미지 저장소가 가득 찼습니다",
    },
    Message {
        id: "state.msg.imported_n_keybindings_from_path",
        source: "Imported {n} keybindings from {path}",
        ko: "{path}에서 단축키 {n}개를 가져왔습니다",
    },
    Message {
        id: "state.msg.imported_theme_arg0",
        source: "Imported theme: {arg0}",
        ko: "테마 가져옴: {arg0}",
    },
    Message {
        id: "state.msg.inbox_cleared",
        source: "Inbox cleared",
        ko: "받은편지함 비움",
    },
    Message {
        id: "state.msg.inbox_entry_cleared",
        source: "Inbox entry cleared",
        ko: "받은편지함 항목 지움",
    },
    Message {
        id: "state.msg.inbox_filter_arg0",
        source: "Inbox filter: {arg0}",
        ko: "받은편지함 필터: {arg0}",
    },
    Message {
        id: "state.msg.inbox_marked_read",
        source: "Inbox marked read",
        ko: "받은편지함 읽음 표시됨",
    },
    Message {
        id: "state.msg.indexing_failed",
        source: "Indexing failed",
        ko: "색인 실패",
    },
    Message {
        id: "state.msg.inserted_label",
        source: "Inserted {label}",
        ko: "{label} 삽입됨",
    },
    Message {
        id: "state.msg.inspector_width_px_px",
        source: "Inspector width: {px}px",
        ko: "인스펙터 너비: {px}px",
    },
    Message {
        id: "state.msg.invalid_name_name",
        source: "Invalid name: {name}",
        ko: "잘못된 이름: {name}",
    },
    Message {
        id: "state.msg.invalid_snapshot_hash",
        source: "invalid snapshot hash",
        ko: "잘못된 스냅샷 해시",
    },
    Message {
        id: "state.msg.invalid_theme_file_stem_err",
        source: "Invalid theme file {stem}: {err}",
        ko: "잘못된 테마 파일 {stem}: {err}",
    },
    Message {
        id: "state.msg.jumped_to_arg0_line_arg1",
        source: "Jumped to {arg0} · line {arg1}",
        ko: "{arg0, josa, 으로, 로} 이동 · {arg1}번째 줄",
    },
    Message {
        id: "state.msg.kept_editing",
        source: "Kept editing",
        ko: "편집 계속함",
    },
    Message {
        id: "state.msg.keybindings_import_path_missing",
        source: "Enter the path of a keybindings.json file to import.",
        ko: "가져올 keybindings.json 파일 경로를 입력하세요.",
    },
    Message {
        id: "state.msg.kind_set_on_line_arg0",
        source: "{kind} set on line {arg0}",
        ko: "{arg0}번 줄에 {kind} 설정됨",
    },
    Message {
        id: "state.msg.label",
        source: "{label}…",
        ko: "{label}…",
    },
    Message {
        id: "state.msg.label_error_err",
        source: "{label} error: {err}",
        ko: "{label} 오류: {err}",
    },
    Message {
        id: "state.msg.label_failed_why",
        source: "{label} failed: {why}",
        ko: "{label} 실패: {why}",
    },
    Message {
        id: "state.msg.label_nothing_changed",
        source: "{label}: nothing changed",
        ko: "{label}: 바뀐 내용 없음",
    },
    Message {
        id: "state.msg.label_nothing_to_change",
        source: "{label}: nothing to change",
        ko: "{label}: 바꿀 내용 없음",
    },
    Message {
        id: "state.msg.language_server_error_err",
        source: "Language server error: {err}",
        ko: "언어 서버 오류: {err}",
    },
    Message {
        id: "state.msg.language_server_indexing",
        source: "Language server: indexing…",
        ko: "언어 서버: 색인 중…",
    },
    Message {
        id: "state.msg.language_server_is_busy_try_again",
        source: "Language server is busy · try again",
        ko: "언어 서버가 사용 중입니다 · 다시 시도하세요",
    },
    Message {
        id: "state.msg.language_server_name_failed_to_restart_message",
        source: "Language server {name} failed to restart: {message}",
        ko: "언어 서버 {name} 재시작 실패: {message}",
    },
    Message {
        id: "state.msg.language_server_name_failed_to_restart_message_retrying_cb8011b",
        source: "Language server {name} failed to restart ({message}) · retrying in {arg0}s",
        ko: "언어 서버 {name} 재시작 실패 ({message}) · {arg0}초 후 재시도",
    },
    Message {
        id: "state.msg.language_server_name_stopped_reason_gave_up_after_repeat_c7775cb",
        source: "Language server {name} stopped ({reason}) · gave up after repeated crashes",
        ko: "언어 서버 {name} 중지됨 ({reason}) · 반복 충돌 후 포기함",
    },
    Message {
        id: "state.msg.language_server_name_stopped_reason_restarting_in_arg0_s",
        source: "Language server {name} stopped ({reason}) · restarting in {arg0}s",
        ko: "언어 서버 {name} 중지됨 ({reason}) · {arg0}초 후 재시작",
    },
    Message {
        id: "state.msg.language_server_ready",
        source: "Language server: ready",
        ko: "언어 서버: 준비 완료",
    },
    Message {
        id: "state.msg.language_server_ready_name",
        source: "Language server ready: {name}",
        ko: "언어 서버 준비 완료: {name}",
    },
    Message {
        id: "state.msg.language_server_restarted_name",
        source: "Language server restarted: {name}",
        ko: "언어 서버를 다시 시작했습니다: {name}",
    },
    Message {
        id: "state.msg.language_server_stopped_reason_gave_up_after_repeated_cr_5d3a361",
        source: "Language server stopped ({reason}) · gave up after repeated crashes · /lsp restart",
        ko: "언어 서버 중지됨 ({reason}) · 반복 충돌 후 포기함 · /lsp restart",
    },
    Message {
        id: "state.msg.language_server_stopped_reason_restarting_in_secs_s",
        source: "Language server stopped ({reason}) · restarting in {secs}s",
        ko: "언어 서버 중지됨 ({reason}) · {secs}초 후 재시작",
    },
    Message {
        id: "state.msg.language_servers_names",
        source: "Language servers: {names}",
        ko: "언어 서버: {names}",
    },
    Message {
        id: "state.msg.last_command_produced_no_output",
        source: "Last command produced no output",
        ko: "마지막 명령이 출력을 내지 않았습니다",
    },
    Message {
        id: "state.msg.launch_configurations_arg0",
        source: "Launch configurations: {arg0}",
        ko: "실행 구성: {arg0}",
    },
    Message {
        id: "state.msg.leaves_the_workspace",
        source: "`..` leaves the workspace",
        ko: "`..` 경로는 워크스페이스를 벗어납니다",
    },
    Message {
        id: "state.msg.left_edit_mode_with_unsaved_changes_editor_kept",
        source: "Left edit mode with unsaved changes (editor kept)",
        ko: "저장되지 않은 변경을 둔 채 편집 모드 나감 (편집기 유지)",
    },
    Message {
        id: "state.msg.line_line_of_total",
        source: "Line {line} of {total}",
        ko: "{total}줄 중 {line}줄",
    },
    Message {
        id: "state.msg.loading_url",
        source: "Loading {url}",
        ko: "{url} 로드 중",
    },
    Message {
        id: "state.msg.looking_for_code_actions",
        source: "Looking for code actions…",
        ko: "코드 작업 찾는 중…",
    },
    Message {
        id: "state.msg.looking_up_definition",
        source: "Looking up definition…",
        ko: "정의 찾는 중…",
    },
    Message {
        id: "state.msg.looking_up_what",
        source: "Looking up {what}…",
        ko: "{what} 찾는 중…",
    },
    Message {
        id: "state.msg.lookup_discarded_the_buffer_changed_meanwhile",
        source: "Lookup discarded · the buffer changed meanwhile",
        ko: "조회 버림 · 그 사이 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.lsp_already_formatted",
        source: "LSP already formatted",
        ko: "LSP 이미 포맷됨",
    },
    Message {
        id: "state.msg.lsp_connected_command",
        source: "LSP connected · {command}",
        ko: "LSP 연결됨 · {command}",
    },
    Message {
        id: "state.msg.lsp_format_discarded_buffer_changed",
        source: "LSP format discarded · buffer changed",
        ko: "LSP 포맷 결과 버림 · 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.lsp_format_failed_err",
        source: "LSP format failed: {err}",
        ko: "LSP 포맷 실패: {err}",
    },
    Message {
        id: "state.msg.lsp_formatted",
        source: "LSP formatted",
        ko: "LSP 포맷 완료",
    },
    Message {
        id: "state.msg.lsp_not_started",
        source: "LSP not started",
        ko: "LSP 시작 안 됨",
    },
    Message {
        id: "state.msg.lsp_start_failed_command_was_not_found_on_path",
        source: "LSP start failed: `{command}` was not found on PATH",
        ko: "LSP 시작 실패: PATH에서 `{command}` 명령을 찾을 수 없습니다",
    },
    Message {
        id: "state.msg.lsp_starting",
        source: "LSP starting",
        ko: "LSP 시작 중",
    },
    Message {
        id: "state.msg.lsp_stopped",
        source: "LSP stopped",
        ko: "LSP 중지됨",
    },
    Message {
        id: "state.msg.lumen_current_is_up_to_date",
        source: "Lumen {current} is up to date",
        ko: "Lumen {current, josa, 이, 가} 최신입니다",
    },
    Message {
        id: "state.msg.markdown_preview",
        source: "Markdown preview",
        ko: "마크다운 미리보기",
    },
    Message {
        id: "state.msg.markdown_split_preview",
        source: "Markdown split preview",
        ko: "마크다운 분할 미리보기",
    },
    Message {
        id: "state.msg.mcp_server_name_disabled",
        source: "MCP server {name} disabled",
        ko: "MCP 서버 {name} 꺼짐",
    },
    Message {
        id: "state.msg.mcp_server_name_enabled",
        source: "MCP server {name} enabled",
        ko: "MCP 서버 {name} 켜짐",
    },
    Message {
        id: "state.msg.mcp_server_name_removed",
        source: "MCP server {name} removed",
        ko: "MCP 서버 {name} 제거됨",
    },
    Message {
        id: "state.msg.mcp_server_name_saved_it_starts_when_a_tool_needs_it",
        source: "MCP server {name} saved · it starts when a tool needs it",
        ko: "MCP 서버 {name} 저장됨 · 도구가 필요할 때 시작합니다",
    },
    Message {
        id: "state.msg.menu_bar_hidden_command_palette_cmd_ctrl_k_still_available",
        source: "Menu bar hidden · command palette Cmd/Ctrl+K still available",
        ko: "메뉴 막대 숨김 · 명령 팔레트 Cmd/Ctrl+K는 계속 사용할 수 있습니다",
    },
    Message {
        id: "state.msg.menu_bar_native",
        source: "Menu bar: system menu bar",
        ko: "메뉴 막대: 시스템 메뉴 막대",
    },
    Message {
        id: "state.msg.menu_bar_shown",
        source: "Menu bar shown",
        ko: "메뉴 막대 표시",
    },
    Message {
        id: "state.msg.merge_failed_err",
        source: "Merge failed: {err}",
        ko: "병합 실패: {err}",
    },
    Message {
        id: "state.msg.message_arg0_of_arg1",
        source: "Message {arg0} of {arg1}",
        ko: "메시지 {arg0}/{arg1}",
    },
    Message {
        id: "state.msg.message_queued_sends_when_this_turn_ends",
        source: "Message queued · sends when this turn ends",
        ko: "메시지가 대기열에 추가됨 · 이 턴이 끝나면 전송합니다",
    },
    Message {
        id: "state.msg.motion_arg0",
        source: "Motion: {arg0}",
        ko: "모션: {arg0}",
    },
    Message {
        id: "state.msg.moved_count_items_to_dest",
        source: "Moved {count} items to {dest}",
        ko: "항목 {count}개를 {dest, josa, 으로, 로} 옮김",
    },
    Message {
        id: "state.msg.moved_count_items_to_the_trash_undo_with_hint",
        source: "Moved {count} items to the Trash · undo with {hint}",
        ko: "항목 {count}개를 휴지통으로 옮김 · {hint, josa, 으로, 로} 되돌리기",
    },
    Message {
        id: "state.msg.moved_from_to_to",
        source: "Moved {from} to {to}",
        ko: "{from, josa, 을, 를} {to, josa, 으로, 로} 옮김",
    },
    Message {
        id: "state.msg.moved_path_to_dest",
        source: "Moved {path} to {dest}",
        ko: "{path, josa, 을, 를} {dest, josa, 으로, 로} 옮김",
    },
    Message {
        id: "state.msg.moved_path_to_the_trash_undo_with_hint",
        source: "Moved {path} to the Trash · undo with {hint}",
        ko: "{path, josa, 을, 를} 휴지통으로 옮김 · {hint, josa, 으로, 로} 되돌리기",
    },
    Message {
        id: "state.msg.moved_target_to_the_trash_undelete_brings_it_back",
        source: "Moved {target} to the Trash · /undelete brings it back",
        ko: "{target, josa, 을, 를} 휴지통으로 옮김 · /undelete로 되돌릴 수 있습니다",
    },
    Message {
        id: "state.msg.moving_files",
        source: "moving files",
        ko: "파일 옮기는 중",
    },
    Message {
        id: "state.msg.moving_from_to_to",
        source: "moving {from} to {to}",
        ko: "{from, josa, 을, 를} {to, josa, 으로, 로} 옮기는 중",
    },
    Message {
        id: "state.msg.n_file",
        source: "{n} file",
        ko: "파일 {n}개",
    },
    Message {
        id: "state.msg.n_files",
        source: "{n} files",
        ko: "파일 {n}개",
    },
    Message {
        id: "state.msg.n_match",
        source: "{n} match",
        ko: "{n}개 일치",
    },
    Message {
        id: "state.msg.n_matches",
        source: "{n} matches",
        ko: "{n}개 일치",
    },
    Message {
        id: "state.msg.name_arguments_arg0",
        source: "{name} arguments: {arg0}",
        ko: "{name} 인자: {arg0}",
    },
    Message {
        id: "state.msg.name_default_prompt_arg0",
        source: "{name} default prompt: {arg0}",
        ko: "{name} 기본 프롬프트: {arg0}",
    },
    Message {
        id: "state.msg.name_environment_saved",
        source: "{name} environment saved",
        ko: "{name} 환경을 저장했습니다",
    },
    Message {
        id: "state.msg.name_model_saved",
        source: "{name} model saved",
        ko: "{name} 모델을 저장했습니다",
    },
    Message {
        id: "state.msg.navigated_to_url",
        source: "Navigated to {url}",
        ko: "{url, josa, 으로, 로} 이동했습니다",
    },
    Message {
        id: "state.msg.new_file_enter_to_create_esc_to_cancel",
        source: "New file · Enter to create, Esc to cancel",
        ko: "새 파일 · Enter로 만들기, Esc 취소",
    },
    Message {
        id: "state.msg.new_folder_enter_to_create_esc_to_cancel",
        source: "New folder · Enter to create, Esc to cancel",
        ko: "새 폴더 · Enter로 만들기, Esc 취소",
    },
    Message {
        id: "state.msg.no_active_project_projects_open_name",
        source: "No active project · /projects open <name>",
        ko: "활성 프로젝트 없음 · /projects open <name>",
    },
    Message {
        id: "state.msg.no_annotation_id_in_this_workspace",
        source: "No annotation {id} in this workspace",
        ko: "이 워크스페이스에 주석 {id, josa, 이, 가} 없습니다",
    },
    Message {
        id: "state.msg.no_arg0_found",
        source: "No {arg0} found",
        ko: "{arg0, josa, 을, 를} 찾지 못했습니다",
    },
    Message {
        id: "state.msg.no_artifact_preview",
        source: "No artifact preview",
        ko: "아티팩트 미리보기 없음",
    },
    Message {
        id: "state.msg.no_checkpoint_for_that_turn",
        source: "No checkpoint for that turn",
        ko: "그 턴의 체크포인트가 없습니다",
    },
    Message {
        id: "state.msg.no_checkpoints_for_this_session",
        source: "No checkpoints for this session",
        ko: "이 세션의 체크포인트가 없습니다",
    },
    Message {
        id: "state.msg.no_closed_tab_to_reopen",
        source: "No closed tab to reopen",
        ko: "다시 열 닫힌 탭 없음",
    },
    Message {
        id: "state.msg.no_code_actions_here",
        source: "No code actions here",
        ko: "여기에 코드 작업 없음",
    },
    Message {
        id: "state.msg.no_debug_adapter_knows_arg0_debug_adapter_program_or_a_l_5f15bfc",
        source: "No debug adapter knows `{arg0}`: /debug <adapter> <program> or a launch.json",
        ko: "`{arg0}` 명령을 아는 디버그 어댑터 없음: /debug <adapter> <program> 또는 launch.json",
    },
    Message {
        id: "state.msg.no_debug_session_run_starts_one_watch_expr_adds_a_watch",
        source: "No debug session: /run starts one, /watch <expr> adds a watch",
        ko: "디버그 세션 없음: /run으로 시작하고 /watch <expr>로 감시 추가",
    },
    Message {
        id: "state.msg.no_debug_session_start_one_with_debug_run_or_debug_adapt_9cad5e9",
        source: "No debug session. Start one with /debug run or /debug <adapter> <program>",
        ko: "디버그 세션 없음. /debug run 또는 /debug <adapter> <program>으로 시작하세요",
    },
    Message {
        id: "state.msg.no_debug_session_to_restart",
        source: "No debug session to restart",
        ko: "다시 시작할 디버그 세션 없음",
    },
    Message {
        id: "state.msg.no_diagnostics",
        source: "No diagnostics",
        ko: "진단 항목 없음",
    },
    Message {
        id: "state.msg.no_exception_filters_yet_start_a_session_then_debug_exce_b6c0b29",
        source: "No exception filters yet: start a session, then /debug exception <filter>",
        ko: "예외 필터가 아직 없습니다: 세션을 시작한 뒤 /debug exception <filter>를 실행하세요",
    },
    Message {
        id: "state.msg.no_file_changes_before_that_turn",
        source: "No file changes before that turn",
        ko: "그 턴 이전의 파일 변경이 없습니다",
    },
    Message {
        id: "state.msg.no_file_changes_in_the_rewound_turns",
        source: "No file changes in the rewound turns",
        ko: "되감은 턴에 파일 변경이 없습니다",
    },
    Message {
        id: "state.msg.no_file_name",
        source: "no file name",
        ko: "파일 이름이 없습니다",
    },
    Message {
        id: "state.msg.no_file_restore_is_waiting_for_confirmation",
        source: "No file restore is waiting for confirmation",
        ko: "확인 대기 중인 파일 복원이 없습니다",
    },
    Message {
        id: "state.msg.no_finished_command_output_yet",
        source: "No finished command output yet",
        ko: "아직 끝난 명령 출력이 없습니다",
    },
    Message {
        id: "state.msg.no_formatter_configured_for_arg0",
        source: "No formatter configured for {arg0}",
        ko: "{arg0}에 구성된 포매터가 없습니다",
    },
    Message {
        id: "state.msg.no_free_ssh_port",
        source: "No free local port for the SSH forward",
        ko: "SSH 포워딩에 사용할 수 있는 로컬 포트가 없습니다",
    },
    Message {
        id: "state.msg.no_hover_information_here",
        source: "No hover information here",
        ko: "여기에 호버 정보 없음",
    },
    Message {
        id: "state.msg.no_language_server_is_running",
        source: "No language server is running",
        ko: "실행 중인 언어 서버가 없습니다",
    },
    Message {
        id: "state.msg.no_language_server_is_running_for_what",
        source: "No language server is running for {what}",
        ko: "{what}에 실행 중인 언어 서버가 없습니다",
    },
    Message {
        id: "state.msg.no_launch_configuration_named_name_arg0",
        source: "No launch configuration named `{name}` ({arg0})",
        ko: "`{name}` 실행 구성이 없습니다 ({arg0})",
    },
    Message {
        id: "state.msg.no_launch_configurations_add_lumen_launch_json_or_vscode_2e26b08",
        source: "No launch configurations: add .lumen/launch.json (or .vscode/launch.json)",
        ko: "실행 구성 없음: .lumen/launch.json 추가 (.vscode/launch.json 가능)",
    },
    Message {
        id: "state.msg.no_line_comment_syntax_for_language_files",
        source: "No line comment syntax for {language} files",
        ko: "{language} 파일에는 줄 주석 구문이 없습니다",
    },
    Message {
        id: "state.msg.no_matches_for_arg0",
        source: "No matches for '{arg0}'",
        ko: "'{arg0}' 일치 항목 없음",
    },
    Message {
        id: "state.msg.no_matches_for_q",
        source: "No matches for '{q}'",
        ko: "'{q}' 일치 항목 없음",
    },
    Message {
        id: "state.msg.no_matches_replaced",
        source: "No matches replaced",
        ko: "바뀐 일치 항목 없음",
    },
    Message {
        id: "state.msg.no_matches_to_replace",
        source: "No matches to replace",
        ko: "바꿀 일치 항목 없음",
    },
    Message {
        id: "state.msg.no_mcp_server_named_name",
        source: "No MCP server named {name}",
        ko: "{name} MCP 서버가 없습니다",
    },
    Message {
        id: "state.msg.no_model_selected_for_agent",
        source: "No model selected for agent",
        ko: "에이전트에 선택된 모델이 없습니다",
    },
    Message {
        id: "state.msg.no_more_matches_for_needle",
        source: "No more matches for {needle}",
        ko: "'{needle}' 일치 항목 없음",
    },
    Message {
        id: "state.msg.no_open_file",
        source: "No open file",
        ko: "열린 파일 없음",
    },
    Message {
        id: "state.msg.no_open_file_to_edit",
        source: "No open file to edit",
        ko: "편집할 열린 파일 없음",
    },
    Message {
        id: "state.msg.no_open_file_to_split",
        source: "No open file to split",
        ko: "분할할 열린 파일 없음",
    },
    Message {
        id: "state.msg.no_remote_connected",
        source: "No remote host is connected",
        ko: "연결된 원격 호스트가 없습니다",
    },
    Message {
        id: "state.msg.no_reply",
        source: "no reply",
        ko: "응답 없음",
    },
    Message {
        id: "state.msg.no_such_folder",
        source: "no such folder",
        ko: "그런 폴더가 없습니다",
    },
    Message {
        id: "state.msg.no_symbols_in_this_file",
        source: "No symbols in this file",
        ko: "이 파일에 기호 없음",
    },
    Message {
        id: "state.msg.no_terminal_is_open",
        source: "No terminal is open",
        ko: "열린 터미널이 없습니다",
    },
    Message {
        id: "state.msg.no_terminal_is_running",
        source: "No terminal is running",
        ko: "실행 중인 터미널이 없습니다",
    },
    Message {
        id: "state.msg.no_terminal_to_type_into",
        source: "No terminal to type into",
        ko: "입력할 터미널이 없습니다",
    },
    Message {
        id: "state.msg.no_tool_install_one_for_image_paste_or_attach_an_image_file",
        source: "{NO_TOOL}. Install one for image paste or attach an image file.",
        ko: "{NO_TOOL}. 이미지를 붙여넣으려면 설치하거나 이미지 파일을 첨부하세요.",
    },
    Message {
        id: "state.msg.no_trash_for_shown_run_the_same_rm_again_to_delete_it_pe_292e096",
        source: "No Trash for {shown} · run the same /rm again to delete it permanently",
        ko: "{shown}에 휴지통 없음 · 영구 삭제하려면 같은 /rm을 다시 실행하세요",
    },
    Message {
        id: "state.msg.no_unsent_review_notes",
        source: "No unsent review notes",
        ko: "보내지 않은 리뷰 노트 없음",
    },
    Message {
        id: "state.msg.no_what_found",
        source: "No {what} found",
        ko: "{what, josa, 을, 를} 찾지 못했습니다",
    },
    Message {
        id: "state.msg.no_workspace",
        source: "no workspace",
        ko: "워크스페이스가 없습니다",
    },
    Message {
        id: "state.msg.no_workspace_was_trusted",
        source: "No workspace was trusted",
        ko: "신뢰한 워크스페이스가 없습니다",
    },
    Message {
        id: "state.msg.node_too_narrow_to_split_horizontally",
        source: "Node too narrow to split horizontally",
        ko: "너무 좁아 가로로 분할할 수 없습니다",
    },
    Message {
        id: "state.msg.node_too_short_to_split_vertically",
        source: "Node too short to split vertically",
        ko: "너무 짧아 세로로 분할할 수 없습니다",
    },
    Message {
        id: "state.msg.none_found_on_path",
        source: "none found on PATH",
        ko: "PATH에서 찾은 것 없음",
    },
    Message {
        id: "state.msg.not_a_directory_arg0",
        source: "Not a directory: {arg0}",
        ko: "디렉터리가 아닙니다: {arg0}",
    },
    Message {
        id: "state.msg.not_a_file_path",
        source: "Not a file: {path}",
        ko: "파일이 아닙니다: {path}",
    },
    Message {
        id: "state.msg.not_a_regular_file",
        source: "Not a regular file",
        ko: "일반 파일이 아닙니다",
    },
    Message {
        id: "state.msg.not_a_valid_branch_name",
        source: "Not a valid branch name",
        ko: "올바른 브랜치 이름이 아닙니다",
    },
    Message {
        id: "state.msg.not_a_valid_branch_prefix",
        source: "Not a valid branch prefix",
        ko: "올바른 브랜치 접두사가 아닙니다",
    },
    Message {
        id: "state.msg.not_a_valid_branch_template",
        source: "Not a valid branch template",
        ko: "올바른 브랜치 템플릿이 아닙니다",
    },
    Message {
        id: "state.msg.not_available_in_terminal",
        source: "Not available in terminal",
        ko: "터미널에서는 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.not_found_on_disk_arg0",
        source: "Not found on disk: {arg0}",
        ko: "디스크에서 찾을 수 없습니다: {arg0}",
    },
    Message {
        id: "state.msg.not_opening_a_file_link_to_another_host",
        source: "Not opening a file link to another host",
        ko: "다른 호스트의 파일 링크는 열지 않습니다",
    },
    Message {
        id: "state.msg.not_opening_scheme_links_from_a_terminal",
        source: "Not opening {scheme}: links from a terminal",
        ko: "{scheme} 열지 않음: 터미널 링크입니다",
    },
    Message {
        id: "state.msg.not_opening_scheme_links_from_chat_open_web_pages_and_wo_94a38b0",
        source: "Not opening {scheme}: links from chat open web pages and workspace files",
        ko: "{scheme} 열지 않음: 채팅 링크는 웹 페이지와 워크스페이스 파일을 엽니다",
    },
    Message {
        id: "state.msg.note_not_found_clean",
        source: "Note not found: {clean}",
        ko: "노트를 찾을 수 없습니다: {clean}",
    },
    Message {
        id: "state.msg.notes_preview_split_off",
        source: "Notes preview split off",
        ko: "노트 미리보기 분할 꺼짐",
    },
    Message {
        id: "state.msg.notes_preview_split_on",
        source: "Notes preview split on",
        ko: "노트 미리보기 분할 켜짐",
    },
    Message {
        id: "state.msg.nothing_is_watched_as_tail",
        source: "Nothing is watched as `{tail}`",
        ko: "`{tail}` 패턴으로 감시 중인 항목 없음",
    },
    Message {
        id: "state.msg.nothing_restored",
        source: "Nothing restored",
        ko: "복원된 항목 없음",
    },
    Message {
        id: "state.msg.nothing_selected",
        source: "Nothing selected",
        ko: "선택된 항목 없음",
    },
    Message {
        id: "state.msg.nothing_selected_to_cut",
        source: "Nothing selected to cut",
        ko: "잘라낼 선택 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_cancel",
        source: "Nothing to cancel",
        ko: "취소할 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_format",
        source: "Nothing to format",
        ko: "포맷할 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_move",
        source: "Nothing to move",
        ko: "옮길 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_reload",
        source: "Nothing to reload",
        ko: "다시 불러올 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_rename_here",
        source: "Nothing to rename here",
        ko: "여기에 이름 바꿀 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_replace",
        source: "Nothing to replace",
        ko: "바꿀 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_restore",
        source: "Nothing to restore",
        ko: "복원할 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_retry",
        source: "Nothing to retry",
        ko: "다시 시도할 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_run_add_lumen_launch_json_or_open_a_file_or_d_915ff98",
        source: "Nothing to run: add .lumen/launch.json or open a file, or /debug <adapter> <program>",
        ko: "실행할 항목 없음: .lumen/launch.json을 추가하거나 파일을 열거나 /debug <adapter> <program>",
    },
    Message {
        id: "state.msg.nothing_to_save",
        source: "Nothing to save",
        ko: "저장할 항목 없음",
    },
    Message {
        id: "state.msg.nothing_to_select_at_the_caret",
        source: "Nothing to select at the caret",
        ko: "커서 위치에 선택할 항목 없음",
    },
    Message {
        id: "state.msg.notifications_cleared",
        source: "Notifications cleared",
        ko: "알림을 지웠습니다",
    },
    Message {
        id: "state.msg.notifications_from_lumen_look_like_this",
        source: "Notifications from Lumen look like this.",
        ko: "Lumen 알림은 이렇게 표시됩니다.",
    },
    Message {
        id: "state.msg.off",
        source: "off",
        ko: "꺼짐",
    },
    Message {
        id: "state.msg.on",
        source: "on",
        ko: "켜짐",
    },
    Message {
        id: "state.msg.only_http_and_https_urls_are_supported",
        source: "only http:// and https:// URLs are supported",
        ko: "http:// 및 https:// URL만 지원합니다",
    },
    Message {
        id: "state.msg.only_session_tabs_can_be_renamed",
        source: "Only session tabs can be renamed",
        ko: "세션 탭만 이름을 바꿀 수 있습니다",
    },
    Message {
        id: "state.msg.open_a_file_in_the_editor_first",
        source: "Open a file in the editor first",
        ko: "먼저 편집기에서 파일을 여세요",
    },
    Message {
        id: "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
        source: "Open a file in the editor to set a breakpoint",
        ko: "중단점을 설정하려면 편집기에서 파일을 여세요",
    },
    Message {
        id: "state.msg.open_a_git_repository_to_create_a_workspace",
        source: "Open a git repository to create a workspace",
        ko: "워크스페이스를 만들려면 git 저장소를 여세요",
    },
    Message {
        id: "state.msg.open_a_pull_request_first_forge_pr_view_selector_then_comment",
        source: "Open a pull request first (/forge pr-view <selector>) then comment",
        ko: "먼저 풀 리퀘스트를 여세요 (/forge pr-view <selector>). 그런 다음 댓글을 다세요",
    },
    Message {
        id: "state.msg.open_the_split_editor_to_sync_scrolling",
        source: "Open the split editor to sync scrolling",
        ko: "스크롤을 동기화하려면 분할 편집기를 여세요",
    },
    Message {
        id: "state.msg.opened_arg0",
        source: "Opened {arg0}",
        ko: "{arg0} 열었습니다",
    },
    Message {
        id: "state.msg.opened_path_in_arg0",
        source: "Opened {path} in {arg0}",
        ko: "{arg0}에서 {path} 열었습니다",
    },
    Message {
        id: "state.msg.opened_session_id",
        source: "Opened session {id}",
        ko: "세션 {id} 열었습니다",
    },
    Message {
        id: "state.msg.opened_split_pane_horizontally",
        source: "Opened split pane horizontally",
        ko: "분할 창을 가로로 열었습니다",
    },
    Message {
        id: "state.msg.opened_split_pane_vertically",
        source: "Opened split pane vertically",
        ko: "분할 창을 세로로 열었습니다",
    },
    Message {
        id: "state.msg.opened_system_browser_workspace_cdp_unavailable_reason",
        source: "Opened system browser; workspace CDP unavailable: {reason}",
        ko: "시스템 브라우저를 열었습니다; 워크스페이스 CDP를 사용할 수 없습니다: {reason}",
    },
    Message {
        id: "state.msg.opened_target",
        source: "Opened {target}",
        ko: "{target, josa, 을, 를} 열었습니다",
    },
    Message {
        id: "state.msg.opening_arg0",
        source: "Opening {arg0}…",
        ko: "{arg0} 여는 중…",
    },
    Message {
        id: "state.msg.outdent_with_in_normal_mode",
        source: "Outdent with `<<` in Normal mode",
        ko: "Normal 모드에서는 `<<`로 내어쓰기",
    },
    Message {
        id: "state.msg.outline_type_to_filter_enter_jumps",
        source: "Outline · type to filter · Enter jumps",
        ko: "개요 · 입력해서 필터 · Enter 이동",
    },
    Message {
        id: "state.msg.outside_the_workspace",
        source: "outside the workspace",
        ko: "워크스페이스 밖입니다",
    },
    Message {
        id: "state.msg.outside_the_workspace_arg0_arg1",
        source: "Outside the workspace: {arg0}:{arg1}",
        ko: "워크스페이스 밖: {arg0}:{arg1}",
    },
    Message {
        id: "state.msg.page_is_no_longer_open",
        source: "Page is no longer open",
        ko: "페이지가 더 이상 열려 있지 않습니다",
    },
    Message {
        id: "state.msg.pane_already_even",
        source: "Pane sizes are already even",
        ko: "창 크기가 이미 균등합니다",
    },
    Message {
        id: "state.msg.pane_equalized",
        source: "Pane sizes equalized",
        ko: "창 크기를 균등하게 맞췄습니다",
    },
    Message {
        id: "state.msg.pane_expanded",
        source: "Pane expanded",
        ko: "창을 확장했습니다",
    },
    Message {
        id: "state.msg.pane_no_splits",
        source: "No split panes to equalize",
        ko: "균등하게 맞출 분할 창이 없습니다",
    },
    Message {
        id: "state.msg.pane_nothing_to_expand",
        source: "Nothing to expand",
        ko: "확장할 창이 없습니다",
    },
    Message {
        id: "state.msg.pane_sizes_restored",
        source: "Pane sizes restored",
        ko: "창 크기를 복원했습니다",
    },
    Message {
        id: "state.msg.pane_too_narrow_to_split_horizontally",
        source: "Pane too narrow to split horizontally",
        ko: "창이 너무 좁아 가로로 분할할 수 없습니다",
    },
    Message {
        id: "state.msg.pane_too_short_to_split_vertically",
        source: "Pane too short to split vertically",
        ko: "창이 너무 짧아 세로로 분할할 수 없습니다",
    },
    Message {
        id: "state.msg.paste_cancelled",
        source: "Paste cancelled",
        ko: "붙여넣기 취소됨",
    },
    Message {
        id: "state.msg.pasted_image_from_clipboard",
        source: "Pasted image from clipboard",
        ko: "클립보드에서 이미지를 붙여넣었습니다",
    },
    Message {
        id: "state.msg.path_leaves_the_workspace_through_a_link_rel",
        source: "Path leaves the workspace through a link: {rel}",
        ko: "링크를 통해 워크스페이스를 벗어나는 경로입니다: {rel}",
    },
    Message {
        id: "state.msg.path_lines_l_bytes_b_action",
        source: "\"{path}\" {lines}L, {bytes}B {action}",
        ko: "\"{path}\" {lines}줄, {bytes}B {action}",
    },
    Message {
        id: "state.msg.path_lines_l_bytes_b_written",
        source: "\"{path}\" {lines}L, {bytes}B written",
        ko: "\"{path}\" {lines}줄, {bytes}B 기록됨",
    },
    Message {
        id: "state.msg.path_must_be_inside_the_workspace_path",
        source: "Path must be inside the workspace: {path}",
        ko: "경로는 워크스페이스 안에 있어야 합니다: {path}",
    },
    Message {
        id: "state.msg.paused_reason",
        source: "Paused ({reason})",
        ko: "일시정지됨 ({reason})",
    },
    Message {
        id: "state.msg.pet_disabled",
        source: "Pet disabled",
        ko: "펫 꺼짐",
    },
    Message {
        id: "state.msg.pet_enabled",
        source: "Pet enabled",
        ko: "펫 켜짐",
    },
    Message {
        id: "state.msg.pet_hidden",
        source: "Pet hidden",
        ko: "펫 숨김",
    },
    Message {
        id: "state.msg.pet_shown",
        source: "Pet shown",
        ko: "펫 표시",
    },
    Message {
        id: "state.msg.plan_off",
        source: "Plan mode off",
        ko: "계획 모드를 껐습니다",
    },
    Message {
        id: "state.msg.plan_on",
        source: "Plan mode on: Lumen proposes a plan before editing.",
        ko: "계획 모드: 편집 전에 계획을 먼저 제안합니다.",
    },
    Message {
        id: "state.msg.plugin_error_err",
        source: "Plugin error: {err}",
        ko: "플러그인 오류: {err}",
    },
    Message {
        id: "state.msg.plugin_error_no_plugin_id_run_plugins_list",
        source: "Plugin error: no plugin '{id}'; run /plugins list",
        ko: "플러그인 오류: '{id}' 플러그인이 없습니다. /plugins list를 실행하세요",
    },
    Message {
        id: "state.msg.plugin_error_unknown_plugin_subcommand_other_use_list_tr_914dd1d",
        source: "Plugin error: Unknown /plugin subcommand '{other}'. Use list|trust <id>|untrust <id>|enable <id>|disable <id>|reload",
        ko: "플러그인 오류: 알 수 없는 /plugin 하위 명령 '{other}'. list|trust <id>|untrust <id>|enable <id>|disable <id>|reload 중 하나를 쓰세요",
    },
    Message {
        id: "state.msg.plugin_state_updated",
        source: "Plugin state updated",
        ko: "플러그인 상태 업데이트됨",
    },
    Message {
        id: "state.msg.pre_launch_task_name_could_not_start_the_integrated_term_33e0325",
        source: "Pre-launch task `{name}` could not start: the integrated terminal failed",
        ko: "사전 실행 작업 `{name}` 시작 실패: 통합 터미널 실패",
    },
    Message {
        id: "state.msg.pre_launch_task_name_failed_exit_code",
        source: "Pre-launch task `{name}` failed (exit {code})",
        ko: "사전 실행 작업 `{name}` 실패 (종료 {code})",
    },
    Message {
        id: "state.msg.precheck_worker_stopped_unexpectedly",
        source: "precheck worker stopped unexpectedly",
        ko: "사전 검사 작업자가 예기치 않게 중지되었습니다",
    },
    Message {
        id: "state.msg.press_the_new_shortcut_or_esc_to_cancel",
        source: "Press the new shortcut, or Esc to cancel",
        ko: "새 단축키를 누르거나 Esc로 취소하세요",
    },
    Message {
        id: "state.msg.preview_is_available_for_markdown_files",
        source: "Preview is available for Markdown files",
        ko: "미리보기는 마크다운 파일에서 사용할 수 있습니다",
    },
    Message {
        id: "state.msg.profile_name_applied",
        source: "Profile: {name}{applied}",
        ko: "프로필: {name}{applied}",
    },
    Message {
        id: "state.msg.profile_name_is_required",
        source: "Profile name is required",
        ko: "프로필 이름이 필요합니다",
    },
    Message {
        id: "state.msg.profile_removed",
        source: "Profile removed",
        ko: "프로필을 삭제했습니다",
    },
    Message {
        id: "state.msg.program_failed_to_run",
        source: "could not run {program}: {err}",
        ko: "{program, josa, 을, 를} 실행할 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.project_cleared",
        source: "Project cleared",
        ko: "프로젝트 선택을 해제했습니다",
    },
    Message {
        id: "state.msg.project_command_sub",
        source: "Project command: {sub}",
        ko: "프로젝트 명령: {sub}",
    },
    Message {
        id: "state.msg.project_error_err",
        source: "Project error: {err}",
        ko: "프로젝트 오류: {err}",
    },
    Message {
        id: "state.msg.prompt_sent_from_the_workspace_board",
        source: "Prompt sent from the workspace board",
        ko: "워크스페이스 보드에서 프롬프트를 보냈습니다",
    },
    Message {
        id: "state.msg.provider_unavailable_for_arg0_arg1",
        source: "Provider unavailable for {arg0}: {arg1}",
        ko: "{arg0} 제공자를 사용할 수 없습니다: {arg1}",
    },
    Message {
        id: "state.msg.published_the_branch",
        source: "Published the branch",
        ko: "브랜치를 게시했습니다",
    },
    Message {
        id: "state.msg.pull",
        source: "Pull",
        ko: "풀",
    },
    Message {
        id: "state.msg.pulled",
        source: "Pulled",
        ko: "풀했습니다",
    },
    Message {
        id: "state.msg.push",
        source: "Push",
        ko: "푸시",
    },
    Message {
        id: "state.msg.pushed",
        source: "Pushed",
        ko: "푸시했습니다",
    },
    Message {
        id: "state.msg.queued_message_moved_to_the_composer",
        source: "Queued message moved to the composer",
        ko: "대기 중인 메시지를 입력창으로 옮겼습니다",
    },
    Message {
        id: "state.msg.queued_message_removed",
        source: "Queued message removed",
        ko: "대기 중인 메시지를 삭제했습니다",
    },
    Message {
        id: "state.msg.queued_prompt",
        source: "Queued prompt",
        ko: "대기 프롬프트",
    },
    Message {
        id: "state.msg.queued_prompt_for_session_id",
        source: "Queued prompt for session {id}",
        ko: "세션 {id}용 대기 프롬프트",
    },
    Message {
        id: "state.msg.queued_prompt_limit_reached_max_pending_prompts_dropped_e70cdc2",
        source: "Queued prompt limit reached ({MAX_PENDING_PROMPTS}) · dropped the oldest",
        ko: "대기 프롬프트 한도 도달 ({MAX_PENDING_PROMPTS}) · 가장 오래된 것을 버렸습니다",
    },
    Message {
        id: "state.msg.queued_prompt_not_sent_save_or_discard_the_editor_buffer_first",
        source: "Queued prompt not sent: save or discard the editor buffer first",
        ko: "대기 프롬프트를 보내지 못했습니다: 먼저 편집기 버퍼를 저장하거나 버리세요",
    },
    Message {
        id: "state.msg.queued_prompt_not_sent_workspace_not_found_workspace",
        source: "Queued prompt not sent: workspace not found: {workspace}",
        ko: "대기 프롬프트를 보내지 못했습니다: 워크스페이스를 찾을 수 없습니다: {workspace}",
    },
    Message {
        id: "state.msg.queued_session_not_found_session_routed_to_active_session",
        source: "Queued session not found: {session} · routed to active session",
        ko: "대기 세션을 찾을 수 없습니다: {session} · 활성 세션으로 전달됨",
    },
    Message {
        id: "state.msg.quiet_hours_arg0_to_arg1",
        source: "Quiet hours {arg0} to {arg1}",
        ko: "조용한 시간 {arg0} ~ {arg1}",
    },
    Message {
        id: "state.msg.quiet_hours_off",
        source: "Quiet hours off",
        ko: "조용한 시간 꺼짐",
    },
    Message {
        id: "state.msg.quiet_hours_on",
        source: "Quiet hours on",
        ko: "조용한 시간 켜짐",
    },
    Message {
        id: "state.msg.ran_history_command_arg0",
        source: "Ran history command: {arg0}",
        ko: "명령 기록에서 실행: {arg0}",
    },
    Message {
        id: "state.msg.ran_quick_command_arg0",
        source: "Ran quick command: {arg0}",
        ko: "빠른 명령 실행됨: {arg0}",
    },
    Message {
        id: "state.msg.raw_view",
        source: "Raw view",
        ko: "원본 보기",
    },
    Message {
        id: "state.msg.read_failed_err",
        source: "Read failed: {err}",
        ko: "읽기 실패: {err}",
    },
    Message {
        id: "state.msg.read_notifications_cleared",
        source: "Read notifications cleared",
        ko: "읽은 알림 지움",
    },
    Message {
        id: "state.msg.reading_clipboard_image",
        source: "Reading clipboard image…",
        ko: "클립보드 이미지 읽는 중…",
    },
    Message {
        id: "state.msg.reading_staged_changes",
        source: "Reading staged changes…",
        ko: "스테이징된 변경을 읽는 중…",
    },
    Message {
        id: "state.msg.reading_the_outline",
        source: "Reading the outline…",
        ko: "개요 읽는 중…",
    },
    Message {
        id: "state.msg.recent_files_and_workspaces_cleared",
        source: "Recent files and workspaces cleared",
        ko: "최근 파일과 워크스페이스를 지웠습니다",
    },
    Message {
        id: "state.msg.redo",
        source: "Redo",
        ko: "다시 실행",
    },
    Message {
        id: "state.msg.refreshed_console_and_network_logs",
        source: "Refreshed console and network logs",
        ko: "콘솔 및 네트워크 로그를 새로 고쳤습니다",
    },
    Message {
        id: "state.msg.refreshing_files",
        source: "Refreshing files…",
        ko: "파일 새로고침 중…",
    },
    Message {
        id: "state.msg.refreshing_live_page",
        source: "Refreshing live page",
        ko: "실시간 페이지 새로고침 중",
    },
    Message {
        id: "state.msg.refusing_to_restore_through_symlink_path",
        source: "refusing to restore through symlink: {path}",
        ko: "심볼릭 링크를 통한 복원을 거부합니다: {path}",
    },
    Message {
        id: "state.msg.refusing_to_restore_through_symlink_relative",
        source: "refusing to restore through symlink: {relative}",
        ko: "심볼릭 링크를 통한 복원을 거부합니다: {relative}",
    },
    Message {
        id: "state.msg.rel_already_exists",
        source: "{rel} already exists",
        ko: "{rel, josa, 이, 가} 이미 있습니다",
    },
    Message {
        id: "state.msg.releases_url_must_start_with_http_or_https",
        source: "Releases URL must start with http:// or https://",
        ko: "릴리스 URL은 http:// 또는 https://로 시작해야 합니다",
    },
    Message {
        id: "state.msg.releases_url_url",
        source: "Releases URL: {url}",
        ko: "릴리스 URL: {url}",
    },
    Message {
        id: "state.msg.reload_failed_err",
        source: "Reload failed: {err}",
        ko: "다시 불러오기 실패: {err}",
    },
    Message {
        id: "state.msg.reloaded",
        source: "Reloaded",
        ko: "다시 불러왔습니다",
    },
    Message {
        id: "state.msg.reloaded_arg0",
        source: "Reloaded {arg0}",
        ko: "{arg0} 다시 불러옴",
    },
    Message {
        id: "state.msg.reloading",
        source: "Reloading",
        ko: "다시 불러오는 중",
    },
    Message {
        id: "state.msg.removed_annotation_id",
        source: "Removed annotation {id}",
        ko: "주석 {id} 제거됨",
    },
    Message {
        id: "state.msg.removed_arg0_workspaces",
        source: "Removed {arg0} workspaces",
        ko: "워크스페이스 {arg0}개 제거됨",
    },
    Message {
        id: "state.msg.removed_automation_arg0",
        source: "Removed automation {arg0}",
        ko: "자동화 {arg0} 삭제됨",
    },
    Message {
        id: "state.msg.removed_automation_id",
        source: "Removed automation {id}",
        ko: "자동화 {id} 삭제됨",
    },
    Message {
        id: "state.msg.removed_workspace_name",
        source: "Removed workspace {name}",
        ko: "워크스페이스 {name} 제거됨",
    },
    Message {
        id: "state.msg.rename_discarded_the_buffer_changed_meanwhile",
        source: "Rename discarded · the buffer changed meanwhile",
        ko: "이름 바꾸기 버림 · 그 사이 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.rename_enter_to_confirm_esc_to_cancel",
        source: "Rename · Enter to confirm, Esc to cancel",
        ko: "이름 바꾸기 · Enter 확인, Esc 취소",
    },
    Message {
        id: "state.msg.rename_needs_a_name_without_spaces",
        source: "Rename needs a name without spaces",
        ko: "이름 바꾸기에는 공백 없는 이름이 필요합니다",
    },
    Message {
        id: "state.msg.rename_symbol_type_the_new_name_enter_applies",
        source: "Rename symbol · type the new name, Enter applies",
        ko: "기호 이름 바꾸기 · 새 이름을 입력하고 Enter",
    },
    Message {
        id: "state.msg.renamed_from_to_to",
        source: "Renamed {from} to {to}",
        ko: "{from, josa, 을, 를} {to, josa, 으로, 로} 이름 바꿈",
    },
    Message {
        id: "state.msg.renamed_session_to_arg0",
        source: "Renamed session to {arg0}",
        ko: "세션 이름을 {arg0, josa, 으로, 로} 바꿈",
    },
    Message {
        id: "state.msg.renaming_to_name",
        source: "Renaming to {name}…",
        ko: "{name, josa, 으로, 로} 이름 바꾸는 중…",
    },
    Message {
        id: "state.msg.reopened_path",
        source: "Reopened {path}",
        ko: "{path} 다시 열림",
    },
    Message {
        id: "state.msg.replace_enter_replaces_modifier_enter_replaces_all",
        source: "Replace · Enter replaces · {modifier}+Enter replaces all",
        ko: "바꾸기 · Enter 바꾸기 · {modifier}+Enter 모두 바꾸기",
    },
    Message {
        id: "state.msg.replace_is_already_running",
        source: "Replace is already running",
        ko: "바꾸기가 이미 실행 중입니다",
    },
    Message {
        id: "state.msg.replace_no_match_for_arg0",
        source: "Replace · no match for {arg0}",
        ko: "바꾸기 · '{arg0}' 일치 항목 없음",
    },
    Message {
        id: "state.msg.replace_stopped_unexpectedly",
        source: "Replace stopped unexpectedly",
        ko: "바꾸기가 예기치 않게 중지되었습니다",
    },
    Message {
        id: "state.msg.replaced_count_match_arg0",
        source: "Replaced {count} match{arg0}",
        ko: "일치 {count}개 바꿈{arg0}",
    },
    Message {
        id: "state.msg.replaced_count_selection_arg0",
        source: "Replaced {count} selection{arg0}",
        ko: "선택 {count}개 바꿈{arg0}",
    },
    Message {
        id: "state.msg.replaced_matches_in_files",
        source: "Replaced {matches} in {files}",
        ko: "{files}에서 {matches} 바꿈",
    },
    Message {
        id: "state.msg.replaced_status",
        source: "Replaced · {status}",
        ko: "바꿨습니다 · {status}",
    },
    Message {
        id: "state.msg.replacing_count_matches",
        source: "Replacing {count} matches…",
        ko: "일치 항목 {count}개 바꾸는 중…",
    },
    Message {
        id: "state.msg.repository_settings_are_already_trusted",
        source: "Repository settings are already trusted",
        ko: "저장소 설정이 이미 신뢰되어 있습니다",
    },
    Message {
        id: "state.msg.repository_settings_are_no_longer_trusted",
        source: "Repository settings are no longer trusted",
        ko: "저장소 설정 신뢰를 해제했습니다",
    },
    Message {
        id: "state.msg.repository_settings_saved_to_lumen_repo_json",
        source: "Repository settings saved to .lumen/repo.json",
        ko: ".lumen/repo.json에 저장소 설정을 저장했습니다",
    },
    Message {
        id: "state.msg.repository_settings_trusted_the_setup_script_runs_in_new_d8a37fc",
        source: "Repository settings trusted · the setup script runs in new worktrees",
        ko: "저장소 설정을 신뢰함 · 새 워크트리에서 설정 스크립트가 실행됩니다",
    },
    Message {
        id: "state.msg.resolve_the_conflicts_before_committing",
        source: "Resolve the conflicts before committing",
        ko: "커밋하기 전에 충돌을 해결하세요",
    },
    Message {
        id: "state.msg.resolved_one_conflict_in_rel",
        source: "Resolved one conflict in {rel}",
        ko: "{rel}의 충돌 하나를 해결했습니다",
    },
    Message {
        id: "state.msg.resolved_rel_and_staged_it",
        source: "Resolved {rel} and staged it",
        ko: "{rel} 해결하고 스테이징했습니다",
    },
    Message {
        id: "state.msg.restore_count_file_s_to_back_turn_s_back_run_rewind_conf_a4b2cb9",
        source: "Restore {count} file(s) to {back} turn(s) back? Run /rewind confirm to apply",
        ko: "{count}개 파일을 {back}턴 전으로 복원할까요? 적용하려면 /rewind confirm을 실행하세요",
    },
    Message {
        id: "state.msg.restore_count_file_s_to_turn_turn_id_run_rewind_confirm_7ddd03c",
        source: "Restore {count} file(s) to turn #{turn_id}? Run /rewind confirm or press Restore",
        ko: "{count}개 파일을 턴 #{turn_id, josa, 으로, 로} 복원할까요? /rewind confirm을 실행하거나 복원을 누르세요",
    },
    Message {
        id: "state.msg.restore_failed_for_path_err_suffix",
        source: "restore failed for {path}: {err}; {suffix}",
        ko: "{path} 복원 실패: {err}; {suffix}",
    },
    Message {
        id: "state.msg.restored_arg0",
        source: "Restored {arg0}",
        ko: "{arg0} 복원됨",
    },
    Message {
        id: "state.msg.restored_count_file_s_to_the_checkpoint",
        source: "Restored {count} file(s) to the checkpoint",
        ko: "{count}개 파일을 체크포인트로 복원했습니다",
    },
    Message {
        id: "state.msg.restored_files",
        source: "Restored {files}",
        ko: "{files} 복원됨",
    },
    Message {
        id: "state.msg.restoring_files",
        source: "Restoring files…",
        ko: "파일 복원 중…",
    },
    Message {
        id: "state.msg.retry_could_not_start_a_turn",
        source: "Retry could not start a turn",
        ko: "다시 시도가 턴을 시작하지 못했습니다",
    },
    Message {
        id: "state.msg.revealed_path",
        source: "Revealed {path}",
        ko: "{path, josa, 을, 를} Finder에서 표시했습니다",
    },
    Message {
        id: "state.msg.revealed_rel",
        source: "Revealed {rel}",
        ko: "{rel, josa, 을, 를} Finder에서 표시했습니다",
    },
    Message {
        id: "state.msg.reviewing_sidebar_ordering_race",
        source: "Reviewing sidebar ordering race…",
        ko: "사이드바 정렬 순서 경합 검사 중…",
    },
    Message {
        id: "state.msg.rollback_could_not_restore_n_file_s",
        source: "rollback could not restore {n} file(s)",
        ko: "롤백이 파일 {n}개를 복원하지 못했습니다",
    },
    Message {
        id: "state.msg.running_diagnostics",
        source: "Running diagnostics…",
        ko: "진단 실행 중…",
    },
    Message {
        id: "state.msg.running_pre_launch_task_name",
        source: "Running pre-launch task {name}",
        ko: "사전 실행 작업 {name} 실행 중",
    },
    Message {
        id: "state.msg.same_verb_arg0",
        source: "{same_verb} {arg0}",
        ko: "{same_verb} {arg0}",
    },
    Message {
        id: "state.msg.save_cancelled_buffer_changed_while_formatting",
        source: "Save cancelled · buffer changed while formatting",
        ko: "저장 취소됨 · 포맷 중 버퍼가 변경되었습니다",
    },
    Message {
        id: "state.msg.save_failed_err",
        source: "Save failed: {err}",
        ko: "저장 실패: {err}",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_creating_another_note",
        source: "Save or discard the editor buffer before creating another note",
        ko: "다른 노트를 만들기 전에 편집기 버퍼를 저장하거나 버리세요",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_leaving_the_file_viewer",
        source: "Save or discard the editor buffer before leaving the file viewer",
        ko: "파일 뷰어를 떠나기 전에 편집기 버퍼를 저장하거나 버리세요",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_opening_another_note",
        source: "Save or discard the editor buffer before opening another note",
        ko: "다른 노트를 열기 전에 편집기 버퍼를 저장하거나 버리세요",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_switching_workspace",
        source: "Save or discard the editor buffer before switching workspace",
        ko: "워크스페이스를 바꾸기 전에 편집기 버퍼를 저장하거나 버리세요",
    },
    Message {
        id: "state.msg.saved_arg0",
        source: "Saved {arg0}",
        ko: "{arg0} 저장됨",
    },
    Message {
        id: "state.msg.saved_profile_name",
        source: "Saved profile: {name}",
        ko: "프로필을 저장했습니다: {name}",
    },
    Message {
        id: "state.msg.saved_the_review_note",
        source: "Saved the review note",
        ko: "리뷰 노트 저장됨",
    },
    Message {
        id: "state.msg.screenshot_directory_create_failed_err",
        source: "screenshot directory create failed: {err}",
        ko: "스크린샷 디렉터리 생성 실패: {err}",
    },
    Message {
        id: "state.msg.screenshot_path_is_missing",
        source: "screenshot path is missing",
        ko: "스크린샷 경로가 없습니다",
    },
    Message {
        id: "state.msg.screenshot_saved_path",
        source: "Screenshot saved: {path}",
        ko: "스크린샷 저장됨: {path}",
    },
    Message {
        id: "state.msg.screenshot_write_failed_err",
        source: "Screenshot write failed: {err}",
        ko: "스크린샷 쓰기 실패: {err}",
    },
    Message {
        id: "state.msg.search_cancelled_matches_arg0",
        source: "Search cancelled · {matches} {arg0}",
        ko: "검색 취소됨 · {matches} {arg0}",
    },
    Message {
        id: "state.msg.search_discarded_workspace_changed",
        source: "Search discarded · workspace changed",
        ko: "검색 버림 · 워크스페이스 변경됨",
    },
    Message {
        id: "state.msg.search_failed_error",
        source: "Search failed: {error}",
        ko: "검색 실패: {error}",
    },
    Message {
        id: "state.msg.search_is_not_available_on_this_page",
        source: "Search is not available on this page",
        ko: "이 페이지에서는 검색을 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.search_stopped_unexpectedly",
        source: "Search stopped unexpectedly",
        ko: "검색이 예기치 않게 중지되었습니다",
    },
    Message {
        id: "state.msg.select_a_workspace_to_remove_first",
        source: "Select a workspace to remove first",
        ko: "먼저 삭제할 워크스페이스를 선택하세요",
    },
    Message {
        id: "state.msg.select_all_is_available_in_the_composer_and_the_file_editor",
        source: "Select all is available in the composer and the file editor",
        ko: "모두 선택은 메시지 입력창과 파일 편집기에서 사용할 수 있습니다",
    },
    Message {
        id: "state.msg.select_text_to_copy",
        source: "Select text to copy",
        ko: "복사할 텍스트를 선택하세요",
    },
    Message {
        id: "state.msg.select_text_to_cut",
        source: "Select text to cut",
        ko: "잘라낼 텍스트를 선택하세요",
    },
    Message {
        id: "state.msg.selected_all_editor_text",
        source: "Selected all editor text",
        ko: "편집기 전체 텍스트 선택됨",
    },
    Message {
        id: "state.msg.selected_needle_press_again_for_next",
        source: "Selected {needle} · press again for next",
        ko: "{needle} 선택됨 · 다음은 다시 누르세요",
    },
    Message {
        id: "state.msg.selected_page_closed_attached_to_another_page",
        source: "Selected page closed; attached to another page",
        ko: "선택한 페이지가 닫혀 다른 페이지에 연결했습니다",
    },
    Message {
        id: "state.msg.sent_the_review_notes_to_the_agent",
        source: "Sent the review notes to the agent",
        ko: "에이전트에 리뷰 노트를 보냈습니다",
    },
    Message {
        id: "state.msg.session_changed_while_compacting_compaction_skipped",
        source: "Session changed while compacting; compaction skipped",
        ko: "압축 중 세션이 변경되어 압축을 건너뜀",
    },
    Message {
        id: "state.msg.session_deleted",
        source: "Session deleted",
        ko: "세션 삭제됨",
    },
    Message {
        id: "state.msg.session_history_cleared",
        source: "Session history cleared",
        ko: "세션 기록을 지웠습니다",
    },
    Message {
        id: "state.msg.session_no_longer_exists",
        source: "Session no longer exists",
        ko: "세션이 더 이상 없습니다",
    },
    Message {
        id: "state.msg.session_not_found_id",
        source: "Session not found: {id}",
        ko: "세션을 찾을 수 없습니다: {id}",
    },
    Message {
        id: "state.msg.setup_timeout_must_be_a_whole_number_of_seconds",
        source: "Setup timeout must be a whole number of seconds",
        ko: "설정 제한 시간은 정수 초여야 합니다",
    },
    Message {
        id: "state.msg.shortcut_saved",
        source: "Shortcut saved",
        ko: "단축키 저장됨",
    },
    Message {
        id: "state.msg.shortcuts_reloaded",
        source: "Shortcuts reloaded",
        ko: "단축키 다시 불러옴",
    },
    Message {
        id: "state.msg.shortcuts_reset_to_defaults",
        source: "Shortcuts reset to defaults",
        ko: "단축키를 기본값으로 초기화했습니다",
    },
    Message {
        id: "state.msg.showing_dotfiles",
        source: "Showing dotfiles",
        ko: "숨김 파일 표시 중",
    },
    Message {
        id: "state.msg.showing_git_ignored_files",
        source: "Showing git-ignored files",
        ko: "git 무시 파일 표시 중",
    },
    Message {
        id: "state.msg.sidebar_width_px_px",
        source: "Sidebar width: {px}px",
        ko: "사이드바 너비: {px}px",
    },
    Message {
        id: "state.msg.single_cursor",
        source: "Single cursor",
        ko: "단일 커서",
    },
    Message {
        id: "state.msg.skill_disabled",
        source: "Skill disabled",
        ko: "스킬 꺼짐",
    },
    Message {
        id: "state.msg.skill_enabled",
        source: "Skill enabled",
        ko: "스킬 켜짐",
    },
    Message {
        id: "state.msg.skill_file_is_missing",
        source: "Skill file is missing",
        ko: "스킬 파일이 없습니다",
    },
    Message {
        id: "state.msg.skill_install_failed_err",
        source: "Could not install the skill: {err}",
        ko: "스킬을 설치할 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.skill_installed_name",
        source: "Installed skill {name}",
        ko: "스킬 {name} 설치됨",
    },
    Message {
        id: "state.msg.skill_share_ready_path",
        source: "Share file saved at {path}",
        ko: "공유 파일을 {path}에 저장했습니다",
    },
    Message {
        id: "state.msg.skill_update_failed",
        source: "Could not update the skill.",
        ko: "스킬을 업데이트할 수 없습니다.",
    },
    Message {
        id: "state.msg.skill_updated",
        source: "Skill updated",
        ko: "스킬을 업데이트했습니다",
    },
    Message {
        id: "state.msg.skill_updates_found_n",
        source: "{n} skill updates available",
        ko: "스킬 업데이트 {n}개 있음",
    },
    Message {
        id: "state.msg.snapshot_for_path_was_too_large_to_keep_cannot_restore_it",
        source: "snapshot for {path} was too large to keep; cannot restore it",
        ko: "{path}의 스냅샷이 너무 커서 보관하지 못했습니다; 복원할 수 없습니다",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_corrupt",
        source: "snapshot object {hash} is corrupt",
        ko: "스냅샷 객체 {hash, josa, 이, 가} 손상되었습니다",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_missing_err",
        source: "snapshot object {hash} is missing: {err}",
        ko: "스냅샷 객체 {hash, josa, 이, 가} 없습니다: {err}",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_too_large",
        source: "snapshot object {hash} is too large",
        ko: "스냅샷 객체 {hash, josa, 이, 가} 너무 큽니다",
    },
    Message {
        id: "state.msg.source_view",
        source: "Source view",
        ko: "소스 보기",
    },
    Message {
        id: "state.msg.split_closed",
        source: "Split closed",
        ko: "분할 닫힘",
    },
    Message {
        id: "state.msg.split_editor_two_panes",
        source: "Split editor: two panes",
        ko: "분할 편집기: 두 창",
    },
    Message {
        id: "state.msg.split_orientation_toggled",
        source: "Split orientation toggled",
        ko: "분할 방향 전환됨",
    },
    Message {
        id: "state.msg.split_pane_switched_buffer",
        source: "Split pane switched buffer",
        ko: "분할 창 버퍼 전환됨",
    },
    Message {
        id: "state.msg.split_ratio_ratio",
        source: "Split ratio: {ratio}",
        ko: "분할 비율: {ratio}",
    },
    Message {
        id: "state.msg.split_scroll_sync_off",
        source: "Split scroll sync off",
        ko: "분할 스크롤 동기화 꺼짐",
    },
    Message {
        id: "state.msg.split_scroll_sync_on",
        source: "Split scroll sync on",
        ko: "분할 스크롤 동기화 켜짐",
    },
    Message {
        id: "state.msg.split_session_is_read_only_open_in_primary_to_reply",
        source: "Split session is read-only · open in primary to reply",
        ko: "분할 세션은 읽기 전용입니다 · 답글을 쓰려면 기본 창에서 여세요",
    },
    Message {
        id: "state.msg.split_terminal_closed",
        source: "Split terminal closed",
        ko: "분할 터미널 닫힘",
    },
    Message {
        id: "state.msg.split_terminal_open",
        source: "Split terminal open",
        ko: "분할 터미널 열림",
    },
    Message {
        id: "state.msg.stage_a_file_to_commit",
        source: "Stage a file to commit",
        ko: "커밋할 파일을 스테이징하세요",
    },
    Message {
        id: "state.msg.stage_changes_before_asking_for_a_commit_message",
        source: "Stage changes before asking for a commit message",
        ko: "커밋 메시지를 요청하기 전에 변경을 스테이징하세요",
    },
    Message {
        id: "state.msg.staged_changes_finished_after_the_workspace_changed",
        source: "Staged changes finished after the workspace changed",
        ko: "워크스페이스 변경 후 스테이징이 완료되었습니다",
    },
    Message {
        id: "state.msg.staged_path",
        source: "Staged {path}",
        ko: "{path} 스테이징됨",
    },
    Message {
        id: "state.msg.starting_language_server_arg0",
        source: "Starting language server {arg0}…",
        ko: "언어 서버 {arg0} 시작 중…",
    },
    Message {
        id: "state.msg.state_diagnostics",
        source: "{state} · {diagnostics}",
        ko: "{state} · {diagnostics}",
    },
    Message {
        id: "state.msg.steering",
        source: "Steering: sending now and interrupting the run",
        ko: "조정: 실행을 멈추고 지금 보냅니다",
    },
    Message {
        id: "state.msg.stop_the_active_turn_before_generating_a_commit_message",
        source: "Stop the active turn before generating a commit message",
        ko: "커밋 메시지를 만들기 전에 활성 턴을 중지하세요",
    },
    Message {
        id: "state.msg.stop_the_active_turn_before_sending_review_notes",
        source: "Stop the active turn before sending review notes",
        ko: "리뷰 노트를 보내기 전에 활성 턴을 중지하세요",
    },
    Message {
        id: "state.msg.stopped_at_the_checkpoint_limit",
        source: " · stopped at the checkpoint limit",
        ko: " · 체크포인트 한도에서 중지됨",
    },
    Message {
        id: "state.msg.stopped_loading",
        source: "Stopped loading",
        ko: "로드를 중지했습니다",
    },
    Message {
        id: "state.msg.stopped_watching_arg0",
        source: "Stopped watching {arg0}",
        ko: "{arg0} 감시 중지됨",
    },
    Message {
        id: "state.msg.stopping_on_exceptions_arg0",
        source: "Stopping on exceptions: {arg0}",
        ko: "예외에서 중지: {arg0}",
    },
    Message {
        id: "state.msg.stopping_the_previous_turn",
        source: "Stopping the previous turn…",
        ko: "이전 턴 중지 중…",
    },
    Message {
        id: "state.msg.streaming",
        source: "Streaming…",
        ko: "스트리밍 중…",
    },
    Message {
        id: "state.msg.subject_arg0",
        source: "{subject}: {arg0}",
        ko: "{subject}: {arg0}",
    },
    Message {
        id: "state.msg.switch_to_another_workspace_first",
        source: "Switch to another workspace first",
        ko: "먼저 다른 워크스페이스로 전환하세요",
    },
    Message {
        id: "state.msg.symbol_list_closed",
        source: "Symbol list closed",
        ko: "기호 목록 닫힘",
    },
    Message {
        id: "state.msg.synced",
        source: "Synced",
        ko: "동기화했습니다",
    },
    Message {
        id: "state.msg.table_view_arg0_columns_arg1_rows",
        source: "Table view · {arg0} columns · {arg1} rows",
        ko: "표 보기 · {arg0}열 · {arg1}행",
    },
    Message {
        id: "state.msg.table_view_is_available_for_json_csv_and_tsv_files",
        source: "Table view is available for JSON, CSV and TSV files",
        ko: "표 보기는 JSON, CSV, TSV 파일에서 사용할 수 있습니다",
    },
    Message {
        id: "state.msg.table_view_unavailable_err",
        source: "Table view unavailable: {err}",
        ko: "표 보기 사용 불가: {err}",
    },
    Message {
        id: "state.msg.tailscale_cert_failed",
        source: "tailscale cert failed: {err}",
        ko: "tailscale cert 실패: {err}",
    },
    Message {
        id: "state.msg.tailscale_missing",
        source: "tailscale CLI not found",
        ko: "tailscale CLI를 찾을 수 없습니다",
    },
    Message {
        id: "state.msg.tailscale_no_magicdns",
        source: "Tailscale has no MagicDNS name for this machine",
        ko: "이 컴퓨터에는 Tailscale MagicDNS 이름이 없습니다",
    },
    Message {
        id: "state.msg.tailscale_serve_failed",
        source: "tailscale serve failed: {err}",
        ko: "tailscale serve 실패: {err}",
    },
    Message {
        id: "state.msg.target_does_not_exist",
        source: "{target} does not exist",
        ko: "{target, josa, 이, 가} 없습니다",
    },
    Message {
        id: "state.msg.target_pane_not_found",
        source: "Target pane not found",
        ko: "대상 창을 찾을 수 없습니다",
    },
    Message {
        id: "state.msg.task_has_no_link",
        source: "This item has no link to open.",
        ko: "이 항목에는 열 수 있는 링크가 없습니다.",
    },
    Message {
        id: "state.msg.task_new_issue_hint",
        source: "Complete the command to create the issue, then press Enter.",
        ko: "명령을 완성한 뒤 Enter를 눌러 이슈를 만드세요.",
    },
    Message {
        id: "state.msg.telemetry_opted_in_saved",
        source: "Telemetry opt-in saved. Nothing is sent yet.",
        ko: "텔레메트리 선택을 저장했습니다. 아직 전송하는 항목은 없습니다.",
    },
    Message {
        id: "state.msg.telemetry_opted_out_saved",
        source: "Telemetry opt-out saved. Nothing is sent.",
        ko: "텔레메트리 거부를 저장했습니다. 아무것도 전송하지 않습니다.",
    },
    Message {
        id: "state.msg.terminal_bell",
        source: "Terminal: bell",
        ko: "터미널: 벨",
    },
    Message {
        id: "state.msg.terminal_bell_2",
        source: "Terminal bell",
        ko: "터미널 벨",
    },
    Message {
        id: "state.msg.terminal_cleared",
        source: "Terminal cleared",
        ko: "터미널을 지웠습니다",
    },
    Message {
        id: "state.msg.terminal_closed",
        source: "Terminal closed",
        ko: "터미널 닫힘",
    },
    Message {
        id: "state.msg.terminal_directory_cwd",
        source: "Terminal directory: {cwd}",
        ko: "터미널 디렉터리: {cwd}",
    },
    Message {
        id: "state.msg.terminal_directory_not_known_yet",
        source: "Terminal directory not known yet",
        ko: "터미널 디렉터리를 아직 모릅니다",
    },
    Message {
        id: "state.msg.terminal_exited_press_enter_to_restart",
        source: "Terminal exited · press Enter to restart",
        ko: "터미널이 종료됨 · 다시 시작하려면 Enter를 누르세요",
    },
    Message {
        id: "state.msg.terminal_failed_err",
        source: "Terminal failed: {err}",
        ko: "터미널 실패: {err}",
    },
    Message {
        id: "state.msg.terminal_font_arg0",
        source: "Terminal font: {arg0}",
        ko: "터미널 글꼴: {arg0}",
    },
    Message {
        id: "state.msg.terminal_has_a_running_command_close_the_tab_again_to_stop_it",
        source: "Terminal has a running command · close the tab again to stop it",
        ko: "터미널에 실행 중인 명령이 있습니다 · 중지하려면 탭을 다시 닫으세요",
    },
    Message {
        id: "state.msg.terminal_input_modes_reset",
        source: "Terminal input modes reset",
        ko: "터미널 입력 모드 초기화됨",
    },
    Message {
        id: "state.msg.terminal_is_not_running",
        source: "Terminal is not running",
        ko: "터미널이 실행 중이 아닙니다",
    },
    Message {
        id: "state.msg.terminal_line_height_px_px",
        source: "Terminal line height: {px} px",
        ko: "터미널 줄 높이: {px} px",
    },
    Message {
        id: "state.msg.terminal_palette_arg0",
        source: "Terminal palette: {arg0}",
        ko: "터미널 팔레트: {arg0}",
    },
    Message {
        id: "state.msg.terminal_program",
        source: "Terminal: {program}",
        ko: "터미널: {program}",
    },
    Message {
        id: "state.msg.terminal_renamed_to_title",
        source: "Terminal renamed to {title}",
        ko: "터미널 이름을 {title, josa, 으로, 로} 바꿈",
    },
    Message {
        id: "state.msg.terminal_restarted",
        source: "Terminal restarted",
        ko: "터미널 다시 시작됨",
    },
    Message {
        id: "state.msg.terminal_title_cleared",
        source: "Terminal title cleared",
        ko: "터미널 제목 지움",
    },
    Message {
        id: "state.msg.test_notification",
        source: "Test notification",
        ko: "테스트 알림",
    },
    Message {
        id: "state.msg.test_notification_added_to_the_inbox_desktop_notificatio_b6b49c3",
        source: "Test notification added to the inbox · desktop notifications are off",
        ko: "테스트 알림을 받은편지함에 추가함 · 데스크톱 알림 꺼짐",
    },
    Message {
        id: "state.msg.test_notification_added_to_the_inbox_reason",
        source: "Test notification added to the inbox · {reason}",
        ko: "테스트 알림을 받은편지함에 추가함 · {reason}",
    },
    Message {
        id: "state.msg.test_notification_sent",
        source: "Test notification sent",
        ko: "테스트 알림 보냄",
    },
    Message {
        id: "state.msg.that_checkpoint_belongs_to_another_session",
        source: "That checkpoint belongs to another session",
        ko: "그 체크포인트는 다른 세션에 속합니다",
    },
    Message {
        id: "state.msg.that_device_is_no_longer_paired",
        source: "That device is no longer paired",
        ko: "그 기기는 더 이상 연결되어 있지 않습니다",
    },
    Message {
        id: "state.msg.that_match_is_no_longer_in_the_results",
        source: "That match is no longer in the results",
        ko: "그 일치 항목은 더 이상 결과에 없습니다",
    },
    Message {
        id: "state.msg.that_run_workspace_is_no_longer_available",
        source: "That run workspace is no longer available.",
        ko: "해당 실행의 작업 공간을 더 이상 사용할 수 없습니다.",
    },
    Message {
        id: "state.msg.that_session_no_longer_exists",
        source: "That session no longer exists",
        ko: "해당 세션이 더 이상 없습니다",
    },
    Message {
        id: "state.msg.the_agent_reply_is_no_longer_available",
        source: "The agent reply is no longer available",
        ko: "에이전트 응답을 더 이상 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.the_agent_returned_no_commit_message",
        source: "The agent returned no commit message",
        ko: "에이전트가 커밋 메시지를 반환하지 않았습니다",
    },
    Message {
        id: "state.msg.the_command_failed_err",
        source: "The command failed: {err}",
        ko: "명령 실패: {err}",
    },
    Message {
        id: "state.msg.the_edit_worker_stopped_unexpectedly",
        source: "the edit worker stopped unexpectedly",
        ko: "편집 작업자가 예기치 않게 중지되었습니다",
    },
    Message {
        id: "state.msg.the_language_server_did_not_answer_formatting_using_the_d0e3f97",
        source: "The language server did not answer formatting · using the formatter command",
        ko: "언어 서버가 포맷에 응답하지 않음 · 포매터 명령 사용",
    },
    Message {
        id: "state.msg.the_language_server_does_not_offer_the_command_arg0",
        source: "The language server does not offer the command {arg0}",
        ko: "언어 서버가 {arg0} 명령을 제공하지 않습니다",
    },
    Message {
        id: "state.msg.the_language_server_does_not_support_what",
        source: "The language server does not support {what}",
        ko: "언어 서버가 {what, josa, 을, 를} 지원하지 않습니다",
    },
    Message {
        id: "state.msg.the_language_server_is_still_starting_try_what_again_in_a_moment",
        source: "The language server is still starting · try {what} again in a moment",
        ko: "언어 서버가 아직 시작 중입니다 · 잠시 후 {what, josa, 을, 를} 다시 시도하세요",
    },
    Message {
        id: "state.msg.the_language_server_is_stopped_lsp_start",
        source: "The language server is stopped · /lsp start",
        ko: "언어 서버가 중지되었습니다 · /lsp start",
    },
    Message {
        id: "state.msg.the_main_checkout_stays_in_the_list",
        source: "The main checkout stays in the list",
        ko: "기본 체크아웃은 목록에 남습니다",
    },
    Message {
        id: "state.msg.the_open_file_changed_meanwhile_so_its_edits_were_not_applied",
        source: "the open file changed meanwhile, so its edits were not applied",
        ko: "열린 파일이 그 사이 변경되어 편집 내용을 적용하지 않았습니다",
    },
    Message {
        id: "state.msg.the_open_file_moved_with_it",
        source: "the open file moved with it",
        ko: "열린 파일도 함께 이동했습니다",
    },
    Message {
        id: "state.msg.the_open_file_was_deleted_the_buffer_is_still_open",
        source: "the open file was deleted (the buffer is still open)",
        ko: "열린 파일이 삭제되었습니다 (버퍼는 계속 열려 있음)",
    },
    Message {
        id: "state.msg.the_port_must_be_1_to_65535",
        source: "The port must be 1 to 65535",
        ko: "포트는 1에서 65535 사이여야 합니다",
    },
    Message {
        id: "state.msg.the_program_is_running_pause_it_first",
        source: "The program is running: pause it first",
        ko: "프로그램이 실행 중입니다: 먼저 일시정지하세요",
    },
    Message {
        id: "state.msg.the_server_could_not_resolve_the_code_action",
        source: "The server could not resolve the code action",
        ko: "서버가 코드 작업을 확인하지 못했습니다",
    },
    Message {
        id: "state.msg.theme_name",
        source: "Theme: {name}",
        ko: "테마: {name}",
    },
    Message {
        id: "state.msg.theme_not_found_id",
        source: "Theme not found: {id}",
        ko: "테마를 찾을 수 없습니다: {id}",
    },
    Message {
        id: "state.msg.there_are_no_workspace_hooks_to_trust",
        source: "There are no workspace hooks to trust",
        ko: "신뢰할 워크스페이스 훅이 없습니다",
    },
    Message {
        id: "state.msg.there_is_no_commit_to_amend_yet",
        source: "There is no commit to amend yet",
        ko: "수정할 커밋이 아직 없습니다",
    },
    Message {
        id: "state.msg.there_is_no_lumen_repo_json_to_trust",
        source: "There is no .lumen/repo.json to trust",
        ko: "신뢰할 .lumen/repo.json이 없습니다",
    },
    Message {
        id: "state.msg.there_is_no_workspace_mcp_configuration_to_trust",
        source: "There is no workspace MCP configuration to trust",
        ko: "신뢰할 워크스페이스 MCP 구성이 없습니다",
    },
    Message {
        id: "state.msg.thinking",
        source: "Thinking…",
        ko: "생각 중…",
    },
    Message {
        id: "state.msg.this_diff_cannot_be_applied_hunk_by_hunk",
        source: "This diff cannot be applied hunk by hunk",
        ko: "이 diff는 변경 구간 단위로 적용할 수 없습니다",
    },
    Message {
        id: "state.msg.this_repository_has_no_remote",
        source: "This repository has no remote",
        ko: "이 저장소에는 원격이 없습니다",
    },
    Message {
        id: "state.msg.threads_can_be_selected_while_the_program_is_paused",
        source: "Threads can be selected while the program is paused",
        ko: "스레드는 프로그램이 일시정지 상태일 때 선택할 수 있습니다",
    },
    Message {
        id: "state.msg.title_enter_opens_esc_closes",
        source: "{title} · Enter opens · Esc closes",
        ko: "{title} · Enter 열기 · Esc 닫기",
    },
    Message {
        id: "state.msg.to_already_exists",
        source: "{to} already exists",
        ko: "{to, josa, 이, 가} 이미 있습니다",
    },
    Message {
        id: "state.msg.too_many_account_profiles",
        source: "Too many account profiles",
        ko: "계정 프로필이 너무 많습니다",
    },
    Message {
        id: "state.msg.too_many_background_commands_running_not_started_label",
        source: "Too many background commands running; not started: {label}",
        ko: "백그라운드 명령이 너무 많아 시작하지 않음: {label}",
    },
    Message {
        id: "state.msg.too_many_running_agents_max_active_agents_stop_one_with_79cc074",
        source: "Too many running agents ({MAX_ACTIVE_AGENTS}) · stop one with /agents stop <id>",
        ko: "실행 중인 에이전트가 너무 많습니다 ({MAX_ACTIVE_AGENTS}) · /agents stop <id>로 하나를 중지하세요",
    },
    Message {
        id: "state.msg.total_matches_selected_as_cursors_arg0",
        source: "{total} matches selected as cursors{arg0}",
        ko: "커서로 일치 항목 {total}개 선택됨{arg0}",
    },
    Message {
        id: "state.msg.trash_is_unavailable_rm_can_delete_permanently",
        source: "Trash is unavailable; /rm can delete permanently",
        ko: "휴지통을 쓸 수 없음; /rm으로 영구 삭제할 수 있습니다",
    },
    Message {
        id: "state.msg.turn_complete_title",
        source: "Turn complete · {title}",
        ko: "턴 완료 · {title}",
    },
    Message {
        id: "state.msg.turn_failed",
        source: "Turn failed",
        ko: "턴 실패",
    },
    Message {
        id: "state.msg.turn_failed_title",
        source: "Turn failed · {title}",
        ko: "턴 실패 · {title}",
    },
    Message {
        id: "state.msg.type_something_to_find",
        source: "Type something to find",
        ko: "찾을 내용을 입력하세요",
    },
    Message {
        id: "state.msg.unchanged",
        source: "Unchanged",
        ko: "변경 없음",
    },
    Message {
        id: "state.msg.uncommented_lines",
        source: "Uncommented lines",
        ko: "줄 주석을 해제했습니다",
    },
    Message {
        id: "state.msg.uncommitted_line_no_commit_to_open",
        source: "Uncommitted line · no commit to open",
        ko: "커밋되지 않은 줄 · 열 커밋이 없습니다",
    },
    Message {
        id: "state.msg.unknown_agent_agent",
        source: "Unknown agent: {agent}",
        ko: "알 수 없는 에이전트: {agent}",
    },
    Message {
        id: "state.msg.unknown_agent_id",
        source: "Unknown agent: {id}",
        ko: "알 수 없는 에이전트: {id}",
    },
    Message {
        id: "state.msg.unknown_automate_subcommand_other_use_list_add_enable_di_fad9706",
        source: "Unknown /automate subcommand '{other}'. Use list|add|enable|disable|remove|run|history",
        ko: "알 수 없는 /automate 하위 명령 '{other}'. list|add|enable|disable|remove|run|history 중 하나를 쓰세요",
    },
    Message {
        id: "state.msg.unknown_browser_subcommand_other_use_panel_open_state_ta_5478800",
        source: "Unknown /browser subcommand '{other}'. Use panel|open|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations|close",
        ko: "알 수 없는 /browser 하위 명령 '{other}'. panel|open|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations|close 중 하나를 쓰세요",
    },
    Message {
        id: "state.msg.unknown_debug_adapter_adapter_usage",
        source: "Unknown debug adapter `{adapter}`. {usage}",
        ko: "알 수 없는 디버그 어댑터 `{adapter}`. {usage}",
    },
    Message {
        id: "state.msg.unknown_device_preset_args_use_arg0_or_off",
        source: "Unknown device preset '{args}'. Use {arg0} or off",
        ko: "알 수 없는 장치 프리셋 '{args}'. {arg0} 또는 off를 쓰세요",
    },
    Message {
        id: "state.msg.unknown_device_preset_id",
        source: "unknown device preset: {id}",
        ko: "알 수 없는 기기 프리셋: {id}",
    },
    Message {
        id: "state.msg.unknown_device_preset_id_2",
        source: "Unknown device preset: {id}",
        ko: "알 수 없는 기기 프리셋: {id}",
    },
    Message {
        id: "state.msg.unknown_note",
        source: "Unknown note",
        ko: "알 수 없는 노트",
    },
    Message {
        id: "state.msg.unknown_shot_option_other",
        source: "Unknown shot option: {other}",
        ko: "알 수 없는 shot 옵션: {other}",
    },
    Message {
        id: "state.msg.unsafe_checkpoint_path_relative",
        source: "unsafe checkpoint path: {relative}",
        ko: "안전하지 않은 체크포인트 경로: {relative}",
    },
    Message {
        id: "state.msg.unsaved_edits_for_arg0_choose_save_discard_or_cancel",
        source: "Unsaved edits for {arg0} · choose Save, Discard or Cancel",
        ko: "{arg0}의 저장되지 않은 편집 내용 · 저장, 버리기 또는 취소 선택",
    },
    Message {
        id: "state.msg.unsaved_edits_for_arg0_save_or_reload_before_editing_ano_882e385",
        source: "Unsaved edits for {arg0} · /save or /reload before editing another file",
        ko: "{arg0}의 저장되지 않은 편집 내용 · 다른 파일을 편집하기 전에 /save 또는 /reload",
    },
    Message {
        id: "state.msg.unterminated_quote_quote",
        source: "unterminated {quote} quote",
        ko: "닫히지 않은 따옴표 {quote}",
    },
    Message {
        id: "state.msg.update_available_lumen_arg0",
        source: "Update available: Lumen {arg0}",
        ko: "업데이트 가능: Lumen {arg0}",
    },
    Message {
        id: "state.msg.update_channel_cleared",
        source: "Update channel cleared",
        ko: "업데이트 채널을 지웠습니다",
    },
    Message {
        id: "state.msg.url_has_no_host",
        source: "URL has no host",
        ko: "URL에 호스트가 없습니다",
    },
    Message {
        id: "state.msg.url_must_not_contain_spaces_or_control_characters",
        source: "URL must not contain spaces or control characters",
        ko: "URL에 공백이나 제어 문자를 쓸 수 없습니다",
    },
    Message {
        id: "state.msg.usage_browser_annotations_remove_id",
        source: "Usage: /browser annotations remove <id>",
        ko: "사용법: /browser annotations remove <id>",
    },
    Message {
        id: "state.msg.usage_browser_clear_all_cookies_storage_cache_got_other",
        source: "Usage: /browser clear [all|cookies|storage|cache] (got '{other}')",
        ko: "사용법: /browser clear [all|cookies|storage|cache] ('{other}' 입력됨)",
    },
    Message {
        id: "state.msg.usage_browser_open_http_s_url_err",
        source: "Usage: /browser open <http(s)://url> · {err}",
        ko: "사용법: /browser open <http(s)://url> · {err}",
    },
    Message {
        id: "state.msg.usage_browser_open_url",
        source: "Usage: /browser open <url>",
        ko: "사용법: /browser open <url>",
    },
    Message {
        id: "state.msg.usage_browser_panel_open_url_state_tabs_back_forward_rel_f61095d",
        source: "Usage: /browser panel | open <url> | state | tabs | back | forward | reload | stop | find <query> | next | prev | console | network | emulate <preset|off> | clear [cookies|storage|cache] | shot [path] [--clip] | history | design <selector> [-- note] | annotations [remove <id>] | close",
        ko: "사용법: /browser panel | open <url> | state | tabs | back | forward | reload | stop | find <query> | next | prev | console | network | emulate <preset|off> | clear [cookies|storage|cache] | shot [path] [--clip] | history | design <selector> [-- note] | annotations [remove <id>] | close",
    },
    Message {
        id: "state.msg.usage_err",
        source: "{usage}: {err}",
        ko: "{usage}: {err}",
    },
    Message {
        id: "state.msg.usage_find_query",
        source: "Usage: /find <query>",
        ko: "사용법: /find <query>",
    },
    Message {
        id: "state.msg.usage_forge_checks_selector",
        source: "Usage: /forge checks <selector>",
        ko: "사용법: /forge checks <selector>",
    },
    Message {
        id: "state.msg.usage_forge_comment_text",
        source: "Usage: /forge comment <text>",
        ko: "사용법: /forge comment <text>",
    },
    Message {
        id: "state.msg.usage_forge_pr_view_selector",
        source: "Usage: /forge pr-view <selector>",
        ko: "사용법: /forge pr-view <selector>",
    },
    Message {
        id: "state.msg.usage_format_on_save_on_off",
        source: "Usage: /format-on-save [on|off]",
        ko: "사용법: /format-on-save [on|off]",
    },
    Message {
        id: "state.msg.usage_grep_query",
        source: "Usage: /grep <query>",
        ko: "사용법: /grep <query>",
    },
    Message {
        id: "state.msg.usage_layout_reset",
        source: "Usage: /layout reset",
        ko: "사용법: /layout reset",
    },
    Message {
        id: "state.msg.usage_rewind_files_n",
        source: "Usage: /rewind files [n]",
        ko: "사용법: /rewind files [n]",
    },
    Message {
        id: "state.msg.usage_rewind_n_restore_files_n_confirm_cancel",
        source: "Usage: /rewind [n|restore|files [n]|confirm|cancel]",
        ko: "사용법: /rewind [n|restore|files [n]|confirm|cancel]",
    },
    Message {
        id: "state.msg.usage_search_query",
        source: "Usage: search <query>",
        ko: "사용법: search <query>",
    },
    Message {
        id: "state.msg.usage_spawn_role_prompt",
        source: "Usage: /spawn <role> <prompt>",
        ko: "사용법: /spawn <role> <prompt>",
    },
    Message {
        id: "state.msg.usage_split_on_off_vertical_horizontal_axis",
        source: "Usage: /split [on|off|vertical|horizontal|axis]",
        ko: "사용법: /split [on|off|vertical|horizontal|axis]",
    },
    Message {
        id: "state.msg.usage_terminal_restart_close_clear_reset_rename_title_cw_16e11d1",
        source: "Usage: /terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab new|close]",
        ko: "사용법: /terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab new|close]",
    },
    Message {
        id: "state.msg.usage_theme_dark_light",
        source: "Usage: /theme [dark|light]",
        ko: "사용법: /theme [dark|light]",
    },
    Message {
        id: "state.msg.usage_usage",
        source: "Usage: {usage}",
        ko: "사용법: {usage}",
    },
    Message {
        id: "state.msg.usage_usage_quote_a_path_that_contains_spaces",
        source: "Usage: {usage} (quote a path that contains spaces)",
        ko: "사용법: {usage} (공백이 있는 경로는 따옴표로 감싸세요)",
    },
    Message {
        id: "state.msg.usage_vim_on_off",
        source: "Usage: /vim [on|off]",
        ko: "사용법: /vim [on|off]",
    },
    Message {
        id: "state.msg.verb_automation_id",
        source: "{verb} automation {id}",
        ko: "자동화 {id} {verb}",
    },
    Message {
        id: "state.msg.viewer",
        source: "Viewer",
        ko: "뷰어",
    },
    Message {
        id: "state.msg.viewing_arg0",
        source: "Viewing {arg0}",
        ko: "{arg0} 보는 중",
    },
    Message {
        id: "state.msg.viewing_path",
        source: "Viewing {path}",
        ko: "{path} 보는 중",
    },
    Message {
        id: "state.msg.watching_tail",
        source: "Watching {tail}",
        ko: "{tail} 감시 중",
    },
    Message {
        id: "state.msg.went_back",
        source: "Went back",
        ko: "뒤로 이동했습니다",
    },
    Message {
        id: "state.msg.went_forward",
        source: "Went forward",
        ko: "앞으로 이동했습니다",
    },
    Message {
        id: "state.msg.what_failed_arg0",
        source: "{what} failed · {arg0}",
        ko: "{what} 실패 · {arg0}",
    },
    Message {
        id: "state.msg.window_translucency_off",
        source: "Window translucency off",
        ko: "창 투명도 꺼짐",
    },
    Message {
        id: "state.msg.window_translucency_on",
        source: "Window translucency on",
        ko: "창 투명도 켜짐",
    },
    Message {
        id: "state.msg.workspace_archived",
        source: "Workspace archived",
        ko: "워크스페이스 보관됨",
    },
    Message {
        id: "state.msg.workspace_arg0",
        source: "Workspace: {arg0}",
        ko: "워크스페이스: {arg0}",
    },
    Message {
        id: "state.msg.workspace_awake",
        source: "Workspace awake",
        ko: "워크스페이스 깨어 있음",
    },
    Message {
        id: "state.msg.workspace_changed_nothing_was_deleted",
        source: "Workspace changed; nothing was deleted",
        ko: "워크스페이스 변경됨; 아무것도 삭제되지 않았습니다",
    },
    Message {
        id: "state.msg.workspace_changed_rel_was_not_duplicated",
        source: "Workspace changed; {rel} was not duplicated",
        ko: "워크스페이스 변경됨; {rel, josa, 을, 를} 복제하지 않았습니다",
    },
    Message {
        id: "state.msg.workspace_changed_target_was_not_deleted",
        source: "Workspace changed; {target} was not deleted",
        ko: "워크스페이스 변경됨; {target, josa, 을, 를} 삭제하지 않았습니다",
    },
    Message {
        id: "state.msg.workspace_hooks_are_no_longer_trusted",
        source: "Workspace hooks are no longer trusted",
        ko: "워크스페이스 훅 신뢰를 해제했습니다",
    },
    Message {
        id: "state.msg.workspace_hooks_need_approval_hooks_trust",
        source: "Workspace hooks need approval · /hooks trust",
        ko: "워크스페이스 훅에 승인이 필요합니다 · /hooks trust",
    },
    Message {
        id: "state.msg.workspace_hooks_trusted_they_run_on_the_events_they_name",
        source: "Workspace hooks trusted · they run on the events they name",
        ko: "워크스페이스 훅을 신뢰함 · 지정된 이벤트에서 실행됩니다",
    },
    Message {
        id: "state.msg.workspace_is_unavailable_err",
        source: "workspace is unavailable: {err}",
        ko: "워크스페이스를 사용할 수 없습니다: {err}",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_are_no_longer_trusted",
        source: "Workspace MCP servers are no longer trusted",
        ko: "워크스페이스 MCP 서버 신뢰를 해제했습니다",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_need_approval_mcp_trust",
        source: "Workspace MCP servers need approval · /mcp trust",
        ko: "워크스페이스 MCP 서버에 승인이 필요합니다 · /mcp trust",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_trusted_they_start_when_a_tool_needs_them",
        source: "Workspace MCP servers trusted · they start when a tool needs them",
        ko: "워크스페이스 MCP 서버를 신뢰함 · 도구가 필요할 때 시작합니다",
    },
    Message {
        id: "state.msg.workspace_moved_since_the_checkpoint_refusing_to_restore",
        source: "workspace moved since the checkpoint; refusing to restore",
        ko: "체크포인트 이후 워크스페이스가 이동됨; 복원을 거부합니다",
    },
    Message {
        id: "state.msg.workspace_muted_path",
        source: "Workspace muted · {path}",
        ko: "워크스페이스 알림 끔 · {path}",
    },
    Message {
        id: "state.msg.workspace_name_reset",
        source: "Workspace name reset",
        ko: "워크스페이스 이름을 초기화했습니다",
    },
    Message {
        id: "state.msg.workspace_not_found_arg0",
        source: "Workspace not found: {arg0}",
        ko: "워크스페이스를 찾을 수 없습니다: {arg0}",
    },
    Message {
        id: "state.msg.workspace_not_found_path",
        source: "Workspace not found: {path}",
        ko: "워크스페이스를 찾을 수 없습니다: {path}",
    },
    Message {
        id: "state.msg.workspace_renamed_to_title",
        source: "Workspace renamed to {title}",
        ko: "워크스페이스 이름을 {title, josa, 으로, 로} 바꿨습니다",
    },
    Message {
        id: "state.msg.workspace_restored",
        source: "Workspace restored",
        ko: "워크스페이스 복원됨",
    },
    Message {
        id: "state.msg.workspace_sleeping",
        source: "Workspace sleeping",
        ko: "워크스페이스 절전 중",
    },
    Message {
        id: "state.msg.workspace_trust_forgotten",
        source: "Workspace trust forgotten",
        ko: "워크스페이스 신뢰를 해제했습니다",
    },
    Message {
        id: "state.msg.workspace_unavailable",
        source: "Workspace unavailable",
        ko: "워크스페이스를 사용할 수 없습니다",
    },
    Message {
        id: "state.msg.workspace_unmuted_path",
        source: "Workspace unmuted · {path}",
        ko: "워크스페이스 알림 다시 켬 · {path}",
    },
    Message {
        id: "state.msg.workspace_workspace_is_archived_restore_it_to_run_this_a_6cf8b63",
        source: "workspace {workspace} is archived; restore it to run this automation",
        ko: "워크스페이스 {workspace, josa, 이, 가} 보관됨; 자동화를 실행하려면 복원하세요",
    },
    Message {
        id: "state.msg.workspace_workspace_is_sleeping_wake_it_to_run_this_automation",
        source: "workspace {workspace} is sleeping; wake it to run this automation",
        ko: "워크스페이스 {workspace, josa, 이, 가} 절전 중입니다; 자동화를 실행하려면 깨우세요",
    },
    Message {
        id: "state.msg.worktree_name_branch",
        source: "Worktree {name} · {branch}",
        ko: "워크트리 {name} · {branch}",
    },
    Message {
        id: "state.msg.write_the_note_first",
        source: "Write the note first",
        ko: "먼저 노트를 쓰세요",
    },
    Message {
        id: "state.msg.written",
        source: "written",
        ko: "기록됨",
    },
    Message {
        id: "state.msg.zoom_arg0",
        source: "Zoom {arg0}%",
        ko: "확대 {arg0}%",
    },
    Message {
        id: "state.prefs.copy_on_select_off",
        source: "Terminal copy on select off",
        ko: "터미널 선택 시 복사 꺼짐",
    },
    Message {
        id: "state.prefs.copy_on_select_on",
        source: "Terminal copy on select on",
        ko: "터미널 선택 시 복사 켜짐",
    },
    Message {
        id: "state.prefs.density",
        source: "Density: {value}",
        ko: "밀도: {value}",
    },
    Message {
        id: "state.prefs.density.comfortable",
        source: "Comfortable",
        ko: "여유",
    },
    Message {
        id: "state.prefs.density.compact",
        source: "Compact",
        ko: "조밀",
    },
    Message {
        id: "state.prefs.editor_font",
        source: "Editor font size: {size} px",
        ko: "편집기 글꼴 크기: {size} px",
    },
    Message {
        id: "state.prefs.indent_auto",
        source: "Default indent: by language",
        ko: "기본 들여쓰기: 언어별",
    },
    Message {
        id: "state.prefs.indent_width",
        source: "Default indent: {n} spaces (applies to files opened next)",
        ko: "기본 들여쓰기: {n}칸 (다음에 여는 파일부터 적용)",
    },
    Message {
        id: "state.prefs.save_failed",
        source: "Could not save preferences: {err}",
        ko: "설정을 저장하지 못했습니다: {err}",
    },
    Message {
        id: "state.prefs.scrollback",
        source: "Terminal scrollback: {n} rows",
        ko: "터미널 스크롤백: {n}행",
    },
    Message {
        id: "state.prefs.shell_custom",
        source: "Terminal shell: {shell} (applies to the next terminal)",
        ko: "터미널 셸: {shell} (다음 터미널부터 적용)",
    },
    Message {
        id: "state.prefs.shell_default",
        source: "Terminal shell: account default (applies to the next terminal)",
        ko: "터미널 셸: 계정 기본값 (다음 터미널부터 적용)",
    },
    Message {
        id: "state.prefs.shell_missing",
        source: "Shell not found: {shell}",
        ko: "셸을 찾을 수 없습니다: {shell}",
    },
    Message {
        id: "state.prefs.sounds_off",
        source: "Notification sounds off",
        ko: "알림 소리 꺼짐",
    },
    Message {
        id: "state.prefs.sounds_on",
        source: "Notification sounds on",
        ko: "알림 소리 켜짐",
    },
    Message {
        id: "state.prefs.terminal_font",
        source: "Terminal font size: {size} px",
        ko: "터미널 글꼴 크기: {size} px",
    },
    Message {
        id: "state.prefs.word_wrap_off",
        source: "Word wrap off",
        ko: "줄 바꿈 꺼짐",
    },
    Message {
        id: "state.prefs.word_wrap_on",
        source: "Word wrap on",
        ko: "줄 바꿈 켜짐",
    },
    Message {
        id: "state.settings.approvals",
        source: "Approvals: {value}",
        ko: "승인: {value}",
    },
    Message {
        id: "state.settings.effort",
        source: "Effort: {value}",
        ko: "추론 강도: {value}",
    },
    Message {
        id: "state.settings.effort_unsupported",
        source: "Effort {value} is not supported by {model}",
        ko: "{model, josa, 은, 는} 추론 강도 {value, josa, 을, 를} 지원하지 않습니다",
    },
    Message {
        id: "state.settings.format_on_save_off",
        source: "Format on save off",
        ko: "저장 시 포맷 꺼짐",
    },
    Message {
        id: "state.settings.format_on_save_on",
        source: "Format on save on",
        ko: "저장 시 포맷 켜짐",
    },
    Message {
        id: "state.settings.keep_awake",
        source: "Keep awake: {value}",
        ko: "깨어 있기: {value}",
    },
    Message {
        id: "state.settings.mode",
        source: "Mode: {value}",
        ko: "모드: {value}",
    },
    Message {
        id: "state.settings.model_selected",
        source: "{provider} · {model}",
        ko: "{provider} · {model}",
    },
    Message {
        id: "state.settings.notifications_off",
        source: "Notifications off",
        ko: "알림 꺼짐",
    },
    Message {
        id: "state.settings.notifications_on",
        source: "Notifications on",
        ko: "알림 켜짐",
    },
    Message {
        id: "state.settings.open_privacy_settings_failed",
        source: "Could not open system privacy settings.",
        ko: "시스템 개인정보 설정을 열지 못했습니다.",
    },
    Message {
        id: "state.settings.theme_dark",
        source: "Theme: dark",
        ko: "테마: 다크",
    },
    Message {
        id: "state.settings.theme_light",
        source: "Theme: light",
        ko: "테마: 라이트",
    },
    Message {
        id: "state.settings.unavailable",
        source: "Unavailable: {provider} · {note}",
        ko: "사용 불가: {provider} · {note}",
    },
    Message {
        id: "state.settings.unknown_model",
        source: "Unknown model: {provider}/{model}",
        ko: "알 수 없는 모델: {provider}/{model}",
    },
    Message {
        id: "state.settings.vim_off",
        source: "Vim mode off",
        ko: "Vim 모드 꺼짐",
    },
    Message {
        id: "state.settings.vim_on",
        source: "Vim mode on",
        ko: "Vim 모드 켜짐",
    },
    Message {
        id: "state.settings.workspace_muted",
        source: "Workspace muted",
        ko: "워크스페이스 알림 끔",
    },
    Message {
        id: "state.settings.workspace_unmuted",
        source: "Workspace unmuted",
        ko: "워크스페이스 알림 다시 켬",
    },
    Message {
        id: "state.status.card.agents_running",
        source: "Agents running",
        ko: "에이전트 실행 중",
    },
    Message {
        id: "state.status.card.thinking",
        source: "Thinking",
        ko: "생각 중",
    },
    Message {
        id: "state.status.card.waiting",
        source: "Waiting for approval",
        ko: "승인 대기",
    },
    Message {
        id: "state.status.card.working",
        source: "Working",
        ko: "작업 중",
    },
    Message {
        id: "state.status.clipboard_kept",
        source: "Clipboard unavailable; selection kept",
        ko: "클립보드를 쓸 수 없어 선택을 유지했습니다",
    },
    Message {
        id: "state.status.copied_selection",
        source: "Copied selection",
        ko: "선택 항목을 복사했습니다",
    },
    Message {
        id: "state.status.copy_failed",
        source: "Copy failed: clipboard unavailable",
        ko: "복사 실패: 클립보드를 쓸 수 없습니다",
    },
    Message {
        id: "state.status.indexing",
        source: "Indexing…",
        ko: "색인 중…",
    },
    Message {
        id: "state.status.not_signed_in",
        source: "{agent} is not signed in. Check the API key, then send your message again.",
        ko: "{agent}에 로그인되어 있지 않습니다. API 키를 확인한 뒤 메시지를 다시 보내세요.",
    },
    Message {
        id: "state.status.nothing_to_redo",
        source: "Nothing to redo",
        ko: "다시 실행할 내용이 없습니다",
    },
    Message {
        id: "state.status.nothing_to_undo",
        source: "Nothing to undo",
        ko: "되돌릴 내용이 없습니다",
    },
    Message {
        id: "state.status.rate_limited",
        source: "{agent} is rate-limited. Wait a little and send your message again.",
        ko: "{agent}의 요청 한도에 도달했습니다. 잠시 기다린 뒤 메시지를 다시 보내세요.",
    },
    Message {
        id: "state.status.ready",
        source: "Ready",
        ko: "준비됨",
    },
    Message {
        id: "state.status.response_failed",
        source: "{agent} couldn't finish this response: {detail}.",
        ko: "{agent, josa, 이, 가} 이 응답을 끝내지 못했습니다: {detail}.",
    },
    Message {
        id: "state.status.service_busy",
        source: "{agent} couldn't respond because the service is busy. Pick another model, or wait a little and send again.",
        ko: "{agent, josa, 이, 가} 서버가 바빠 응답하지 못했습니다. 다른 모델을 고르거나 잠시 후 다시 보내세요.",
    },
    Message {
        id: "state.status.undone",
        source: "Undone",
        ko: "되돌림",
    },
    Message {
        id: "state.status.usage_limit",
        source: "{agent} hit its usage limit. Check billing, then send your message again.",
        ko: "{agent}의 사용 한도에 도달했습니다. 결제 정보를 확인한 뒤 메시지를 다시 보내세요.",
    },
    Message {
        id: "state.status.working",
        source: "Working… {label}",
        ko: "작업 중… {label}",
    },
    Message {
        id: "state.tour.off",
        source: "The product tour is turned off in Settings → Experimental.",
        ko: "둘러보기가 설정 → 실험 기능에서 꺼져 있습니다.",
    },
    Message {
        id: "state.window.already_open",
        source: "{workspace} is already open in another Lumen window; bringing that window forward.",
        ko: "{workspace, josa, 은, 는} 다른 Lumen 창에서 이미 열려 있어 그 창을 앞으로 가져옵니다.",
    },
    Message {
        id: "state.window.brought_forward",
        source: "Brought the other window forward.",
        ko: "다른 창을 앞으로 가져왔습니다.",
    },
    Message {
        id: "state.window.focus_failed",
        source: "Could not focus that window: {err}.",
        ko: "해당 창에 포커스를 주지 못했습니다: {err}.",
    },
    Message {
        id: "state.window.move_failed",
        source: "Could not move the workspace: {err}.",
        ko: "워크스페이스를 옮기지 못했습니다: {err}.",
    },
    Message {
        id: "state.window.moved",
        source: "Moved {workspace} to a new window (process {pid}).",
        ko: "{workspace, josa, 을, 를} 새 창으로 옮겼습니다(프로세스 {pid}).",
    },
    Message {
        id: "state.window.multi_off",
        source: "Multiple windows are turned off in Settings → Experimental.",
        ko: "여러 창 기능이 설정 → 실험 기능에서 꺼져 있습니다.",
    },
    Message {
        id: "state.window.no_free_workspace",
        source: "Every open workspace already has a window; close one or pick another folder first.",
        ko: "열린 모든 워크스페이스에 이미 창이 있습니다. 하나를 닫거나 다른 폴더를 먼저 고르세요.",
    },
    Message {
        id: "state.window.open_failed",
        source: "Could not open a new window: {err}.",
        ko: "새 창을 열지 못했습니다: {err}.",
    },
    Message {
        id: "state.window.opened",
        source: "Opened {workspace} in a new window (process {pid}).",
        ko: "{workspace, josa, 을, 를} 새 창에서 열었습니다(프로세스 {pid}).",
    },
    Message {
        id: "stats.by_model",
        source: "By model",
        ko: "모델별",
    },
    Message {
        id: "stats.by_session",
        source: "By session",
        ko: "세션별",
    },
    Message {
        id: "stats.cost",
        source: "Cost",
        ko: "비용",
    },
    Message {
        id: "stats.cost_peak",
        source: "peak ${value}",
        ko: "최대 ${value}",
    },
    Message {
        id: "stats.cost_per_day",
        source: "Cost per day",
        ko: "일별 비용",
    },
    Message {
        id: "stats.empty_detail",
        source: "Send a message and the turn's tokens and cost appear here by day, model and session.",
        ko: "메시지를 보내면 턴의 토큰과 비용이 일별, 모델별, 세션별로 여기에 나타납니다.",
    },
    Message {
        id: "stats.empty_title",
        source: "No usage recorded yet",
        ko: "아직 기록된 사용량이 없습니다",
    },
    Message {
        id: "stats.error_count",
        source: "{n, plural, one {# error} other {# errors}}",
        ko: "오류 {n}개",
    },
    Message {
        id: "stats.export_csv",
        source: "Export CSV",
        ko: "CSV 내보내기",
    },
    Message {
        id: "stats.legend.cache_read",
        source: "Cache read",
        ko: "캐시 읽기",
    },
    Message {
        id: "stats.legend.input",
        source: "Input",
        ko: "입력",
    },
    Message {
        id: "stats.legend.output",
        source: "Output",
        ko: "출력",
    },
    Message {
        id: "stats.model_count",
        source: "{n, plural, one {# model} other {# models}}",
        ko: "모델 {n}개",
    },
    Message {
        id: "stats.model_none",
        source: "No model usage in this range.",
        ko: "이 범위에 모델 사용량이 없습니다.",
    },
    Message {
        id: "stats.model_usage",
        source: "in {input} · out {output} · cached {cached} · {turns} turns",
        ko: "입력 {input} · 출력 {output} · 캐시 {cached} · {turns}턴",
    },
    Message {
        id: "stats.no_turns",
        source: "No turns in range",
        ko: "범위에 턴이 없습니다",
    },
    Message {
        id: "stats.range",
        source: "Range: {label}",
        ko: "기간: {label}",
    },
    Message {
        id: "stats.range_to",
        source: "{first} to {last}",
        ko: "{first} ~ {last}",
    },
    Message {
        id: "stats.session_usage",
        source: "in {input} · out {output} · cached {cached}",
        ko: "입력 {input} · 출력 {output} · 캐시 {cached}",
    },
    Message {
        id: "stats.sessions",
        source: "Sessions",
        ko: "세션",
    },
    Message {
        id: "stats.sessions_none",
        source: "No sessions in this range.",
        ko: "이 범위에 세션이 없습니다.",
    },
    Message {
        id: "stats.shown_n",
        source: "{n} shown",
        ko: "{n}개 표시",
    },
    Message {
        id: "stats.tok",
        source: "{value} tok",
        ko: "{value} tok",
    },
    Message {
        id: "stats.tokens",
        source: "Tokens",
        ko: "토큰",
    },
    Message {
        id: "stats.tokens_peak",
        source: "peak {value}",
        ko: "최대 {value}",
    },
    Message {
        id: "stats.tokens_per_day",
        source: "Tokens per day",
        ko: "일별 토큰",
    },
    Message {
        id: "stats.tokens_per_day_detail",
        source: "Input + output + cached tokens per UTC day.",
        ko: "UTC 일별 입력 + 출력 + 캐시 토큰입니다.",
    },
    Message {
        id: "stats.turns",
        source: "Turns",
        ko: "턴",
    },
    Message {
        id: "stats.turns_summary",
        source: "{turns, plural, one {# turn} other {# turns}} · {tokens} · ${cost}",
        ko: "{turns}턴 · {tokens} · ${cost}",
    },
    Message {
        id: "stats.untitled",
        source: "Untitled session",
        ko: "제목 없는 세션",
    },
    Message {
        id: "stats.usd_note",
        source: "USD reported by the provider (or its model price table).",
        ko: "제공자(또는 모델 가격표)가 보고한 USD 금액입니다.",
    },
    Message {
        id: "tab.browser",
        source: "Browser",
        ko: "브라우저",
    },
    Message {
        id: "tab.diff",
        source: "Diff",
        ko: "diff",
    },
    Message {
        id: "tab.diff_of",
        source: "{name} (diff)",
        ko: "{name} (diff)",
    },
    Message {
        id: "tab.inbox",
        source: "Inbox",
        ko: "받은 알림",
    },
    Message {
        id: "tab.pull_request",
        source: "Pull Request",
        ko: "풀 리퀘스트",
    },
    Message {
        id: "tab.settings",
        source: "Settings",
        ko: "설정",
    },
    Message {
        id: "tab.tasks",
        source: "Tasks",
        ko: "작업",
    },
    Message {
        id: "tab.terminal",
        source: "Terminal",
        ko: "터미널",
    },
    Message {
        id: "terminal.back_to_chat",
        source: "Back to chat",
        ko: "채팅으로 돌아가기",
    },
    Message {
        id: "terminal.bell_aria",
        source: "Terminal bell",
        ko: "터미널 벨",
    },
    Message {
        id: "terminal.broadcast",
        source: "Broadcast",
        ko: "동시 입력",
    },
    Message {
        id: "terminal.broadcast_aria",
        source: "Broadcast input to selected panes",
        ko: "선택한 창에 입력 동시 전송",
    },
    Message {
        id: "terminal.close_find",
        source: "Close find",
        ko: "찾기 닫기",
    },
    Message {
        id: "terminal.close_split",
        source: "Close split",
        ko: "분할 닫기",
    },
    Message {
        id: "terminal.close_tab",
        source: "Close terminal tab",
        ko: "터미널 탭 닫기",
    },
    Message {
        id: "terminal.command_aria",
        source: "Command {label}",
        ko: "명령 {label}",
    },
    Message {
        id: "terminal.copy_output",
        source: "Copy terminal output",
        ko: "터미널 출력 복사",
    },
    Message {
        id: "terminal.exit_badge",
        source: "exit {n}",
        ko: "종료 {n}",
    },
    Message {
        id: "terminal.exited",
        source: "exited",
        ko: "종료됨",
    },
    Message {
        id: "terminal.find",
        source: "Find",
        ko: "찾기",
    },
    Message {
        id: "terminal.find_in_terminal",
        source: "Find in terminal",
        ko: "터미널에서 찾기",
    },
    Message {
        id: "terminal.floating_close",
        source: "Close floating terminal",
        ko: "플로팅 터미널 닫기",
    },
    Message {
        id: "terminal.floating_drag_aria",
        source: "Move floating terminal",
        ko: "플로팅 터미널 이동",
    },
    Message {
        id: "terminal.floating_maximize",
        source: "Maximize floating terminal",
        ko: "플로팅 터미널 최대화",
    },
    Message {
        id: "terminal.floating_minimize",
        source: "Minimize floating terminal",
        ko: "플로팅 터미널 최소화",
    },
    Message {
        id: "terminal.floating_minimized",
        source: "Floating terminal minimized",
        ko: "플로팅 터미널을 최소화했습니다",
    },
    Message {
        id: "terminal.floating_opened",
        source: "Floating terminal opened",
        ko: "플로팅 터미널을 열었습니다",
    },
    Message {
        id: "terminal.floating_resize",
        source: "Resize floating terminal",
        ko: "플로팅 터미널 크기 조절",
    },
    Message {
        id: "terminal.floating_restore",
        source: "Restore floating terminal",
        ko: "플로팅 터미널 복원",
    },
    Message {
        id: "terminal.floating_split_unavailable",
        source: "Close the floating terminal before splitting it",
        ko: "플로팅 터미널을 분할하려면 먼저 닫으세요",
    },
    Message {
        id: "terminal.floating_title",
        source: "Floating terminal",
        ko: "플로팅 터미널",
    },
    Message {
        id: "terminal.floating_toggle_aria",
        source: "Toggle floating terminal",
        ko: "플로팅 터미널 전환",
    },
    Message {
        id: "terminal.focus",
        source: "Focus terminal",
        ko: "터미널 포커스",
    },
    Message {
        id: "terminal.hint.split_full",
        source: "Terminal split · {key}F finds · {key}C copies a selection or sends Ctrl-C · {key}W closes the pane",
        ko: "터미널 분할 · {key}F 찾기 · {key}C 선택 영역 복사 또는 Ctrl-C 전송 · {key}W 창 닫기",
    },
    Message {
        id: "terminal.hint.split_short",
        source: "{key}F find · {key}C copy/Ctrl-C · {key}W close",
        ko: "{key}F 찾기 · {key}C 복사/Ctrl-C · {key}W 닫기",
    },
    Message {
        id: "terminal.hint.terminal_full",
        source: "{key}F finds · {key}C copies a selection or sends Ctrl-C · {key}. sends Ctrl-C · {key}W closes the terminal",
        ko: "{key}F 찾기 · {key}C 선택 영역 복사 또는 Ctrl-C 전송 · {key}. Ctrl-C 전송 · {key}W 터미널 닫기",
    },
    Message {
        id: "terminal.hint.terminal_short",
        source: "{key}F find · {key}C copy · {key}W close",
        ko: "{key}F 찾기 · {key}C 복사 · {key}W 닫기",
    },
    Message {
        id: "terminal.history.empty",
        source: "No matching commands",
        ko: "일치하는 명령 없음",
    },
    Message {
        id: "terminal.history.filter_aria",
        source: "Filter command history",
        ko: "명령 기록 필터",
    },
    Message {
        id: "terminal.history.filter_placeholder",
        source: "Filter commands",
        ko: "명령 필터",
    },
    Message {
        id: "terminal.history.found",
        source: "{n} found",
        ko: "{n}개 찾음",
    },
    Message {
        id: "terminal.history.title",
        source: "Command history",
        ko: "명령 기록",
    },
    Message {
        id: "terminal.jump_bottom",
        source: "Jump to bottom",
        ko: "맨 아래로 이동",
    },
    Message {
        id: "terminal.match_case",
        source: "Match case",
        ko: "대소문자 구분",
    },
    Message {
        id: "terminal.more",
        source: "More terminal actions",
        ko: "터미널 작업 더 보기",
    },
    Message {
        id: "terminal.new_tab",
        source: "New terminal tab",
        ko: "새 터미널 탭",
    },
    Message {
        id: "terminal.next_match",
        source: "Next match",
        ko: "다음 일치 항목",
    },
    Message {
        id: "terminal.no_integration",
        source: "No integration",
        ko: "통합 없음",
    },
    Message {
        id: "terminal.not_started",
        source: "Terminal not started. Press Restart or use /terminal.",
        ko: "터미널이 시작되지 않았습니다. 다시 시작을 누르거나 /terminal을 사용하세요.",
    },
    Message {
        id: "terminal.output_aria",
        source: "Terminal output",
        ko: "터미널 출력",
    },
    Message {
        id: "terminal.paste.aria",
        source: "Confirm multi-line paste",
        ko: "여러 줄 붙여넣기 확인",
    },
    Message {
        id: "terminal.paste.confirm",
        source: "Paste",
        ko: "붙여넣기",
    },
    Message {
        id: "terminal.paste.only_breaks",
        source: "The clipboard holds only line breaks.",
        ko: "클립보드에 줄바꿈만 들어 있습니다.",
    },
    Message {
        id: "terminal.paste.title",
        source: "Paste {n} lines into the terminal?",
        ko: "터미널에 {n}줄을 붙여넣을까요?",
    },
    Message {
        id: "terminal.paste.truncated",
        source: "… preview truncated",
        ko: "… 미리보기 일부만 표시",
    },
    Message {
        id: "terminal.prev_match",
        source: "Previous match",
        ko: "이전 일치 항목",
    },
    Message {
        id: "terminal.process_exited",
        source: "Process {how} · Enter restarts · Esc returns to chat",
        ko: "프로세스 {how} · Enter로 다시 시작 · Esc로 채팅 복귀",
    },
    Message {
        id: "terminal.rename_placeholder",
        source: "Terminal title",
        ko: "터미널 제목",
    },
    Message {
        id: "terminal.rename_title_aria",
        source: "Rename terminal",
        ko: "터미널 이름 변경",
    },
    Message {
        id: "terminal.restart",
        source: "Restart",
        ko: "다시 시작",
    },
    Message {
        id: "terminal.restart_aria",
        source: "Restart terminal",
        ko: "터미널 다시 시작",
    },
    Message {
        id: "terminal.rows_below",
        source: "{n} rows below",
        ko: "아래 {n}행",
    },
    Message {
        id: "terminal.scrollback_aria",
        source: "Terminal scrollback position",
        ko: "터미널 스크롤백 위치",
    },
    Message {
        id: "terminal.search.all_tabs",
        source: "All tabs",
        ko: "모든 탭",
    },
    Message {
        id: "terminal.search.all_tabs_aria",
        source: "Search every terminal tab in the pane",
        ko: "창의 모든 터미널 탭에서 검색",
    },
    Message {
        id: "terminal.search_aria",
        source: "Terminal search",
        ko: "터미널 검색",
    },
    Message {
        id: "terminal.shell_integration",
        source: "Shell integration",
        ko: "셸 통합",
    },
    Message {
        id: "terminal.split_down",
        source: "Split terminal down",
        ko: "터미널 아래로 분할",
    },
    Message {
        id: "terminal.split_right",
        source: "Split terminal right",
        ko: "터미널 오른쪽으로 분할",
    },
    Message {
        id: "terminal.tab_aria",
        source: "Terminal tab: {title}",
        ko: "터미널 탭: {title}",
    },
    Message {
        id: "terminal.title",
        source: "Terminal",
        ko: "터미널",
    },
    Message {
        id: "terminal.unavailable",
        source: "Terminal unavailable: {error}",
        ko: "터미널 사용 불가: {error}",
    },
    Message {
        id: "terminal.use_regex",
        source: "Use regular expression",
        ko: "정규식 사용",
    },
    Message {
        id: "time.days_ago",
        source: "{n, plural, one {1 day ago} other {# days ago}}",
        ko: "{n}일 전",
    },
    Message {
        id: "time.hours_ago",
        source: "{n, plural, one {1 hour ago} other {# hours ago}}",
        ko: "{n}시간 전",
    },
    Message {
        id: "time.in_days",
        source: "{n, plural, one {in 1 day} other {in # days}}",
        ko: "{n}일 후",
    },
    Message {
        id: "time.in_hours",
        source: "{n, plural, one {in 1 hour} other {in # hours}}",
        ko: "{n}시간 후",
    },
    Message {
        id: "time.in_minutes",
        source: "{n, plural, one {in 1 minute} other {in # minutes}}",
        ko: "{n}분 후",
    },
    Message {
        id: "time.in_moments",
        source: "in a moment",
        ko: "곧",
    },
    Message {
        id: "time.in_months",
        source: "{n, plural, one {in 1 month} other {in # months}}",
        ko: "{n}개월 후",
    },
    Message {
        id: "time.in_years",
        source: "{n, plural, one {in 1 year} other {in # years}}",
        ko: "{n}년 후",
    },
    Message {
        id: "time.just_now",
        source: "just now",
        ko: "방금 전",
    },
    Message {
        id: "time.minutes_ago",
        source: "{n, plural, one {1 minute ago} other {# minutes ago}}",
        ko: "{n}분 전",
    },
    Message {
        id: "time.months_ago",
        source: "{n, plural, one {1 month ago} other {# months ago}}",
        ko: "{n}개월 전",
    },
    Message {
        id: "time.years_ago",
        source: "{n, plural, one {1 year ago} other {# years ago}}",
        ko: "{n}년 전",
    },
    Message {
        id: "time.yesterday_at",
        source: "Yesterday {time}",
        ko: "어제 {time}",
    },
    Message {
        id: "toast.approve",
        source: "Approve",
        ko: "승인",
    },
    Message {
        id: "toast.card_aria",
        source: "{kind}: {title}",
        ko: "{kind}: {title}",
    },
    Message {
        id: "toast.dismiss",
        source: "Dismiss",
        ko: "닫기",
    },
    Message {
        id: "toast.more",
        source: "{n, plural, one {# more in Inbox} other {# more in Inbox}}",
        ko: "받은편지함에 {n}개 더 있음",
    },
    Message {
        id: "toast.notifications",
        source: "Notifications",
        ko: "알림",
    },
    Message {
        id: "toast.open",
        source: "Open",
        ko: "열기",
    },
    Message {
        id: "todo.completed",
        source: "completed",
        ko: "완료",
    },
    Message {
        id: "todo.header",
        source: "Plan · {done}/{total} done",
        ko: "계획 · {done}/{total} 완료",
    },
    Message {
        id: "todo.in_progress",
        source: "in progress",
        ko: "진행 중",
    },
    Message {
        id: "todo.list",
        source: "Todo list",
        ko: "할 일 목록",
    },
    Message {
        id: "todo.more",
        source: "+{n} more",
        ko: "+{n}개 더",
    },
    Message {
        id: "todo.pending",
        source: "pending",
        ko: "대기",
    },
    Message {
        id: "todo.row_aria",
        source: "{status}: {text}",
        ko: "{status}: {text}",
    },
    Message {
        id: "tour.agents.body",
        source: "Start a session in the center pane, fork it, or launch scout, reviewer and worker agents in parallel; each reports back into the transcript and inbox.",
        ko: "가운데 창에서 세션을 시작하고 포크하거나 스카우트, 리뷰어, 워커 에이전트를 병렬로 실행하세요. 각 에이전트의 결과는 대화와 받은편지함에 기록됩니다.",
    },
    Message {
        id: "tour.agents.title",
        source: "Agents and parallel runs",
        ko: "에이전트와 병렬 실행",
    },
    Message {
        id: "tour.approvals.body",
        source: "Build mode asks before mutating tools run; review the exact diff or command in the approval card, or switch to Auto or Deny in Settings.",
        ko: "빌드 모드는 파일을 바꾸는 도구를 실행하기 전에 승인을 요청합니다. 승인 카드에서 실제 diff나 명령을 확인하거나 설정에서 자동 또는 거부로 바꾸세요.",
    },
    Message {
        id: "tour.approvals.title",
        source: "Approvals before changes",
        ko: "변경 전 승인",
    },
    Message {
        id: "tour.back",
        source: "Back",
        ko: "이전",
    },
    Message {
        id: "tour.browser.body",
        source: "Inspect pages in the browser pane, edit files beside the chat, and search or replace across the workspace with Mod+Shift+F.",
        ko: "브라우저 창에서 페이지를 확인하고 채팅 옆에서 파일을 편집하며 Mod+Shift+F로 워크스페이스 전체를 검색하거나 바꾸세요.",
    },
    Message {
        id: "tour.browser.title",
        source: "Live browser and editor",
        ko: "라이브 브라우저와 편집기",
    },
    Message {
        id: "tour.close",
        source: "Close tour",
        ko: "둘러보기 닫기",
    },
    Message {
        id: "tour.done",
        source: "Done",
        ko: "완료",
    },
    Message {
        id: "tour.next",
        source: "Next",
        ko: "다음",
    },
    Message {
        id: "tour.open_button",
        source: "Open tour",
        ko: "둘러보기 열기",
    },
    Message {
        id: "tour.show_again",
        source: "Show tour again",
        ko: "둘러보기 다시 보기",
    },
    Message {
        id: "tour.show_again_desc",
        source: "Replay the five-step tour of workspaces, agents, approvals, the terminal and the browser.",
        ko: "워크스페이스, 에이전트, 승인, 터미널, 브라우저를 다루는 다섯 단계 둘러보기를 다시 봅니다.",
    },
    Message {
        id: "tour.skip",
        source: "Skip tour",
        ko: "둘러보기 건너뛰기",
    },
    Message {
        id: "tour.step",
        source: "{current} of {total}",
        ko: "{current} / {total} 단계",
    },
    Message {
        id: "tour.subtitle",
        source: "Five places to start in Lumen.",
        ko: "Lumen의 주요 기능을 다섯 단계로 살펴봅니다.",
    },
    Message {
        id: "tour.terminal.body",
        source: "The dock hosts a real PTY with tabs, splits, search and saved quick commands; Mod+J jumps back to sessions from anywhere.",
        ko: "도크에는 탭, 분할, 검색, 저장된 빠른 명령을 지원하는 실제 PTY가 있습니다. 어디서든 Mod+J로 세션으로 돌아가세요.",
    },
    Message {
        id: "tour.terminal.title",
        source: "Terminal and quick commands",
        ko: "터미널과 빠른 명령",
    },
    Message {
        id: "tour.title",
        source: "Take the tour",
        ko: "둘러보기",
    },
    Message {
        id: "tour.workspaces.body",
        source: "Each worktree opens as a workspace with its own sessions, files, branch and status. Switch with the Jump palette, Mod+J.",
        ko: "각 워크트리는 세션, 파일, 브랜치, 상태를 따로 가진 워크스페이스로 열립니다. Mod+J 점프 팔레트로 전환하세요.",
    },
    Message {
        id: "tour.workspaces.title",
        source: "Workspaces and worktrees",
        ko: "워크스페이스와 워크트리",
    },
];

/// Look up one message by its stable id.
pub fn lookup(id: &str) -> Option<&'static Message> {
    CATALOG
        .binary_search_by(|message| message.id.cmp(id))
        .ok()
        .and_then(|index| CATALOG.get(index))
}
