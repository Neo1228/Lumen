//! Varied, deterministic transcripts for the estimate-accuracy tests: every message kind a chat
//! produces (short and pasted user turns, prose, long code, tables, lists, tool runs with
//! approvals, attachments, CJK / Korean text, system notes, errors), in a fixed pseudo-random
//! order.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub(in crate::view::tests) enum Kind {
    UserShort,
    UserLong,
    UserPaste,
    UserCjk,
    ReplyShort,
    Prose,
    Code,
    CodeWide,
    Table,
    TableWide,
    List,
    Tools,
    Approval,
    Attachment,
    Korean,
    Cjk,
    Note,
    Error,
    LongToken,
    Expanded,
}

/// xorshift64*: same numbers on every run and platform.
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// `lo..=hi`
    pub(super) fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() >> 11) as usize % (hi - lo + 1)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.range(0, items.len() - 1)]
    }
}

const WORDS: [&str; 48] = [
    "the",
    "stream",
    "reconnect",
    "timer",
    "cache",
    "state",
    "event",
    "handler",
    "window",
    "sleep",
    "backoff",
    "sidebar",
    "channel",
    "buffer",
    "retry",
    "session",
    "message",
    "layout",
    "frame",
    "render",
    "estimate",
    "scroll",
    "anchor",
    "viewport",
    "height",
    "measure",
    "worker",
    "queue",
    "because",
    "never",
    "after",
    "when",
    "should",
    "while",
    "which",
    "between",
    "implementation",
    "configuration",
    "synchronization",
    "is",
    "a",
    "to",
    "of",
    "and",
    "in",
    "that",
    "it",
    "for",
];

const KOREAN: [&str; 8] = [
    "노트북이 절전 모드에서 깨어난 뒤에 이벤트 스트림이 끊어지는 이유를 확인해 주세요.",
    "재연결 타이머가 다시 설정되지 않아서 사이드바에 백오프가 보이지 않습니다.",
    "이 변경은 상태 관리와 화면 배치에 모두 영향을 주므로 테스트를 먼저 추가하는 것이 좋습니다.",
    "스크롤 위치를 유지하려면 첫 번째로 보이는 행을 기준으로 높이를 다시 계산해야 합니다.",
    "긴 대화에서는 화면 밖의 메시지 높이를 추정하고, 가까워지면 정확한 값으로 교체합니다.",
    "코드 블록과 표는 줄 수가 폭에 거의 의존하지 않으므로 별도의 모델이 필요합니다.",
    "감사합니다. 확인했습니다.",
    "파일을 읽고 명령을 실행한 다음 결과를 요약해서 알려 드리겠습니다.",
];

const CJK: [&str; 6] = [
    "笔记本电脑从睡眠中唤醒后事件流为什么会中断，我们该如何在侧边栏显示重连退避时间。",
    "重新连接计时器在睡眠之后从未被重新启动，所以侧边栏里看不到任何退避信息。",
    "ノートパソコンがスリープから復帰した後にイベントストリームが切れる理由を調べてください。",
    "長い会話では画面の外にあるメッセージの高さを推定し、近づいたら正確な値に置き換えます。",
    "這個變更同時影響狀態管理與畫面排版，因此建議先補上測試再進行修改。",
    "了解しました。",
];

fn sentence(rng: &mut Rng, words: usize) -> String {
    let mut out = String::new();
    for n in 0..words {
        if n > 0 {
            out.push(' ');
        }
        let word = *rng.pick(&WORDS);
        if n == 0 {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
        } else {
            out.push_str(word);
        }
        // Inline markup now and then, as chat answers have it.
        match rng.range(0, 30) {
            0 => {
                out.insert(out.len() - word.len(), '`');
                out.push('`');
            }
            1 => {
                out.insert_str(out.len() - word.len(), "**");
                out.push_str("**");
            }
            _ => {}
        }
    }
    out.push('.');
    out
}

