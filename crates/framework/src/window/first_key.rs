//! Repair for the first Hangul key of a process on macOS.
//!
//! The very first key an input-method session sees after launch is answered by the
//! Korean 2-set input method with `insertText:` (the raw jamo) instead of
//! `setMarkedText:`. winit ignores `insertText:` without marked text and then forwards the
//! key as a plain `KeyboardInput`, so `a n t m` types `ㅁ` `ㅜ` `스` instead of `무스`. The
//! input method composes correctly from the second key on, but it never learned about the
//! first jamo. A bare winit window shows the same stream, so no window attribute,
//! `set_ime_allowed` timing or focus order can change it.
//!
//! [`FirstKey`] shows that first jamo as a preedit and merges it into the syllable the input
//! method builds from the following keys, using the standard 2-set composition. It lives only
//! until the input method delivers a whole syllable (or anything unexpected), and every
//! doubtful event flushes the held text unchanged, so a character is never lost. When the
//! input method works from the first key (`Ime::Enabled` arrives before any raw jamo) the
//! repair is disarmed for good.

use winit::event::Ime;

/// What to do with a key press after [`FirstKey::key`] looked at it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum KeyVerdict {
    /// Deliver these events first, then handle the key normally.
    Pass(Vec<Ime>),
    /// The key was consumed; deliver these events instead.
    Handled(Vec<Ime>),
}

/// The first-key repair state (see the module docs).
#[derive(Debug)]
pub(super) struct FirstKey {
    /// No input-method event was seen yet in this process.
    armed: bool,
    shadow: Option<Shadow>,
}

impl FirstKey {
    pub(super) fn new() -> Self {
        Self {
            armed: true,
            shadow: None,
        }
    }

    /// A key press with `text` (no backspace text). `plain` is false when the key is
    /// not ordinary typing (input method off, or ctrl/alt/cmd held).
    pub(super) fn key(&mut self, text: Option<&str>, backspace: bool, plain: bool) -> KeyVerdict {
        if let Some(mut shadow) = self.shadow.take() {
            let (verdict, done) = shadow.on_key(backspace);
            if done {
                self.armed = false;
            } else {
                self.shadow = Some(shadow);
            }
            return verdict;
        }
        if !self.armed || !plain || backspace {
            return KeyVerdict::Pass(Vec::new());
        }
        let mut chars = text.unwrap_or_default().chars();
        let (Some(first), None) = (chars.next(), chars.next()) else {
            return KeyVerdict::Pass(Vec::new());
        };
        if lead_index(first).is_none() && !is_vowel(first) {
            return KeyVerdict::Pass(Vec::new());
        }
        let shadow = Shadow::start(first);
        let shown = shadow.display();
        self.shadow = Some(shadow);
        KeyVerdict::Handled(vec![preedit(&shown)])
    }

    /// An input-method event; returns the events to act on instead.
    pub(super) fn ime(&mut self, event: Ime) -> Vec<Ime> {
        let Some(mut shadow) = self.shadow.take() else {
            // Any input-method event means the first key was not lost.
            if !matches!(event, Ime::Disabled) {
                self.armed = false;
            }
            return vec![event];
        };
        let (out, done) = shadow.on_ime(event);
        if done {
            self.armed = false;
        } else {
            self.shadow = Some(shadow);
        }
        out
    }

    /// Commit whatever is held (window lost focus, pointer press).
    pub(super) fn flush(&mut self) -> Vec<Ime> {
        let Some(shadow) = self.shadow.take() else {
            return Vec::new();
        };
        self.armed = false;
        shadow.finish(false)
    }
}

fn preedit(text: &str) -> Ime {
    if text.is_empty() {
        Ime::Preedit(String::new(), None)
    } else {
        Ime::Preedit(text.to_owned(), Some((text.len(), text.len())))
    }
}

/// The syllable the user has typed so far, jamo by jamo.
#[derive(Debug, Clone, Default)]
struct Syllable {
    lead: Option<char>,
    vowel: Option<char>,
    /// One simple final, or two jamo that form a compound final.
    tail: Vec<char>,
}

impl Syllable {
    fn is_empty(&self) -> bool {
        self.lead.is_none() && self.vowel.is_none() && self.tail.is_empty()
    }

    fn text(&self) -> String {
        let tail = match self.tail.as_slice() {
            [] => Some(None),
            [one] => tail_index(*one).map(Some),
            [a, b] => compound_tail(*a, *b).and_then(tail_index).map(Some),
            _ => None,
        };
        let composed = match (self.lead, self.vowel, tail) {
            (Some(lead), Some(vowel), Some(tail)) => lead_index(lead)
                .zip(vowel_index(vowel))
                .and_then(|(l, v)| char::from_u32(0xAC00 + (l * 21 + v) * 28 + tail.unwrap_or(0))),
            _ => None,
        };
        match composed {
            Some(c) => c.to_string(),
            // Not a whole syllable: the bare jamo, never dropped.
            None => self
                .lead
                .into_iter()
                .chain(self.vowel)
                .chain(self.tail.iter().copied())
                .collect(),
        }
    }

