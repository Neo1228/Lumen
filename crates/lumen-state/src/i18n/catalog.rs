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
        ko: "{tool}을(를) 허용할까요?",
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
        ko: "인라인 차이",
    },
    Message {
        id: "chat.approval.keep_planning",
        source: "Keep planning",
        ko: "계획 계속",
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
        ko: "분할 차이",
    },
    Message {
        id: "chat.approval.terminal_choice",
        source: "{tool} is waiting for a choice in the terminal",
        ko: "{tool}이(가) 터미널에서 선택을 기다리는 중입니다",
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
        id: "chat.changed_files",
        source: "Changed {files, plural, one {1 file} other {# files}} · +{added} −{removed}",
        ko: "변경된 파일 {files} · +{added} −{removed}",
    },
    Message {
        id: "chat.changed_more",
        source: "… {n, plural, one {1 more changed file} other {# more changed files}}",
        ko: "… 변경된 파일 {n}개 더",
    },
    Message {
        id: "chat.composer.aria",
        source: "Message composer",
        ko: "메시지 입력창",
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
        source: "Context usage: {used} of {total} tokens, {percent}% of window",
        ko: "컨텍스트 사용량: {total} 토큰 중 {used}, 창의 {percent}%",
    },
    Message {
        id: "chat.composer.copy",
        source: "Copy {value}",
        ko: "{value} 복사",
    },
    Message {
        id: "chat.composer.draft",
        source: "Draft · Enter queues",
        ko: "초안 · Enter로 대기열에 추가",
    },
    Message {
        id: "chat.composer.effort",
        source: "Reasoning effort: {effort}",
        ko: "추론 강도: {effort}",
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
        id: "chat.composer.placeholder",
        source: "Ask anything, @ to mention files, / for commands",
        ko: "무엇이든 물어보세요. @로 파일 언급, /로 명령",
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
        ko: "다음 일치",
    },
    Message {
        id: "chat.find_prev",
        source: "Previous match",
        ko: "이전 일치",
    },
    Message {
        id: "chat.find_title",
        source: "Chat find",
        ko: "채팅 찾기",
    },
    Message {
        id: "chat.fork",
        source: "Fork from this response",
        ko: "이 응답에서 갈래 만들기",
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
        ko: "여기로 되감기",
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
        id: "chat.transcript",
        source: "Chat transcript",
        ko: "채팅 기록",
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
        id: "cleanup.looking",
        source: "Looking for removable workspaces…",
        ko: "삭제 가능한 워크스페이스를 찾는 중…",
    },
    Message {
        id: "cleanup.none",
        source: "No other workspaces to clean up",
        ko: "정리할 다른 워크스페이스가 없습니다",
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
        id: "cleanup.scanning",
        source: "Scanning worktrees…",
        ko: "워크트리 찾는 중…",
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
        ko: "대화 상자 닫기",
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
        source: "Create workspace",
        ko: "워크스페이스 만들기",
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
        ko: "환경 변수 또는 ~/.omp/agent/.env 에 OPENGATEWAY_API_KEY를 설정하세요",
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
        ko: "텔레메트리는 사용하지 않으며 선택한 제공자와만 통신합니다",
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
        id: "picker.close",
        source: "Close picker",
        ko: "선택 창 닫기",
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
        source: "No sessions or workspaces match.",
        ko: "일치하는 세션 또는 워크스페이스가 없습니다.",
    },
    Message {
        id: "picker.empty.loading",
        source: "Loading files...",
        ko: "파일 불러오는 중...",
    },
    Message {
        id: "picker.empty.models",
        source: "No models match your search.",
        ko: "검색과 일치하는 모델이 없습니다.",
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
        id: "picker.key.close",
        source: "Close",
        ko: "닫기",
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
        ko: "파일로 이동 (또는 #기호)...",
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
        id: "quick.add",
        source: "Add command",
        ko: "명령 추가",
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
        id: "quick.saved_list",
        source: "Saved commands",
        ko: "저장된 명령",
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
        ko: "내 변경 수용",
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
        id: "scm.action.stage_hunk",
        source: "Stage this hunk",
        ko: "이 변경 조각 스테이징",
    },
    Message {
        id: "scm.action.theirs",
        source: "Accept theirs",
        ko: "상대 변경 수용",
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
        id: "scm.action.unstage_hunk",
        source: "Unstage this hunk",
        ko: "이 변경 조각 스테이징 해제",
    },
    Message {
        id: "scm.ahead",
        source: "{n, plural, one {# commit ahead of} other {# commits ahead of}}",
        ko: "{n}커밋 앞섬",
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
        ko: " · {n}커밋 뒤처짐",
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
        id: "scm.delete",
        source: "Delete",
        ko: "삭제",
    },
    Message {
        id: "scm.delete_untracked_body",
        source: "{files} will be deleted permanently: {names}. This cannot be undone.",
        ko: "{files}이(가) 영구 삭제됩니다: {names}. 되돌릴 수 없습니다.",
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
        ko: "새로 고침",
    },
    Message {
        id: "scm.refresh_panel",
        source: "Refresh Source Control",
        ko: "소스 관리 새로 고침",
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
        id: "shell.popovers.close_menu",
        source: "Close menu",
        ko: "메뉴 닫기",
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
        id: "shell.popovers.ports",
        source: "Ports",
        ko: "포트",
    },
    Message {
        id: "shell.popovers.quick_commands",
        source: "Quick commands",
        ko: "빠른 명령",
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
        id: "shell.rail.search",
        source: "Search sessions",
        ko: "세션 검색",
    },
    Message {
        id: "shell.rail.search_placeholder",
        source: "Search sessions…",
        ko: "세션 검색…",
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
        id: "shell.status.agents_busy",
        source: "{n, plural, one {# agent} other {# agents}} · {status}",
        ko: "{n}개 에이전트 · {status}",
    },
    Message {
        id: "shell.status.hide_pet",
        source: "Hide pet",
        ko: "펫 숨기기",
    },
    Message {
        id: "shell.status.listening_ports",
        source: "Listening ports: {text}",
        ko: "수신 중인 포트: {text}",
    },
    Message {
        id: "shell.status.open_commit",
        source: "Open commit · {commit}",
        ko: "커밋 열기 · {commit}",
    },
    Message {
        id: "shell.status.ports",
        source: "{n, plural, one {1 port} other {# ports}}",
        ko: "{n}개 포트",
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
        id: "shell.status.usage",
        source: "Usage: {text}",
        ko: "사용량: {text}",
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
        id: "shell.workspaces.new",
        source: "New workspace",
        ko: "새 워크스페이스",
    },
    Message {
        id: "shell.workspaces.pr_aria",
        source: ", PR {label} {state}",
        ko: ", PR {label} {state}",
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
        ko: "환경설정을 저장하지 못했습니다: {err}",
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
        ko: "{model}은(는) 추론 강도 {value}을(를) 지원하지 않습니다",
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
        ko: "{agent}의 요청 한도에 걸렸습니다. 잠시 기다린 뒤 메시지를 다시 보내세요.",
    },
    Message {
        id: "state.status.ready",
        source: "Ready",
        ko: "준비됨",
    },
    Message {
        id: "state.status.response_failed",
        source: "{agent} couldn't finish this response: {detail}.",
        ko: "{agent}이(가) 이 응답을 끝내지 못했습니다: {detail}.",
    },
    Message {
        id: "state.status.service_busy",
        source: "{agent} couldn't respond because the service is busy. Pick another model, or wait a little and send again.",
        ko: "{agent}이(가) 서비스가 분주해 응답하지 못했습니다. 다른 모델을 고르거나 잠시 후 다시 보내세요.",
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
];

/// Look up one message by its stable id.
pub fn lookup(id: &str) -> Option<&'static Message> {
    CATALOG
        .binary_search_by(|message| message.id.cmp(id))
        .ok()
        .and_then(|index| CATALOG.get(index))
}