fn paragraph(rng: &mut Rng, min_words: usize, max_words: usize) -> String {
    let mut out = String::new();
    let target = rng.range(min_words, max_words);
    let mut words = 0;
    while words < target {
        let n = rng.range(6, 22);
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&sentence(rng, n));
        words += n;
    }
    out
}

fn code_line(rng: &mut Rng, long: bool) -> String {
    let indent = " ".repeat(rng.range(0, 3) * 4);
    let mut line = format!("{indent}let {} = {}(", rng.pick(&WORDS), rng.pick(&WORDS));
    let args = if long {
        rng.range(8, 30)
    } else {
        rng.range(0, 3)
    };
    for n in 0..args {
        if n > 0 {
            line.push_str(", ");
        }
        let _ = write!(line, "{}_{}", rng.pick(&WORDS), rng.range(0, 99));
    }
    line.push_str(");");
    if rng.range(0, 6) == 0 {
        let _ = write!(line, " // {}", sentence(rng, 5));
    }
    line
}

fn code_block(rng: &mut Rng, lines: usize, long: bool, lang: &str) -> String {
    let mut out = format!("```{lang}\n");
    for _ in 0..lines {
        if rng.range(0, 9) == 0 {
            out.push('\n');
        } else {
            let wide = long && rng.range(0, 2) == 0;
            out.push_str(&code_line(rng, wide));
            out.push('\n');
        }
    }
    out.push_str("```");
    out
}

fn table(rng: &mut Rng, cols: usize, rows: usize, wordy: bool) -> String {
    let mut out = String::from("|");
    for col in 0..cols {
        let _ = write!(out, " col {col} |");
    }
    out.push_str("\n|");
    for _ in 0..cols {
        out.push_str("---|");
    }
    out.push('\n');
    for _ in 0..rows {
        out.push('|');
        for _ in 0..cols {
            let words = if wordy {
                rng.range(1, 14)
            } else {
                rng.range(1, 2)
            };
            let _ = write!(out, " {} |", sentence(rng, words).trim_end_matches('.'));
        }
        out.push('\n');
    }
    out
}

fn bullets(rng: &mut Rng, items: usize, ordered: bool) -> String {
    let mut out = String::new();
    for n in 0..items {
        let words = rng.range(3, 30);
        if ordered {
            let _ = writeln!(out, "{}. {}", n + 1, sentence(rng, words));
        } else {
            let _ = writeln!(out, "- {}", sentence(rng, words));
        }
    }
    out
}

fn tool_names() -> [&'static str; 6] {
    ["read", "bash", "edit", "grep", "write", "web_search"]
}

fn tool_notes(rng: &mut Rng, count: usize, statuses: &[&str]) -> Vec<crate::state::ToolNote> {
    (0..count)
        .map(|_| {
            let name = *rng.pick(&tool_names());
            let status = *rng.pick(statuses);
            note(
                name,
                &format!("crates/ui/src/{}.rs", rng.pick(&WORDS)),
                status,
            )
        })
        .collect()
}