    /// Remove the last typed jamo (compound vowels step back one jamo).
    fn pop(&mut self) {
        if self.tail.pop().is_some() {
            return;
        }
        if let Some(vowel) = self.vowel.take() {
            self.vowel = split_vowel(vowel);
        } else {
            self.lead = None;
        }
    }
}

/// The held first syllable and how it lines up with the input method's own composition.
#[derive(Debug)]
struct Shadow {
    syllable: Syllable,
    /// The input method currently holds the last jamo as its marked text.
    live: bool,
    /// The vowel the input method last showed as marked text.
    ime_vowel: Option<char>,
    /// The previous event was a commit; its trailing `Preedit("")` is not a clear.
    after_commit: bool,
    /// State before a provisional `Preedit("")` pop; a commit right after restores it.
    popped: Option<Syllable>,
}

impl Shadow {
    fn start(first: char) -> Self {
        let mut syllable = Syllable::default();
        if is_vowel(first) {
            syllable.vowel = Some(first);
        } else {
            syllable.lead = Some(first);
        }
        Self {
            syllable,
            live: false,
            ime_vowel: None,
            after_commit: false,
            popped: None,
        }
    }

    fn display(&self) -> String {
        self.syllable.text()
    }

    /// The events that commit the held text. `drop_live` leaves the jamo the input
    /// method still holds to the input method.
    fn finish(&self, drop_live: bool) -> Vec<Ime> {
        let mut syllable = self.syllable.clone();
        if drop_live && self.live {
            syllable.pop();
        }
        let text = syllable.text();
        let mut out = vec![preedit("")];
        if !text.is_empty() {
            out.push(Ime::Commit(text));
        }
        out
    }

    fn on_key(&mut self, backspace: bool) -> (KeyVerdict, bool) {
        self.popped = None;
        self.after_commit = false;
        if backspace {
            self.syllable.pop();
            self.live = false;
            self.ime_vowel = None;
            let shown = self.display();
            return (
                KeyVerdict::Handled(vec![preedit(&shown)]),
                self.syllable.is_empty(),
            );
        }
        let out = self.finish(true);
        (KeyVerdict::Pass(out), true)
    }

    /// Returns the events to act on and whether the repair is over.
    fn on_ime(&mut self, event: Ime) -> (Vec<Ime>, bool) {
        let popped = self.popped.take();
        let after_commit = std::mem::take(&mut self.after_commit);
        let event = match event {
            Ime::Commit(text) => return self.on_commit(text, popped),
            other => other,
        };
        if popped.is_some() && self.syllable.is_empty() {
            // The provisional pop was a backspace that emptied the syllable.
            return (vec![event], true);
        }
        match event {
            Ime::Enabled => {
                self.popped = popped;
                self.after_commit = after_commit;
                (vec![Ime::Enabled], false)
            }
            Ime::Disabled => (self.flush_then(Ime::Disabled), true),
            Ime::Preedit(text, cursor) => self.on_preedit(text, cursor, after_commit),
            Ime::Commit(text) => (self.flush_then(Ime::Commit(text)), true),
        }
    }

    fn flush_then(&mut self, event: Ime) -> Vec<Ime> {
        let mut out = self.finish(false);
        out.push(event);
        out
    }

    fn on_commit(&mut self, text: String, popped: Option<Syllable>) -> (Vec<Ime>, bool) {
        if let Some(before) = popped {
            self.syllable = before;
        }
        let mut chars = text.chars();
        if !chars.next().is_some_and(is_jamo) {
            return (self.flush_then(Ime::Commit(text)), true);
        }
        let rest = chars.as_str();
        if rest.is_empty() {
            // The input method committed its jamo; keep holding the syllable.
            self.live = false;
            self.ime_vowel = None;
            self.after_commit = true;
            let shown = self.display();
            return (vec![preedit(&shown)], false);
        }
        let committed = format!("{}{rest}", self.syllable.text());
        (vec![preedit(""), Ime::Commit(committed)], true)
    }

