//! Korean text of the Tasks, Quick commands, Browser, Artifacts and Skills panes.

/// The Korean text for a source string of those panes, if there is one.
pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        "Skills" => "스킬",
        "Artifacts" => "산출물",
        "Quick commands" => "빠른 명령",
        "Tasks" => "작업",
        "Browser" => "브라우저",
        // Tasks
        "Tasks page" => "작업 페이지",
        "Default task source" => "기본 작업 소스",
        "Where the Tasks page loads items from when it first opens." => {
            "작업 페이지를 처음 열 때 항목을 불러올 곳입니다."
        }
        "Default task type" => "기본 작업 유형",
        "Issues, pull requests or both." => "이슈, 풀 리퀘스트 또는 둘 다.",
        "Default task state" => "기본 작업 상태",
        "Open items only, or every state." => "열린 항목만, 또는 모든 상태.",
        "Issues and pull requests from GitHub, GitLab, Linear and Jira." => {
            "GitHub, GitLab, Linear, Jira의 이슈와 풀 리퀘스트입니다."
        }
        "Pull requests" => "풀 리퀘스트",
        "Merge method" => "병합 방식",
        "Strategy a pull request page starts on; the page can still change it." => {
            "풀 리퀘스트 페이지가 시작하는 방식입니다. 페이지에서 바꿀 수 있습니다."
        }
        "Merge commit" => "병합 커밋",
        "Squash" => "스쿼시",
        "Rebase" => "리베이스",
        "All" => "전체",
        "All types" => "모든 유형",
        "Issues" => "이슈",
        "PRs" => "PR",
        "Open" => "열기",
        "All states" => "모든 상태",
        // Browser
        "Address bar" => "주소 표시줄",
        "Search engine" => "검색 엔진",
        "Text typed in the address bar that is not a web address is searched with this engine." => {
            "주소 표시줄에 웹 주소가 아닌 글을 입력하면 이 검색 엔진으로 검색합니다."
        }
        "Home page" => "홈페이지",
        "Opened when the browser starts. Empty starts on a blank page." => {
            "브라우저를 시작할 때 엽니다. 비워 두면 빈 페이지로 시작합니다."
        }
        "Save" => "저장",
        "Stored data" => "저장된 데이터",
        "Clear browsing data" => "인터넷 사용 기록 삭제",
        "Removes cookies, cache or site storage from the browser Lumen drives." => {
            "Lumen이 제어하는 브라우저의 쿠키, 캐시, 사이트 저장소를 지웁니다."
        }
        "Cookies" => "쿠키",
        "Cache" => "캐시",
        "Everything" => "모두",
        // Artifacts
        "Artifacts page" => "산출물 페이지",
        "Open artifacts" => "산출물 열기",
        "Files the agent created or changed, collected from session transcripts." => {
            "에이전트가 만들거나 바꾼 파일을 세션 기록에서 모았습니다."
        }
        "Artifacts listed" => "표시할 산출물 수",
        "Most files listed; the newest sessions win." => {
            "표시할 최대 파일 수입니다. 최신 세션이 우선합니다."
        }
        "Preview size" => "미리보기 크기",
        "Most of a file the preview reads; larger files are cut off." => {
            "미리보기가 읽는 최대 크기입니다. 더 큰 파일은 잘립니다."
        }
        // Skills
        "Skills and commands" => "스킬과 명령",
        "Open skills" => "스킬 열기",
        "Create, edit and search them on the Skills page." => {
            "스킬 페이지에서 만들고, 편집하고, 검색합니다."
        }
        "No skills found" => "스킬 없음",
        "Nothing in .claude, .agents or .lumen for this workspace or your home folder." => {
            "이 워크스페이스와 홈 폴더의 .claude, .agents, .lumen에 아무것도 없습니다."
        }
        "More skills" => "스킬 더 보기",
        "Refresh" => "새로고침",
        "Disable" => "끄기",
        "Enable" => "켜기",
        "On" => "켜짐",
        "Off" => "꺼짐",
        "Skill" => "스킬",
        "Command" => "명령",
        "Shell command" => "셸 명령",
        "No saved commands" => "저장된 명령 없음",
        "Add one below to type it into the terminal in one press." => {
            "아래에서 추가하면 한 번에 터미널에 입력할 수 있습니다."
        }
        "No skills or commands found in .claude, .agents or .lumen for this workspace or your home folder." => {
            "이 워크스페이스와 홈 폴더의 .claude, .agents, .lumen에서 스킬이나 명령을 찾지 못했습니다."
        }
        "more on the Skills page." => "더 있습니다. 스킬 페이지에서 확인하세요.",
        // Quick commands
        "Saved commands" => "저장된 명령",
        "Nothing saved yet. Add a command below to type it into the terminal in one press." => {
            "저장된 명령이 없습니다. 아래에서 추가하면 한 번에 터미널에 입력할 수 있습니다."
        }
        "Run" => "실행",
        "Remove" => "삭제",
        "Add quick command" => "빠른 명령 추가",
        "Label" => "이름",
        "Shown in the list and the menu. Empty uses the command." => {
            "목록과 메뉴에 표시됩니다. 비우면 명령을 이름으로 씁니다."
        }
        "One line, typed into the active terminal." => "한 줄이며, 현재 터미널에 입력됩니다.",
        "Press Enter after typing" => "입력 후 Enter 누르기",
        "Run the command at once instead of leaving it on the prompt." => {
            "프롬프트에 남기지 않고 바로 실행합니다."
        }
        "Save command" => "명령 저장",
        "Adds it to the list above." => "위 목록에 추가합니다.",
        "Add" => "추가",
        "Run tests" => "테스트 실행",
        // Git
        "min" => "분",
        "Remote" => "원격",
        "New worktrees" => "새 워크트리",
        "Commit message" => "커밋 메시지",
        "Background fetch" => "백그라운드 가져오기",
        "Fetch all remotes at this interval while a repository is open. Off never fetches by itself." => {
            "저장소가 열려 있는 동안 이 간격으로 모든 원격을 가져옵니다. 끄면 자동으로 가져오지 않습니다."
        }
        "Branch prefix" => "브랜치 접두사",
        "Put before the name when /worktree new is given no branch." => {
            "/worktree new에 브랜치를 주지 않으면 이름 앞에 붙입니다."
        }
        "Worktree location" => "워크트리 위치",
        "Where /worktree new creates the folder." => "/worktree new가 폴더를 만드는 위치입니다.",
        "Next to the repository" => "저장소 옆",
        "Lumen data folder" => "Lumen 데이터 폴더",
        "Conventional commits" => "Conventional Commits",
        "Ask the agent for a feat/fix/docs style subject line." => {
            "에이전트에게 feat/fix/docs 형식의 제목을 요청합니다."
        }
        "Commit message instructions" => "커밋 메시지 지침",
        "Extra rules added to the prompt, such as the language or a ticket prefix." => {
            "프롬프트에 추가할 규칙입니다. 예: 언어, 티켓 접두사."
        }
        "Mention the ticket id" => "티켓 번호를 언급하세요",
        _ => return super::i18n_panes::ko(text),
    })
}
