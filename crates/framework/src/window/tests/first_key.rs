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
fn focus_loss_commits_what_is_held() {
    let mut s = Session::new();
    s.raw("ㅁ");
    s.ime([vec![Ime::Enabled], replace("ㅜ")].concat());
    s.flush();
    assert_eq!(s.field.committed, "무");
    assert_eq!(s.field.preedit, "");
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