    fn on_preedit(
        &mut self,
        text: String,
        cursor: Option<(usize, usize)>,
        after_commit: bool,
    ) -> (Vec<Ime>, bool) {
        if text.is_empty() {
            if after_commit {
                return (Vec::new(), false);
            }
            // A backspace, or the clear before a commit (a commit restores this).
            self.popped = Some(self.syllable.clone());
            self.syllable.pop();
            self.live = false;
            self.ime_vowel = None;
            let shown = self.display();
            return (vec![preedit(&shown)], false);
        }
        let mut chars = text.chars();
        let head = chars.next().unwrap_or('\0');
        let rest = chars.as_str().to_owned();
        let held = &mut self.syllable;
        if is_vowel(head) {
            // macOS repeats the marked text; the repeat changes nothing.
            let repeated = self.live && self.ime_vowel == Some(head);
            let accepted = if repeated {
                true
            } else if held.tail.is_empty() {
                match (held.vowel, self.live) {
                    (None, _) | (Some(_), true) => {
                        held.vowel = Some(head);
                        true
                    }
                    (Some(vowel), false) => compound_vowel(vowel, head).is_some_and(|joined| {
                        held.vowel = Some(joined);
                        true
                    }),
                }
            } else {
                false
            };
            if accepted {
                self.live = true;
                self.ime_vowel = Some(head);
                let shown = format!("{}{rest}", self.display());
                return (vec![preedit(&shown)], false);
            }
        } else if is_consonant(head) {
            // macOS repeats the marked text; the repeat changes nothing.
            let repeated = self.live && held.tail.last() == Some(&head);
            let fits = held.lead.is_some() && held.vowel.is_some() && !self.live;
            let accepted = repeated
                || (fits
                    && match held.tail.as_slice() {
                        [] => tail_index(head).is_some(),
                        [one] => compound_tail(*one, head).is_some(),
                        _ => false,
                    });
            if accepted {
                if !repeated {
                    held.tail.push(head);
                }
                self.live = true;
                let shown = format!("{}{rest}", self.display());
                return (vec![preedit(&shown)], false);
            }
        } else if let Some(lead) = syllable_lead(head) {
            // The vowel after a final: the final moves into the input method's syllable.
            if self.live && held.tail.last() == Some(&lead) {
                held.tail.pop();
            }
        }
        let mut out = self.finish(false);
        out.push(Ime::Preedit(text, cursor));
        (out, true)
    }
}

fn is_vowel(c: char) -> bool {
    vowel_index(c).is_some()
}

fn is_consonant(c: char) -> bool {
    ('\u{3131}'..='\u{314E}').contains(&c)
}

fn is_jamo(c: char) -> bool {
    is_vowel(c) || is_consonant(c)
}

fn vowel_index(c: char) -> Option<u32> {
    (('\u{314F}'..='\u{3163}').contains(&c)).then(|| c as u32 - 0x314F)
}

const LEADS: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

fn lead_index(c: char) -> Option<u32> {
    LEADS.iter().position(|lead| *lead == c).map(|i| i as u32)
}

/// Finals in syllable order, starting at index 1.
const TAILS: [char; 27] = [
    'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ',
    'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

fn tail_index(c: char) -> Option<u32> {
    TAILS
        .iter()
        .position(|tail| *tail == c)
        .map(|i| i as u32 + 1)
}

fn compound_tail(a: char, b: char) -> Option<char> {
    Some(match (a, b) {
        ('ㄱ', 'ㅅ') => 'ㄳ',
        ('ㄴ', 'ㅈ') => 'ㄵ',
        ('ㄴ', 'ㅎ') => 'ㄶ',
        ('ㄹ', 'ㄱ') => 'ㄺ',
        ('ㄹ', 'ㅁ') => 'ㄻ',
        ('ㄹ', 'ㅂ') => 'ㄼ',
        ('ㄹ', 'ㅅ') => 'ㄽ',
        ('ㄹ', 'ㅌ') => 'ㄾ',
        ('ㄹ', 'ㅍ') => 'ㄿ',
        ('ㄹ', 'ㅎ') => 'ㅀ',
        ('ㅂ', 'ㅅ') => 'ㅄ',
        _ => return None,
    })
}

fn compound_vowel(a: char, b: char) -> Option<char> {
    Some(match (a, b) {
        ('ㅗ', 'ㅏ') => 'ㅘ',
        ('ㅗ', 'ㅐ') => 'ㅙ',
        ('ㅗ', 'ㅣ') => 'ㅚ',
        ('ㅜ', 'ㅓ') => 'ㅝ',
        ('ㅜ', 'ㅔ') => 'ㅞ',
        ('ㅜ', 'ㅣ') => 'ㅟ',
        ('ㅡ', 'ㅣ') => 'ㅢ',
        _ => return None,
    })
}

/// The vowel left after one backspace on `vowel`.
fn split_vowel(vowel: char) -> Option<char> {
    match vowel {
        'ㅘ' | 'ㅙ' | 'ㅚ' => Some('ㅗ'),
        'ㅝ' | 'ㅞ' | 'ㅟ' => Some('ㅜ'),
        'ㅢ' => Some('ㅡ'),
        _ => None,
    }
}

/// The compatibility jamo of the initial consonant of a precomposed syllable.
fn syllable_lead(c: char) -> Option<char> {
    let code = (c as u32)
        .checked_sub(0xAC00)
        .filter(|code| *code < 11_172)?;
    LEADS.get((code / 588) as usize).copied()
}
