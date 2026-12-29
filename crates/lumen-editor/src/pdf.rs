//! PDF metadata and external page rendering with a small bounded cache.
//!
//! Lumen renders PDF pages with whichever external rasterizer is installed (`pdftoppm` from
//! poppler, `mutool` from MuPDF, or macOS `qlmanage` for the first page), into PNG files read
//! and cached in memory. When none is available the metadata parsed here is shown instead.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, UNIX_EPOCH};

use lumen_core::proc::{WaitOutcome, wait_bounded};

/// External PDF rasterizers in preference order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PdfTool {
    Pdftoppm,
    Mutool,
    QuickLook,
}

impl PdfTool {
    /// Program name looked up on PATH.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Pdftoppm => "pdftoppm",
            Self::Mutool => "mutool",
            Self::QuickLook => "qlmanage",
        }
    }
}

/// Document metadata readable without rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfInfo {
    pub pages: usize,
    pub title: Option<String>,
    pub version: Option<String>,
    pub encrypted: bool,
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn count_pages(bytes: &[u8]) -> usize {
    // Count `/Type /Page` objects whose name is not `/Pages`.
    let mut count = 0;
    let mut at = 0;
    while let Some(found) = find_subslice(&bytes[at..], b"/Type") {
        let start = at + found + b"/Type".len();
        let mut rest = &bytes[start..];
        let skip = rest
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        rest = &rest[skip..];
        if let Some(after) = rest.strip_prefix(b"/Page")
            && !after
                .first()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
        {
            count += 1;
        }
        at = start;
    }
    count
}

/// Unescape a literal PDF string (`(...)` contents).
fn decode_pdf_string(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        let byte = raw[i];
        if byte == b'\\' && i + 1 < raw.len() {
            i += 1;
            match raw[i] {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'(' => out.push('('),
                b')' => out.push(')'),
                b'\\' => out.push('\\'),
                digit @ b'0'..=b'7' => {
                    let mut value = u32::from(digit - b'0');
                    let mut consumed = 1;
                    while consumed < 3 && i + 1 < raw.len() && (b'0'..=b'7').contains(&raw[i + 1]) {
                        i += 1;
                        consumed += 1;
                        value = value * 8 + u32::from(raw[i] - b'0');
                    }
                    if let Some(ch) = char::from_u32(value & 0xFF) {
                        out.push(ch);
                    }
                }
                other => out.push(char::from(other)),
            }
        } else if byte.is_ascii() {
            out.push(char::from(byte));
        } else {
            out.push(char::REPLACEMENT_CHARACTER);
        }
        i += 1;
    }
    out
}

fn title_from_info(bytes: &[u8]) -> Option<String> {
    let at = find_subslice(bytes, b"/Title")?;
    let mut rest = &bytes[at + b"/Title".len()..];
    let skip = rest
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count();
    rest = &rest[skip..];
    if rest.first() == Some(&b'(') {
        let mut depth = 0usize;
        let mut end = 0usize;
        let mut escaped = false;
        for (index, byte) in rest.iter().enumerate().skip(1) {
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'\\' => escaped = true,
                b'(' => depth += 1,
                b')' if depth == 0 => {
                    end = index;
                    break;
                }
                b')' => depth -= 1,
                _ => {}
            }
        }
        if end > 0 {
            let text = decode_pdf_string(&rest[1..end]);
            let text = text
                .trim_matches(['\u{feff}', '\u{fffe}'])
                .trim()
                .to_owned();
            return (!text.is_empty()).then_some(text);
        }
    }
    None
}

/// Read the header version, page count, title and encryption flag from PDF bytes.
pub fn pdf_info(bytes: &[u8]) -> PdfInfo {
    let version = bytes
        .windows(8)
        .position(|window| window.starts_with(b"%PDF-"))
        .map(|at| {
            bytes[at + 5..]
                .iter()
                .take(3)
                .map(|byte| char::from(*byte))
                .collect::<String>()
        })
        .filter(|version| version.starts_with('1') || version.starts_with('2'));
    PdfInfo {
        pages: count_pages(bytes),
        title: title_from_info(bytes),
        version,
        encrypted: find_subslice(bytes, b"/Encrypt").is_some(),
    }
}

