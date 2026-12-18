use crate::window::first_key::{FirstKey, KeyVerdict};
use winit::event::Ime;

/// What a text field shows after the events are applied in order.
#[derive(Default)]
struct Field {
    committed: String,
    preedit: String,
}

impl Field {
    fn apply(&mut self, events: &[Ime]) {
        for event in events {
            match event {
                Ime::Preedit(text, _) => self.preedit.clone_from(text),
                Ime::Commit(text) => {
                    self.preedit.clear();
                    self.committed.push_str(text);
                }
                Ime::Enabled | Ime::Disabled => {}
            }
        }
    }

    fn text(&self) -> String {
        format!("{}{}", self.committed, self.preedit)
    }
}

fn pre(text: &str) -> Ime {
    Ime::Preedit(
        text.to_owned(),
        (!text.is_empty()).then_some((text.len(), text.len())),
    )
}

fn com(text: &str) -> Ime {
    Ime::Commit(text.to_owned())
}

/// The events macOS sends when the input method replaces its composition.
fn replace(text: &str) -> Vec<Ime> {
    vec![pre(text), pre(text)]
}

/// The events macOS sends when the input method commits `done` and starts `next`.
fn commit_then(done: &str, next: &str) -> Vec<Ime> {
    vec![pre(""), com(done), pre(""), pre(next), pre(next)]
}

struct Session {
    machine: FirstKey,
    field: Field,
}

impl Session {
    fn new() -> Self {
        Self {
            machine: FirstKey::new(),
            field: Field::default(),
        }
    }

    /// A raw first key: returns whether it was consumed.
    fn raw(&mut self, text: &str) -> bool {
        match self.machine.key(Some(text), false, true) {
            KeyVerdict::Handled(events) => {
                self.field.apply(&events);
                true
            }
            KeyVerdict::Pass(events) => {
                self.field.apply(&events);
                false
            }
        }
    }

    fn ime(&mut self, events: Vec<Ime>) {
        for event in events {
            let out = self.machine.ime(event);
            self.field.apply(&out);
        }
    }

    fn flush(&mut self) {
        let out = self.machine.flush();
        self.field.apply(&out);
    }
}

#[test]
fn the_dropped_first_jamo_joins_the_syllable_the_input_method_builds() {
    // `a n t m` right after launch on a 2-set source: the first key arrives raw.
    let mut s = Session::new();
    assert!(s.raw("ㅁ"));
    assert_eq!(s.field.text(), "ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    assert_eq!(s.field.text(), "무");
    s.ime(commit_then("ㅜ", "ㅅ"));
    assert_eq!(s.field.text(), "뭇");
    s.ime(replace("스"));
    assert_eq!(s.field.text(), "무스");
    s.flush();
    assert_eq!(s.field.text(), "무스");
}

#[test]
fn a_final_consonant_typed_second_stays_in_the_first_syllable() {
    // h k s r m f -> 한글
    let mut s = Session::new();
    s.raw("ㅎ");
    s.ime([vec![Ime::Enabled], replace("ㅏ")].concat());
    s.ime(commit_then("ㅏ", "ㄴ"));
    assert_eq!(s.field.text(), "한");
    s.ime(commit_then("ㄴ", "ㄱ"));
    assert_eq!(s.field.text(), "한ㄱ");
    s.ime(replace("그"));
    s.ime(replace("글"));
    assert_eq!(s.field.text(), "한글");
}

#[test]
fn a_compound_final_is_built_from_two_keys() {
    // d j q t e k -> 없다
    let mut s = Session::new();
    s.raw("ㅇ");
    s.ime([vec![Ime::Enabled], replace("ㅓ")].concat());
    s.ime(commit_then("ㅓ", "ㅂ"));
    s.ime(commit_then("ㅂ", "ㅅ"));
    assert_eq!(s.field.text(), "없");
    s.ime(commit_then("ㅅ", "ㄷ"));
    s.ime(replace("다"));
    assert_eq!(s.field.text(), "없다");
}

#[test]
fn a_vowel_after_a_compound_final_takes_only_the_last_consonant() {
    // e k f r l -> 달기 (the ㄱ moves to the next syllable)
    let mut s = Session::new();
    s.raw("ㄷ");
    s.ime([vec![Ime::Enabled], replace("ㅏ")].concat());
    s.ime(commit_then("ㅏ", "ㄹ"));
    s.ime(commit_then("ㄹ", "ㄱ"));
    assert_eq!(s.field.text(), "닭");
    s.ime(replace("기"));
    assert_eq!(s.field.text(), "달기");
}

#[test]
fn a_vowel_after_a_simple_final_takes_the_consonant_along() {
    // a n s k -> 무나
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.ime(commit_then("ㅜ", "ㄴ"));
    assert_eq!(s.field.text(), "문");
    s.ime(replace("나"));
    assert_eq!(s.field.text(), "무나");
}

#[test]
fn compound_vowels_come_from_the_input_methods_own_composition() {
    // h k l -> 화 is not typed here; ㅗ then ㅏ arrive as one replaced preedit.
    let mut s = Session::new();
    s.raw("ㅎ");
    s.ime([vec![Ime::Enabled], replace("ㅗ")].concat());
    s.ime(replace("ㅘ"));
    assert_eq!(s.field.text(), "화");
}

#[test]
fn space_commits_the_syllable_with_the_space() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.ime(vec![pre("ㅜ "), pre(""), com("ㅜ "), pre("")]);
    assert_eq!(s.field.text(), "무 ");
    assert_eq!(s.field.preedit, "");
}

