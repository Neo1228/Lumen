//! Command lines typed into the integrated terminal, written for the shell that reads them.
//! Windows terminals run `cmd` or PowerShell by default, which do not read POSIX quoting.

/// The command language of the terminal's shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// `sh`, `bash`, `zsh`, `fish` and Git Bash.
    Posix,
    Cmd,
    PowerShell,
}

impl Dialect {
    /// The dialect of a shell given by program name or path.
    pub(crate) fn of(program: &str) -> Self {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = name.to_ascii_lowercase();
        match name.strip_suffix(".exe").unwrap_or(&name) {
            "cmd" => Self::Cmd,
            "powershell" | "pwsh" => Self::PowerShell,
            _ => Self::Posix,
        }
    }

    /// One argument, kept as a single word and not expanded.
    pub(crate) fn quote(self, word: &str) -> String {
        // PowerShell reads `a,b` as a list, `@a` as splatting and splits `-a.b` in two.
        let extra = match self {
            Self::PowerShell => "_-./=:+",
            Self::Posix | Self::Cmd => "_-./=:@+,",
        };
        let split = self == Self::PowerShell && word.starts_with('-') && word.contains('.');
        let plain = !word.is_empty()
            && !split
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c));
        match self {
            Self::Posix => super::config::quote(word),
            _ if plain => word.to_owned(),
            Self::PowerShell => format!("'{}'", word.replace('\'', "''")),
            Self::Cmd => cmd_quote(word),
        }
    }

    /// The start of a line that runs what follows in `dir`, and nothing if `dir` is missing.
    pub(crate) fn enter(self, dir: &str) -> String {
        match self {
            Self::Posix => format!("cd {} && ", self.quote(dir)),
            Self::Cmd => format!("cd /d {} && ", self.quote(dir)),
            Self::PowerShell => format!(
                "Set-Location -ErrorAction Stop -LiteralPath {}; ",
                self.quote(dir)
            ),
        }
    }

    /// A program followed by arguments, already quoted.
    pub(crate) fn invoke(self, words: &[String]) -> String {
        let line = words.join(" ");
        // PowerShell prints a quoted program name instead of running it without `&`.
        if self == Self::PowerShell && line.starts_with('\'') {
            format!("& {line}")
        } else {
            line
        }
    }

    /// `line`, then a row `marker:<exit status>` once it ends. The echoed input never holds
    /// digits right after `marker:`, so only the output can be read as a status.
    pub(crate) fn with_exit_marker(self, line: &str, marker: &str) -> String {
        match self {
            Self::Posix => {
                // `sh -c`, because fish has no `$?`.
                let inner = format!("( {line} ); printf '\\n{marker}:%s\\n' \"$?\"");
                format!("sh -c {}", self.quote(&inner))
            }
            // Parentheses, or an `||` inside the command would skip both markers.
            Self::Cmd => format!("({line}) && echo {marker}:^0 || echo {marker}:^1"),
            Self::PowerShell => format!(
                "try {{ {line}; $ok = $? }} catch {{ $ok = $false; Write-Error $_ }}; \
                 Write-Output ('{marker}:' + [int](-not $ok))"
            ),
        }
    }
}

/// MSVC runtime quoting, with every `cmd` metacharacter escaped when quotes alone cannot
/// protect the word.
fn cmd_quote(word: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for c in word.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                // Backslashes before a quote are doubled, then the quote is escaped.
                quoted.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        quoted.push(c);
    }
    quoted.extend(std::iter::repeat_n('\\', slashes));
    quoted.push('"');
    if !word.contains(['"', '%']) {
        return quoted;
    }
    let mut escaped = String::with_capacity(quoted.len() * 2);
    for c in quoted.chars() {
        if "()%!^\"<>&|".contains(c) {
            escaped.push('^');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_program_picks_the_dialect() {
        assert_eq!(Dialect::of("C:\\Windows\\system32\\CMD.EXE"), Dialect::Cmd);
        assert_eq!(Dialect::of("pwsh"), Dialect::PowerShell);
        assert_eq!(
            Dialect::of("C:\\Program Files\\Git\\bin\\bash.exe"),
            Dialect::Posix
        );
        assert_eq!(Dialect::of("/bin/zsh"), Dialect::Posix);
    }

    #[test]
    fn words_stay_one_argument_in_windows_shells() {
        assert_eq!(Dialect::Cmd.quote("a b&c"), "\"a b&c\"");
        assert_eq!(Dialect::Cmd.quote("C:\\dir name\\"), "\"C:\\dir name\\\\\"");
        assert_eq!(Dialect::Cmd.quote("%PATH%"), "^\"^%PATH^%^\"");
        assert_eq!(Dialect::PowerShell.quote("it's $x"), "'it''s $x'");
        assert_eq!(Dialect::PowerShell.quote("a,b"), "'a,b'");
        assert_eq!(Dialect::PowerShell.quote("-Dx.y=1"), "'-Dx.y=1'");
        assert_eq!(
            Dialect::PowerShell.invoke(&[Dialect::PowerShell.quote("C:\\a b\\x.exe")]),
            "& 'C:\\a b\\x.exe'"
        );
    }

    #[test]
    fn the_echoed_marker_line_cannot_be_read_as_a_status() {
        for dialect in [Dialect::Posix, Dialect::Cmd, Dialect::PowerShell] {
            let line = dialect.with_exit_marker("build", "__DONE__");
            let typed_digits = line.match_indices("__DONE__:").any(|(at, found)| {
                line[at + found.len()..].starts_with(|c: char| c.is_ascii_digit() || c == '-')
            });
            assert!(!typed_digits, "{line}");
        }
    }
}
