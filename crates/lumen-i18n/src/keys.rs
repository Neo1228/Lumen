//! Desktop operating systems and the key names printed on their keyboards.

use std::borrow::Cow;

/// A desktop operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopOs {
    Mac,
    Windows,
    Linux,
}

impl DesktopOs {
    /// The system this process runs on; other unixes behave like Linux.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Rewrite Mac key names (`⌘⇧N`, `Cmd+K`) into the ones printed on `os`'s keyboards.
#[must_use]
pub fn localize_keys(text: &str, os: DesktopOs) -> Cow<'_, str> {
    let glyph = |ch: char| matches!(ch, '⌘' | '⇧' | '⌥' | '⌃');
    if os == DesktopOs::Mac {
        return if text.contains("Cmd/Ctrl") {
            Cow::Owned(text.replace("Cmd/Ctrl", "Cmd"))
        } else {
            Cow::Borrowed(text)
        };
    }
    if !text.contains("Cmd") && !text.contains(glyph) {
        return Cow::Borrowed(text);
    }
    let text = text
        .replace("Cmd/Ctrl", "Ctrl")
        .replace("Cmd+", "Ctrl+")
        .replace("Cmd-", "Ctrl-");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if !glyph(ch) {
            out.push(ch);
            continue;
        }
        let mut run = vec![ch];
        while let Some(next) = chars.next_if(|next| glyph(*next)) {
            run.push(next);
        }
        let mut names = Vec::new();
        for (marks, name) in [
            (&['⌘', '⌃'][..], "Ctrl"),
            (&['⌥'][..], "Alt"),
            (&['⇧'][..], "Shift"),
        ] {
            if run.iter().any(|mark| marks.contains(mark)) {
                names.push(name);
            }
        }
        out.push_str(&names.join("+"));
        let mut rest = chars.clone();
        let joins = match (rest.next(), rest.next()) {
            (None, _) => false,
            (Some('-'), Some(after)) => !after.is_alphabetic(),
            (Some(next), _) => !next.is_whitespace() && !matches!(next, '+' | ')' | ','),
        };
        if joins {
            out.push('+');
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_key_names_become_ctrl_names_elsewhere() {
        for os in [DesktopOs::Windows, DesktopOs::Linux] {
            for (from, to) in [
                ("⌘F", "Ctrl+F"),
                ("⌘⇧N", "Ctrl+Shift+N"),
                ("Ctrl+⇧N", "Ctrl+Shift+N"),
                ("⌘⌥T", "Ctrl+Alt+T"),
                ("⌘= / ⌘- now", "Ctrl+= / Ctrl+- now"),
                ("Use ⌘⇧-click", "Use Ctrl+Shift-click"),
                ("Press Cmd+/ to open", "Press Ctrl+/ to open"),
                ("Cmd/Ctrl+K", "Ctrl+K"),
                ("⌘Enter steers", "Ctrl+Enter steers"),
                ("plain text", "plain text"),
            ] {
                assert_eq!(localize_keys(from, os), to, "{from}");
            }
        }
        assert_eq!(localize_keys("⌘⇧N Cmd+K", DesktopOs::Mac), "⌘⇧N Cmd+K");
    }
}