/// One message of `kind`.
pub(super) fn message(kind: Kind, rng: &mut Rng, index: usize) -> Msg {
    match kind {
        Kind::UserShort => Msg::user(
            [
                "ok",
                "yes, do it",
                "thanks!",
                "why?",
                "continue",
                "try again with the other file",
            ][rng.range(0, 5)],
        ),
        Kind::UserLong => {
            let paragraphs = rng.range(1, 3);
            let mut text = String::new();
            for n in 0..paragraphs {
                if n > 0 {
                    text.push_str("\n\n");
                }
                text.push_str(&paragraph(rng, 20, 90));
            }
            Msg::user(text)
        }
        Kind::UserPaste => {
            // A pasted log: many short lines.
            let mut text = String::from("Here is the log:\n");
            for n in 0..rng.range(8, 40) {
                let words = rng.range(2, 12);
                let _ = writeln!(
                    text,
                    "2026-12-18T10:{:02}:{:02}Z WARN reconnect attempt {n} failed: {}",
                    n % 60,
                    (n * 7) % 60,
                    sentence(rng, words)
                );
            }
            Msg::user(text)
        }
        Kind::UserCjk => Msg::user(format!(
            "{} {}",
            rng.pick(&KOREAN),
            if rng.range(0, 1) == 0 {
                rng.pick(&CJK)
            } else {
                rng.pick(&KOREAN)
            }
        )),
        Kind::ReplyShort => Msg::assistant(
            [
                "Done.",
                "Yes, that works.",
                "I fixed `state.rs` and re-ran the tests; all pass.",
                "Sure.",
            ][rng.range(0, 3)],
        ),
        Kind::Prose => {
            let mut text = String::new();
            for n in 0..rng.range(1, 6) {
                if n > 0 {
                    text.push_str("\n\n");
                }
                if rng.range(0, 4) == 0 {
                    let _ = write!(text, "## {}\n\n", sentence(rng, 4).trim_end_matches('.'));
                }
                text.push_str(&paragraph(rng, 20, 110));
            }
            if rng.range(0, 3) == 0 {
                let _ = write!(text, "\n\n> {}", paragraph(rng, 10, 40));
            }
            Msg::assistant(text)
        }
        Kind::Code => {
            let mut text = paragraph(rng, 10, 30);
            for _ in 0..rng.range(1, 3) {
                let lines = rng.range(5, 90);
                let _ = write!(text, "\n\n{}", code_block(rng, lines, false, "rust"));
                if rng.range(0, 1) == 0 {
                    let _ = write!(text, "\n\n{}", paragraph(rng, 5, 30));
                }
            }
            Msg::assistant(text)
        }
        Kind::CodeWide => {
            // Lines wider than the lane: the block scrolls sideways and reserves a track.
            let lines = rng.range(4, 40);
            let lang = if rng.range(0, 1) == 0 { "rust" } else { "" };
            Msg::assistant(format!(
                "{}\n\n{}",
                paragraph(rng, 8, 20),
                code_block(rng, lines, true, lang)
            ))
        }
        Kind::Table => {
            let (cols, rows) = (rng.range(2, 4), rng.range(2, 14));
            Msg::assistant(format!(
                "{}\n\n{}",
                paragraph(rng, 8, 25),
                table(rng, cols, rows, false)
            ))
        }
        Kind::TableWide => {
            let (cols, rows) = (rng.range(4, 7), rng.range(3, 20));
            Msg::assistant(format!(
                "{}\n\n{}",
                sentence(rng, 8),
                table(rng, cols, rows, true)
            ))
        }
        Kind::List => {
            let mut text = sentence(rng, 10);
            text.push_str("\n\n");
            let items = rng.range(2, 12);
            text.push_str(&bullets(rng, items, false));
            text.push('\n');
            let items = rng.range(2, 8);
            text.push_str(&bullets(rng, items, true));
            Msg::assistant(text)
        }
        Kind::Tools => {
            let mut msg = Msg::assistant(paragraph(rng, 6, 40));
            let count = rng.range(1, 12);
            msg.tools = tool_notes(rng, count, &["completed"]);
            if rng.range(0, 2) == 0 {
                msg.thought = paragraph(rng, 10, 60);
                msg.thought_secs = Some(rng.range(1, 90) as u32);
            }
            msg
        }
        Kind::Approval => {
            let mut msg = Msg::assistant(
                "I need to run a command that changes files; waiting for your approval.",
            );
            let count = rng.range(1, 4);
            msg.tools = tool_notes(
                rng,
                count,
                &["awaiting approval", "running", "denied", "failed"],
            );
            msg
        }
        Kind::Attachment => {
            // The transcript model has no attachment part: pasted attachments reach it as text
            // (a path list, a markdown image line, an inline data URI).
            let mut text = String::from("Attached files:\n");
            for n in 0..rng.range(1, 6) {
                let _ = writeln!(
                    text,
                    "- ![screenshot {n}](/Users/me/Library/Application Support/Lumen/attachments/{:016x}/screenshot-{n}.png)",
                    rng.next()
                );
            }
            if rng.range(0, 2) == 0 {
                let _ = write!(
                    text,
                    "\ndata:image/png;base64,{}",
                    "iVBORw0KGgo".repeat(rng.range(5, 40))
                );
            }
            Msg::user(text)
        }
        Kind::Korean => {
            let mut text = String::new();
            for n in 0..rng.range(1, 6) {
                if n > 0 {
                    text.push_str("\n\n");
                }
                for _ in 0..rng.range(1, 5) {
                    text.push_str(rng.pick(&KOREAN));
                    text.push(' ');
                }
            }
            if rng.range(0, 2) == 0 {
                let lines = rng.range(3, 12);
                let _ = write!(text, "\n\n{}", code_block(rng, lines, false, "rust"));
            }
            Msg::assistant(text)
        }
        Kind::Cjk => {
            let mut text = String::new();
            for n in 0..rng.range(1, 5) {
                if n > 0 {
                    text.push_str("\n\n");
                }
                for _ in 0..rng.range(1, 5) {
                    text.push_str(rng.pick(&CJK));
                }
            }
            Msg::assistant(text)
        }
        Kind::Note => {
            let words = rng.range(3, 30);
            Msg::system(format!(
                "Rewound to message {index}; {}",
                sentence(rng, words)
            ))
        }
        Kind::Error => {
            let mut msg = Msg::assistant(format!(
                "The provider returned an error: {}",
                paragraph(rng, 8, 40)
            ));
            msg.error = true;
            msg
        }
        Kind::LongToken => Msg::assistant(format!(
            "The failing URL was https://example.invalid/{}?token={:x}{:x}{:x}{:x} and nothing else.",
            "path/segment/".repeat(rng.range(2, 12)),
            rng.next(),
            rng.next(),
            rng.next(),
            rng.next()
        )),
        Kind::Expanded => {
            let mut msg = Msg::assistant(paragraph(rng, 10, 50));
            let count = rng.range(1, 8);
            msg.tools = tool_notes(rng, count, &["completed"]);
            msg.thought = paragraph(rng, 20, 90);
            msg.thought_secs = Some(rng.range(1, 90) as u32);
            msg
        }
    }
}

