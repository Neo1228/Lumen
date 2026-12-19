//! Korean text of the Integrations pane and the secret-storage rows of Privacy & security.

pub(super) fn ko(text: &str) -> Option<&'static str> {
    Some(match text {
        // Pane
        "GitHub" => "GitHub",
        "Bitbucket" => "Bitbucket",
        "Azure DevOps" => "Azure DevOps",
        "Gitea" => "Gitea",
        "Integrations" => "연동",
        "Connect GitHub, GitLab, Linear, and source-hosting services." => {
            "GitHub, GitLab, Linear 및 소스 호스팅 서비스를 연결합니다."
        }
        "Review providers" => "리뷰 제공자",
        "Connect hosts for pull and merge requests, checks and reviews." => {
            "풀 리퀘스트와 머지 리퀘스트, 체크, 리뷰를 위한 호스트를 연결합니다."
        }
        "Task providers" => "작업 제공자",
        "Browse tasks and start workspaces with linked issue details." => {
            "작업을 둘러보고 연결된 이슈 정보로 워크스페이스를 시작합니다."
        }
        // Chips
        "Checking" => "확인 중",
        "Not installed" => "설치되지 않음",
        "Not configured" => "설정되지 않음",
        "Optional setup" => "선택 설정",
        "Not connected" => "연결되지 않음",
        "Connected" => "연결됨",
        "Token rejected" => "토큰 거부됨",
        "Can't reach host" => "호스트에 연결할 수 없음",
        // Form labels
        "Enterprise URL" => "엔터프라이즈 URL",
        "Leave empty for github.com. Example: https://github.example.com" => {
            "github.com을 쓰려면 비워 두세요. 예: https://github.example.com"
        }
        "Personal access token" => "개인 액세스 토큰",
        "Stored in the secret store. Optional when the gh CLI is signed in." => {
            "비밀 저장소에 보관됩니다. gh CLI에 로그인되어 있으면 선택 사항입니다."
        }
        "OAuth app client id" => "OAuth 앱 클라이언트 ID",
        "For device sign-in without a token: your OAuth app (device flow enabled)." => {
            "토큰 없이 기기 코드로 로그인하려면 디바이스 플로가 켜진 OAuth 앱을 입력하세요."
        }
        "GitLab URL" => "GitLab URL",
        "Leave empty for gitlab.com, or enter your self-managed host." => {
            "gitlab.com을 쓰려면 비워 두거나 자체 호스팅 주소를 입력하세요."
        }
        "Scope api. Stored in the secret store. The glab CLI keeps working on its own." => {
            "api 범위가 필요합니다. 비밀 저장소에 보관되며 glab CLI는 그대로 동작합니다."
        }
        "OAuth application id" => "OAuth 애플리케이션 ID",
        "For device sign-in (GitLab 17.2+): an application with the device flow enabled." => {
            "기기 코드 로그인(GitLab 17.2 이상)용: 디바이스 플로가 켜진 애플리케이션."
        }
        "Workspace" => "워크스페이스",
        "The workspace slug in bitbucket.org/<workspace>/<repository>." => {
            "bitbucket.org/<워크스페이스>/<저장소>의 워크스페이스 슬러그입니다."
        }
        "Email or username" => "이메일 또는 사용자 이름",
        "Needed for an API token or app password. Leave empty for a bearer access token." => {
            "API 토큰이나 앱 비밀번호에 필요합니다. 베어러 액세스 토큰이면 비워 두세요."
        }
        "API token or access token" => "API 토큰 또는 액세스 토큰",
        "Needs read and write access to pull requests." => {
            "풀 리퀘스트 읽기·쓰기 권한이 필요합니다."
        }
        "Organization" => "조직",
        "The organization in dev.azure.com/<organization>." => {
            "dev.azure.com/<조직>의 조직 이름입니다."
        }
        "Project" => "프로젝트",
        "Default project when a remote does not name one." => {
            "원격 주소에 프로젝트가 없을 때 쓰는 기본 프로젝트입니다."
        }
        "Needs Code (read and write). The API version is negotiated automatically." => {
            "Code(읽기·쓰기) 권한이 필요합니다. API 버전은 자동으로 맞춥니다."
        }
        "Server URL" => "서버 URL",
        "Your Gitea or Forgejo host. Remotes on this host use it for pull requests." => {
            "Gitea 또는 Forgejo 호스트입니다. 이 호스트의 원격은 풀 리퀘스트에 이 설정을 씁니다."
        }
        "Access token" => "액세스 토큰",
        "Needs repository read and write. Sent only to this host." => {
            "저장소 읽기·쓰기 권한이 필요합니다. 이 호스트로만 전송됩니다."
        }
        "API key" => "API 키",
        "Create one under Linear settings, API. Stored in the secret store." => {
            "Linear 설정의 API에서 만드세요. 비밀 저장소에 보관됩니다."
        }
        "OAuth client id" => "OAuth 클라이언트 ID",
        "Optional: sign in through the browser with your own Linear OAuth app instead." => {
            "선택 사항: 직접 만든 Linear OAuth 앱으로 브라우저에서 로그인합니다."
        }
        "Site URL" => "사이트 URL",
        "Jira Cloud (https://you.atlassian.net) or your own server." => {
            "Jira Cloud(https://you.atlassian.net) 또는 자체 서버 주소입니다."
        }
        "Email" => "이메일",
        "Atlassian account email. Leave empty on Server/Data Center, which uses a personal access token." => {
            "Atlassian 계정 이메일입니다. 개인 액세스 토큰을 쓰는 Server/Data Center에서는 비워 두세요."
        }
        "API token" => "API 토큰",
        "From id.atlassian.com, security, API tokens." => {
            "id.atlassian.com의 보안, API 토큰에서 만드세요."
        }
        "Paste the token" => "토큰 붙여넣기",
        // Buttons and statuses
        "Connection" => "연결",
        "Save and test" => "저장 후 테스트",
        "Test" => "테스트",
        "Add another" => "계정 추가",
        "Disconnect" => "연결 해제",
        "Use gh token" => "gh 토큰 사용",
        "Sign in with device code" => "기기 코드로 로그인",
        "Sign in with Linear" => "Linear로 로그인",
        "Sign-in in progress" => "로그인 진행 중",
        "Open page" => "페이지 열기",
        "Cancel" => "취소",
        "Waiting for the browser" => "브라우저를 기다리는 중",
        "Enter this code:" => "이 코드를 입력하세요:",
        "Use" => "사용",
        "Selected" => "선택됨",
        "Status" => "상태",
        "Signed in as" => "로그인 계정",
        "Signed in through the CLI" => "CLI로 로그인됨",
        "Scopes" => "권한 범위",
        "Scopes: not reported (fine-grained token)" => "권한 범위: 보고되지 않음(세분화된 토큰)",
        "Rate limit" => "요청 한도",
        "Tokens are kept in the OS credential store when one is available, otherwise in a file only you can read. See Privacy & security." => {
            "토큰은 OS 자격 증명 저장소가 있으면 거기에, 없으면 본인만 읽을 수 있는 파일에 보관됩니다. 개인정보 및 보안을 참고하세요."
        }
        // Privacy
        "Secret storage" => "비밀 저장소",
        "Checking secret storage…" => "비밀 저장소 확인 중…",
        "Secret storage status is not loaded yet." => {
            "비밀 저장소 상태를 아직 불러오지 않았습니다."
        }
        "OS credential store" => "OS 자격 증명 저장소",
        "No OS credential store is available here" => {
            "이 기기에서는 OS 자격 증명 저장소를 쓸 수 없습니다"
        }
        "Owner-only file (not encrypted)" => "소유자 전용 파일(암호화되지 않음)",
        "owner-only" => "소유자 전용",
        "readable by others" => "다른 사용자도 읽을 수 있음",
        "Last credential store error" => "마지막 자격 증명 저장소 오류",
        "Plaintext provider keys" => "평문 제공자 키",
        "keys in the provider config are stored as plain text. Moving them keeps the file readable by Lumen; each key is read back before the file is rewritten." => {
            "개의 키가 제공자 설정 파일에 평문으로 저장되어 있습니다. 옮겨도 Lumen은 계속 읽을 수 있으며, 파일을 다시 쓰기 전에 각 키를 읽어 확인합니다."
        }
        "Move to secure storage" => "보안 저장소로 옮기기",
        _ => return None,
    })
}