/// Locate the first available rasterizer among `search_dirs` (PATH directories).
pub fn find_tool(search_dirs: &[PathBuf]) -> Option<(PdfTool, PathBuf)> {
    for tool in [PdfTool::Pdftoppm, PdfTool::Mutool, PdfTool::QuickLook] {
        for dir in search_dirs {
            let candidate = dir.join(tool.program());
            if is_executable(&candidate) {
                return Some((tool, candidate));
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// A renderer invocation and the PNG file it produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub output: PathBuf,
}

/// Build the command that renders `page` (1-based) at `dpi` into `out_dir`.
///
/// Returns `None` for a Quick Look request past the first page.
pub fn render_plan(
    tool: PdfTool,
    program: &Path,
    pdf: &Path,
    page: usize,
    dpi: u32,
    out_dir: &Path,
) -> Option<RenderPlan> {
    let page = page.max(1);
    let dpi = dpi.clamp(24, 600);
    let stem = pdf
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.pdf".to_owned());
    match tool {
        PdfTool::Pdftoppm => {
            let prefix = out_dir.join(format!("page-{page}-{dpi}"));
            let output = PathBuf::from(format!("{}.png", prefix.display()));
            Some(RenderPlan {
                program: program.to_path_buf(),
                args: vec![
                    "-png".to_owned(),
                    "-r".to_owned(),
                    dpi.to_string(),
                    "-f".to_owned(),
                    page.to_string(),
                    "-l".to_owned(),
                    page.to_string(),
                    "-singlefile".to_owned(),
                    pdf.to_string_lossy().into_owned(),
                    prefix.to_string_lossy().into_owned(),
                ],
                output,
            })
        }
        PdfTool::Mutool => {
            let output = out_dir.join(format!("page-{page}-{dpi}.png"));
            Some(RenderPlan {
                program: program.to_path_buf(),
                args: vec![
                    "draw".to_owned(),
                    "-q".to_owned(),
                    "-r".to_owned(),
                    dpi.to_string(),
                    "-o".to_owned(),
                    output.to_string_lossy().into_owned(),
                    pdf.to_string_lossy().into_owned(),
                    page.to_string(),
                ],
                output,
            })
        }
        PdfTool::QuickLook => {
            if page != 1 {
                return None;
            }
            Some(RenderPlan {
                program: program.to_path_buf(),
                args: vec![
                    "-t".to_owned(),
                    "-s".to_owned(),
                    ((u64::from(dpi) * 8).min(4096)).to_string(),
                    "-o".to_owned(),
                    out_dir.to_string_lossy().into_owned(),
                    pdf.to_string_lossy().into_owned(),
                ],
                output: out_dir.join(format!("{stem}.png")),
            })
        }
    }
}

/// Run a plan and return the PNG bytes; the temporary output file is removed.
pub fn run_plan(plan: &RenderPlan) -> Result<Vec<u8>, String> {
    let mut command = lumen_core::proc::command(&plan.program);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    command
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // A renderer that was just installed can still be open for writing in another process.
    let mut spawned = command.spawn();
    for _ in 0..20 {
        match &spawned {
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10));
                spawned = command.spawn();
            }
            _ => break,
        }
    }
    let mut child = spawned.map_err(|err| format!("cannot start renderer: {err}"))?;
    match wait_bounded(&mut child, Duration::from_secs(15)) {
        WaitOutcome::Exited(status) if !status.success() => {
            let _ = fs::remove_file(&plan.output);
            return Err(format!("pdf renderer exited with {status}"));
        }
        WaitOutcome::TimedOut => {
            let _ = fs::remove_file(&plan.output);
            return Err("pdf renderer timed out".into());
        }
        WaitOutcome::Failed(err) => {
            let _ = fs::remove_file(&plan.output);
            return Err(format!("pdf renderer failed: {err}"));
        }
        WaitOutcome::Exited(_) => {}
    }
    let bytes = fs::read(&plan.output).map_err(|err| format!("renderer output: {err}"))?;
    let _ = fs::remove_file(&plan.output);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(bytes)
    } else {
        Err("renderer did not write a PNG".into())
    }
}