/// `count` messages of random kinds (weights roughly those of a coding chat), and the kind of each.
pub(in crate::view::tests) fn corpus(count: usize, seed: u64) -> Vec<(Kind, Msg)> {
    let mut rng = Rng::new(seed);
    let weights: [(Kind, usize); 20] = [
        (Kind::UserShort, 8),
        (Kind::UserLong, 6),
        (Kind::UserPaste, 2),
        (Kind::UserCjk, 3),
        (Kind::ReplyShort, 8),
        (Kind::Prose, 14),
        (Kind::Code, 10),
        (Kind::CodeWide, 4),
        (Kind::Table, 4),
        (Kind::TableWide, 3),
        (Kind::List, 8),
        (Kind::Tools, 8),
        (Kind::Approval, 3),
        (Kind::Attachment, 2),
        (Kind::Korean, 5),
        (Kind::Cjk, 3),
        (Kind::Note, 3),
        (Kind::Error, 2),
        (Kind::LongToken, 2),
        (Kind::Expanded, 4),
    ];
    let total: usize = weights.iter().map(|(_, weight)| weight).sum();
    (0..count)
        .map(|index| {
            let mut pick = rng.range(0, total - 1);
            let mut kind = Kind::Prose;
            for (candidate, weight) in weights {
                if pick < weight {
                    kind = candidate;
                    break;
                }
                pick -= weight;
            }
            (kind, message(kind, &mut rng, index))
        })
        .collect()
}

/// A state whose first session holds `messages`; messages of kind `Expanded` have their
/// thought and tool details open.
pub(in crate::view::tests) fn corpus_state(
    name: &str,
    messages: &[(Kind, Msg)],
) -> (TempDir, State) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages = messages.iter().map(|(_, msg)| msg.clone()).collect();
    }
    let id = state.sessions()[0].id.clone();
    for (index, (kind, _)) in messages.iter().enumerate() {
        if *kind == Kind::Expanded {
            state.toggle_details(format!("{id}:{index}"));
        }
    }
    (dir, state)
}
