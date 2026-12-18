//! File Ex commands (`:w`, `:r`) and the `:registers` / `:marks` summaries.

use super::super::super::VimEvent;
use super::super::super::buffer::Buffer;
use super::super::super::ex::RangeSpec;
use super::super::{Cx, Vim};

impl Vim {
    /// `:w` / `:w >> file` / `:{range}w file`: the whole buffer goes to the host's event, a
    /// partial range or append writes through the host directly.
    pub(super) fn ex_write(
        &mut self,
        arg: &str,
        bang: bool,
        range: &RangeSpec,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        // `:w >> file` appends; `:{range}w file` writes some lines; `:w file` the buffer.
        if arg.starts_with('!') {
            return Err("`:w !cmd` is not supported".into());
        }
        let (append, path) = match arg.strip_prefix(">>") {
            Some(rest) => (true, rest.trim().to_owned()),
            None => (false, arg.to_owned()),
        };
        let whole = matches!(range, RangeSpec::None | RangeSpec::All);
        if whole && !append {
            self.events.push(VimEvent::Write {
                path: (!path.is_empty()).then_some(path),
                force: bang,
            });
        } else if path.is_empty() {
            return Err(if append {
                "E32: No file name".into()
            } else {
                "E140: Use ! to write partial buffer".into()
            });
        } else {
            let start = cx.buf.offset_of_line(first);
            let end = cx.buf.after_line(cx.buf.offset_of_line(last));
            let mut text = cx.buf.text[start..end].to_owned();
            if !text.ends_with('\n') {
                text.push('\n');
            }
            self.message = Some(match cx.host.write_file(&path, &text, append, bang) {
                Ok(message) | Err(message) => message,
            });
        }
        Ok(())
    }

    /// `:r [file]`: insert the file after the range's last line.
    pub(super) fn ex_read(
        &mut self,
        arg: &str,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        if arg.starts_with('!') {
            return Err("`:r !cmd` is not supported".into());
        }
        let path = if arg.is_empty() {
            cx.host.file_name().ok_or("E32: No file name")?
        } else {
            arg.to_owned()
        };
        let body = cx.host.read_file(&path)?;
        if body.is_empty() {
            return Ok(());
        }
        let mut text = body;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        let at = if last == usize::MAX {
            0
        } else {
            cx.buf.after_line(cx.buf.offset_of_line(last))
        };
        // The last line may lack its break: the file starts a line of its own.
        if at >= cx.buf.len() && !cx.buf.text.is_empty() && !cx.buf.text.ends_with('\n') {
            let end = cx.buf.len();
            cx.buf.insert(end, "\n");
        }
        let at = at.min(cx.buf.len());
        cx.buf.insert(at, &text);
        // The cursor goes to the last line read.
        let lines = text.matches('\n').count();
        let last_line = cx.buf.offset_of_line(cx.buf.line_of(at) + lines - 1);
        cx.buf.cursor = cx.buf.first_nonblank(last_line);
        self.message = Some(format!("{lines}L, {}B", text.len()));
        Ok(())
    }
    pub(super) fn registers_summary(&self) -> String {
        let mut parts = Vec::new();
        for name in ['"', '0', '1', '-', 'a', 'b', 'c', '.', ':', '/'] {
            let probe = if name == '"' { '0' } else { name };
            if let Some(text) = self.regs.text(probe) {
                let shown: String = text
                    .chars()
                    .take(20)
                    .map(|c| if c == '\n' { '↵' } else { c })
                    .collect();
                parts.push(format!("\"{name} {shown}"));
            }
        }
        if parts.is_empty() {
            "No registers in use".into()
        } else {
            parts.join("  ")
        }
    }
}

pub(super) fn marks_summary(buf: &Buffer) -> String {
    let mut marks: Vec<(char, usize)> = buf
        .marks
        .iter()
        .filter(|(k, _)| (**k as u32) < 0xE000)
        .map(|(k, v)| (*k, buf.line_of(*v) + 1))
        .collect();
    marks.sort_unstable();
    if marks.is_empty() {
        return "No marks set".into();
    }
    marks
        .iter()
        .map(|(k, line)| format!("{k} line {line}"))
        .collect::<Vec<_>>()
        .join("  ")
}
