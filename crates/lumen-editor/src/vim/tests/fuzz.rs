//! Random keys over text of mixed character widths: no key may slice inside a character.

use super::support::Session;

const TEXT: &[&str] = &[
    "a", " ", "  ", "\n", "\n", "\t", "(", ")", "{", "}", "[", "]", "<p>", "</p>", "\"", "'", "`",
    ".", ",", ";", "-", "1", "09", "0x", "é", "e\u{301}", "변수", "。", "\u{3000}", "\u{a0}", "𝑓",
    "🙂", "İ", "ß", "ǅ", "/*", "*/",
];

const KEYS: &str =
    "hjklwbeWBE0$^_%{}()xXdDcCyYpPrsSuUJiIaAoOvVfFtT;,.~gqzmnN*#/?:<>=123456789\"'`@Z|+-!&[] é변";

const EX: &[&str] = &[
    "s", "g", "v", "d", "y", "m", "t", "j", "sort", "norm ", "set ", "%", ".", "$", "'a", "'<",
    "'>", "/", "?", "#", ",", ";", "+", "-", "1", "0", "99", "!", " ", "é", "변", "𝑓", "\\", "&",
    "~", "(", ")", "[", "]", "^", "*", "\"", "=", "|", "<", ">", ":",
];

#[test]
fn random_ex_commands_over_multibyte_text_never_panic() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = move |bound: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
    };
    for round in 0..3_000 {
        let text: String = (0..below(20)).map(|_| TEXT[below(TEXT.len())]).collect();
        let command: String = (0..below(10)).map(|_| EX[below(EX.len())]).collect();
        let typed: String = command
            .chars()
            .map(|c| match c {
                '<' => "<lt>".to_owned(),
                ' ' => "<Space>".to_owned(),
                c => c.to_string(),
            })
            .collect();
        let mut session = Session::new(&text, 1, 1);
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            session.keys(&format!(":{typed}<CR><Esc>"));
        }));
        assert!(run.is_ok(), "round {round}: {text:?} then :{command}");
    }
}

#[test]
fn random_keys_over_multibyte_text_never_panic() {
    let keys: Vec<char> = KEYS.chars().collect();
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut below = move |bound: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize % bound
    };
    for round in 0..3_000 {
        let text: String = (0..below(40)).map(|_| TEXT[below(TEXT.len())]).collect();
        let mut session = Session::new(&text, 1, 1);
        let mut pressed = String::new();
        for _ in 0..60 {
            let key = match below(12) {
                0 => "<Esc>".to_owned(),
                1 => "<CR>".to_owned(),
                2 => "<BS>".to_owned(),
                3 => [
                    "<C-v>", "<C-a>", "<C-x>", "<C-r>", "<C-w>", "<C-u>", "<C-d>", "<C-o>",
                ][below(8)]
                .to_owned(),
                _ => match keys[below(keys.len())] {
                    '<' => "<lt>".to_owned(),
                    ' ' => "<Space>".to_owned(),
                    key => key.to_string(),
                },
            };
            pressed.push_str(&key);
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                session.keys(&key);
                assert!(session.buf.text.is_char_boundary(session.buf.cursor));
            }));
            assert!(run.is_ok(), "round {round}: {text:?} then {pressed}");
            if session.buf.text.len() > 20_000 {
                break;
            }
        }
    }
}
