//! Korean text of the Voice, Remote hosts and Experimental panes and the Git base branch row.

/// The Korean text for a source string of those panes, if there is one.
pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        "Voice" => "음성",
        "Connections" => "연결",
        // General pane
        "Most recent" => "최근 사용",
        "Position" => "위치",
        "Remote hosts" => "원격 호스트",
        "Experimental" => "실험 기능",
        "Dictation" => "받아쓰기",
        "Whisper model" => "Whisper 모델",
        "Default base branch" => "기본 베이스 브랜치",
        "New worktree branches start from this branch unless the repository sets its own. Empty starts from the current commit." => {
            "저장소에 따로 정한 값이 없으면 새 워크트리 브랜치가 이 브랜치에서 시작합니다. 비워 두면 현재 커밋에서 시작합니다."
        }
        "Disable" => "끄기",
        "Enable" => "켜기",
        "Conflicts" => "충돌",
        "Shares a chord with another shortcut." => "다른 단축키와 같은 키를 씁니다.",
        // Remote hosts
        "Saved hosts" => "저장된 호스트",
        "No saved hosts" => "저장된 호스트 없음",
        "Add the address of a machine running lumen remote to connect from the terminal." => {
            "lumen remote를 실행 중인 컴퓨터의 주소를 추가하면 터미널에서 연결할 수 있습니다."
        }
        "Add host" => "호스트 추가",
        "Label" => "이름",
        "Shown in the list. Empty uses the address." => {
            "목록에 표시됩니다. 비워 두면 주소를 씁니다."
        }
        "Address" => "주소",
        "Host name or IP address of the machine running lumen remote." => {
            "lumen remote를 실행 중인 컴퓨터의 호스트 이름 또는 IP 주소입니다."
        }
        "Port" => "포트",
        "Empty uses" => "비워 두면 사용:",
        "Save host" => "호스트 저장",
        "Connect" => "연결",
        "Copy" => "복사",
        // Experimental
        "Feature flags" => "기능 플래그",
        "Native menu bar" => "시스템 메뉴 막대",
        "Show the File, Edit and View menus in the system menu bar. Off draws them in the window." => {
            "파일, 편집, 보기 메뉴를 시스템 메뉴 막대에 표시합니다. 끄면 창 안에 그립니다."
        }
        "Translucent window" => "반투명 창",
        "Blur the desktop behind the sidebar and header." => {
            "사이드바와 헤더 뒤의 바탕 화면을 흐리게 합니다."
        }
        "Multiple windows" => "여러 창",
        "Allow New window and Move workspace to a new window. Off keeps one window." => {
            "새 창과 작업 공간을 새 창으로 이동을 허용합니다. 끄면 창 하나만 씁니다."
        }
        "Product tour" => "제품 둘러보기",
        "Offer the guided tour from General and the command palette." => {
            "일반 설정과 명령 팔레트에서 둘러보기를 제공합니다."
        }
        "Available on macOS only." => "macOS에서만 사용할 수 있습니다.",
        "Reset" => "초기화",
        "Reset flags" => "플래그 초기화",
        "Put every flag back to its default." => "모든 플래그를 기본값으로 되돌립니다.",
        _ => return None,
    })
}