/// Render one page with the first installed tool; `Err` when none can render it.
pub fn render_page(
    pdf: &Path,
    page: usize,
    dpi: u32,
    out_dir: &Path,
    search_dirs: &[PathBuf],
) -> Result<(Vec<u8>, PdfTool), String> {
    let (tool, program) =
        find_tool(search_dirs).ok_or_else(|| "No PDF renderer is installed".to_owned())?;
    let plan = render_plan(tool, &program, pdf, page, dpi, out_dir)
        .ok_or_else(|| "This renderer only supports the first page".to_owned())?;
    Ok((run_plan(&plan)?, tool))
}

/// Cache key: file path, modification time, page and DPI.
pub type PdfCacheKey = (PathBuf, u64, u32, u32);

/// Build a cache key for `pdf` and return `None` when the file cannot be stat'ed.
pub fn cache_key(pdf: &Path, page: usize, dpi: u32) -> Option<PdfCacheKey> {
    let meta = fs::metadata(pdf).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs());
    Some((pdf.to_path_buf(), mtime, page as u32, dpi))
}

/// Bounded FIFO cache of rendered page PNGs.
#[derive(Debug)]
pub struct PdfPageCache {
    capacity: usize,
    entries: VecDeque<(PdfCacheKey, Vec<u8>)>,
}

impl PdfPageCache {
    /// Cache holding at most `capacity` rendered pages.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    /// Number of cached pages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no page is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Fetch a cached page, moving it to the newest position.
    pub fn get(&mut self, key: &PdfCacheKey) -> Option<Vec<u8>> {
        let index = self.entries.iter().position(|(known, _)| known == key)?;
        let entry = self.entries.remove(index)?;
        let bytes = entry.1.clone();
        self.entries.push_back(entry);
        Some(bytes)
    }

    /// Store a page, evicting the oldest when full.
    pub fn insert(&mut self, key: PdfCacheKey, bytes: Vec<u8>) {
        if let Some(index) = self.entries.iter().position(|(known, _)| known == &key) {
            self.entries.remove(index);
        }
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, bytes));
    }

    /// Drop every cached page.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use lumen_common::testutil::TestDir;

    const PDF_BYTES: &[u8] = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R >> endobj\n4 0 obj << /Type /Page /Parent 2 0 R >> endobj\n5 0 obj << /Title (Quarterly \\(draft\\) report) /Encrypt 1 0 R >> endobj\n";

    #[test]
    fn metadata_counts_pages_reads_title_and_flags_encryption() {
        let info = pdf_info(PDF_BYTES);
        assert_eq!(info.pages, 2);
        assert_eq!(info.version.as_deref(), Some("1.7"));
        assert_eq!(info.title.as_deref(), Some("Quarterly (draft) report"));
        assert!(info.encrypted);
    }

    #[cfg(unix)]
    #[test]
    fn the_renderer_gets_no_lumen_secret() {
        use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};
        if rerun_with_secrets(module_path!(), "the_renderer_gets_no_lumen_secret") {
            return;
        }
        let dir = TestDir::new("pdf-env");
        let plan = RenderPlan {
            program: env_dumper(&dir),
            args: Vec::new(),
            output: dir.join("page.png"),
        };
        assert!(run_plan(&plan).is_err(), "the probe writes no PNG");
        assert_clean(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn discovers_a_tool_and_runs_it_through_the_plan() {
        use std::os::unix::fs::PermissionsExt;
        let tools = TestDir::new("pdf-tools");
        let out = TestDir::new("pdf-out");
        let fake = tools.join("pdftoppm");
        // Fake pdftoppm: last argument is the output prefix; write a PNG beside it.
        fs::write(
            &fake,
            "#!/bin/sh\nprefix=\"\"\nfor arg in \"$@\"; do prefix=\"$arg\"; done\nprintf '\\211PNG\\r\\n\\032\\nFAKE' > \"$prefix.png\"\n",
        )
        .expect("script");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("chmod");
        let search = vec![tools.to_path_buf()];
        let found = find_tool(&search).expect("tool");
        assert_eq!(found.0, PdfTool::Pdftoppm);
        let pdf = tools.join("doc.pdf");
        fs::write(&pdf, PDF_BYTES).expect("pdf");
        let (bytes, tool) = render_page(&pdf, 1, 96, &out, &search).expect("render");
        assert_eq!(tool, PdfTool::Pdftoppm);
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(!out.join("page-1-96.png").exists(), "temp file cleaned");
    }
}