#[test]
fn enter_commits_the_held_syllable_before_the_key_is_handled() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.ime(vec![pre(""), com("ㅜ"), pre("")]);
    assert_eq!(s.field.text(), "무");
    match s.machine.key(Some("\r"), false, true) {
        KeyVerdict::Pass(events) => s.field.apply(&events),
        KeyVerdict::Handled(_) => panic!("Enter must reach the app"),
    }
    assert_eq!(s.field.committed, "무");
    assert_eq!(s.field.preedit, "");
    // Over: later raw jamo are not touched.
    assert!(!s.raw("ㅁ"));
}

#[test]
fn backspace_steps_back_one_jamo_at_a_time() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.ime(commit_then("ㅜ", "ㄴ"));
    assert_eq!(s.field.text(), "문");
    // The input method clears its own marked text...
    s.ime(vec![pre("")]);
    assert_eq!(s.field.text(), "무");
    // ...and the next backspace reaches the app as a key.
    assert!(matches!(
        s.machine.key(None, true, true),
        KeyVerdict::Handled(events) if events == [pre("ㅁ")]
    ));
}

#[test]
fn backspace_on_a_lone_first_jamo_clears_it() {
    let mut s = Session::new();
    s.raw("ㅁ");
    match s.machine.key(None, true, true) {
        KeyVerdict::Handled(events) => s.field.apply(&events),
        KeyVerdict::Pass(_) => panic!("backspace is consumed while a jamo is held"),
    }
    assert_eq!(s.field.text(), "");
    assert!(!s.raw("a"));
}

#[test]
fn a_second_consonant_commits_the_first_unchanged() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅁ")].concat());
    assert_eq!(s.field.committed, "ㅁ");
    assert_eq!(s.field.text(), "ㅁㅁ");
}

#[test]
fn a_first_vowel_joins_a_following_compound_vowel() {
    let mut s = Session::new();
    assert!(s.raw("ㅗ"));
    s.ime([vec![Ime::Enabled], replace("ㅏ")].concat());
    assert_eq!(s.field.text(), "ㅘ");
}

#[test]
fn focus_loss_commits_what_is_held() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.flush();
    assert_eq!(s.field.committed, "무");
    assert_eq!(s.field.preedit, "");
}

#[test]
fn a_working_input_method_disarms_the_repair() {
    let mut s = Session::new();
    s.ime(vec![Ime::Enabled, pre("ㅁ")]);
    assert!(!s.raw("ㅁ"), "the first key was composed normally");
    assert_eq!(s.field.text(), "ㅁ");
}

#[test]
fn only_plain_hangul_typing_is_intercepted() {
    let mut machine = FirstKey::new();
    assert_eq!(
        machine.key(Some("a"), false, true),
        KeyVerdict::Pass(vec![])
    );
    assert_eq!(
        machine.key(Some("ㅁ"), false, false),
        KeyVerdict::Pass(vec![])
    );
    assert_eq!(machine.key(None, false, true), KeyVerdict::Pass(vec![]));
    assert_eq!(
        machine.key(Some("ㅁㅁ"), false, true),
        KeyVerdict::Pass(vec![])
    );
    assert_eq!(
        machine.key(Some("\u{8}"), true, true),
        KeyVerdict::Pass(vec![])
    );
    assert!(matches!(
        machine.key(Some("ㅁ"), false, true),
        KeyVerdict::Handled(_)
    ));
}

#[test]
fn unexpected_events_flush_without_losing_text() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime(vec![Ime::Enabled, pre("x")]);
    assert_eq!(s.field.text(), "ㅁx");

    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.ime(vec![Ime::Disabled]);
    assert_eq!(s.field.committed, "무");
}
