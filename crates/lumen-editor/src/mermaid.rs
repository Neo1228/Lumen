//! Mermaid diagrams: fenced block extraction, the `mmdc` CLI plan and an SVG cache.
//!
//! Diagrams render through the optional `mmdc` executable when it is installed on PATH; when
//! it is absent the Markdown view keeps the original code block.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use lumen_core::proc::{WaitOutcome, wait_bounded};

/// A fenced Mermaid block inside Markdown text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MermaidBlock {
    /// Zero-based line of the opening fence.
    pub start_line: usize,
    /// Diagram source between the fences.
    pub source: String,
}

fn is_mermaid_language(lang: &str) -> bool {
    matches!(lang.trim().to_ascii_lowercase().as_str(), "mermaid" | "mmd")
}

/// Extract every ```` ```mermaid ```` or ```` ```mmd ```` block from Markdown text.
#[must_use]
pub fn extract_blocks(markdown: &str) -> Vec<MermaidBlock> {
    let mut blocks = Vec::new();
    let mut inside: Option<(usize, bool, Vec<&str>)> = None;
    for (index, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        if let Some((start, mermaid, lines)) = inside.as_mut() {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                if *mermaid {
                    let source = lines.join("\n");
                    if !source.trim().is_empty() {
                        blocks.push(MermaidBlock {
                            start_line: *start,
                            source,
                        });
                    }
                }
                inside = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if is_fence {
            let info = trimmed.trim_start_matches(['`', '~']);
            let lang = info.split_whitespace().next().unwrap_or("");
            inside = Some((index, is_mermaid_language(lang), Vec::new()));
        }
    }
    if let Some((start, true, lines)) = inside {
        let source = lines.join("\n");
        if !source.trim().is_empty() {
            blocks.push(MermaidBlock {
                start_line: start,
                source,
            });
        }
    }
    blocks
}

/// Find an executable named `mmdc` in `search_dirs`.
#[must_use]
pub fn find_mmdc(search_dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in search_dirs {
        let candidate = dir.join("mmdc");
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Some(candidate);
    }
    None
}

/// Command that renders `source` to an SVG file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub input: PathBuf,
    pub output: PathBuf,
}

/// Build the `mmdc` invocation writing into `work_dir`.
#[must_use]
pub fn render_plan(program: &Path, work_dir: &Path, sequence: u64) -> RenderPlan {
    let input = work_dir.join(format!("diagram-{sequence}.mmd"));
    let output = work_dir.join(format!("diagram-{sequence}.svg"));
    RenderPlan {
        program: program.to_path_buf(),
        args: vec![
            "-i".into(),
            input.to_string_lossy().into_owned(),
            "-o".into(),
            output.to_string_lossy().into_owned(),
            "-b".into(),
            "transparent".into(),
        ],
        input,
        output,
    }
}

/// Render `source` to SVG with `mmdc`; `Ok(None)` when `mmdc` is not installed.
pub fn render(
    source: &str,
    search_dirs: &[PathBuf],
    work_dir: &Path,
    sequence: u64,
) -> Result<Option<String>, String> {
    let Some(program) = find_mmdc(search_dirs) else {
        return Ok(None);
    };
    let plan = render_plan(&program, work_dir, sequence);
    fs::write(&plan.input, source).map_err(|err| format!("mermaid input: {err}"))?;
    let mut child = Command::new(&plan.program)
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot start mmdc: {err}"))?;
    let outcome = wait_bounded(&mut child, Duration::from_secs(20));
    let _ = fs::remove_file(&plan.input);
    match outcome {
        WaitOutcome::Exited(status) if !status.success() => {
            let _ = fs::remove_file(&plan.output);
            return Err(format!("mmdc exited with {status}"));
        }
        WaitOutcome::TimedOut => {
            let _ = fs::remove_file(&plan.output);
            return Err("mmdc timed out".into());
        }
        WaitOutcome::Failed(err) => {
            let _ = fs::remove_file(&plan.output);
            return Err(format!("mmdc failed: {err}"));
        }
        WaitOutcome::Exited(_) => {}
    }
    let svg = fs::read_to_string(&plan.output).map_err(|err| format!("mermaid output: {err}"))?;
    let _ = fs::remove_file(&plan.output);
    if svg.contains("<svg") {
        Ok(Some(svg))
    } else {
        Err("mmdc output is not SVG".into())
    }
}

/// Render `source` to a PNG (2x scale, transparent background) with `mmdc`; `Ok(None)` when
/// `mmdc` is not installed. Labels are drawn as text by the browser `mmdc` drives, which the
/// native SVG rasteriser cannot do, so the viewer shows the PNG.
pub fn render_png(
    source: &str,
    search_dirs: &[PathBuf],
    work_dir: &Path,
    sequence: u64,
) -> Result<Option<Vec<u8>>, String> {
    let Some(program) = find_mmdc(search_dirs) else {
        return Ok(None);
    };
    let mut plan = render_plan(&program, work_dir, sequence);
    plan.output = work_dir.join(format!("diagram-{sequence}.png"));
    plan.args = vec![
        "-i".into(),
        plan.input.to_string_lossy().into_owned(),
        "-o".into(),
        plan.output.to_string_lossy().into_owned(),
        "-b".into(),
        "transparent".into(),
        "-s".into(),
        "2".into(),
    ];
    fs::write(&plan.input, source).map_err(|err| format!("mermaid input: {err}"))?;
    let mut child = Command::new(&plan.program)
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot start mmdc: {err}"))?;
    let outcome = wait_bounded(&mut child, Duration::from_secs(30));
    let _ = fs::remove_file(&plan.input);
    let failure = match outcome {
        WaitOutcome::Exited(status) if !status.success() => {
            Some(format!("mmdc exited with {status}"))
        }
        WaitOutcome::TimedOut => Some("mmdc timed out".to_owned()),
        WaitOutcome::Failed(err) => Some(format!("mmdc failed: {err}")),
        WaitOutcome::Exited(_) => None,
    };
    if let Some(message) = failure {
        let _ = fs::remove_file(&plan.output);
        return Err(message);
    }
    let bytes = fs::read(&plan.output).map_err(|err| format!("mermaid output: {err}"))?;
    let _ = fs::remove_file(&plan.output);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(Some(bytes))
    } else {
        Err("mmdc output is not PNG".into())
    }
}

/// FNV-1a hash of a diagram source for the cache key.
#[must_use]
pub fn source_hash(source: &str) -> u64 {
    let mut hash: u64 = 1469598103934665603;
    for byte in source.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}

/// Bounded FIFO cache of rendered diagram SVGs keyed by source hash.
#[derive(Debug, Default)]
pub struct DiagramCache {
    capacity: usize,
    entries: VecDeque<(u64, String)>,
}

impl DiagramCache {
    /// Cache holding at most `capacity` diagrams.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    /// Cached SVG for `source`.
    #[must_use]
    pub fn get(&self, source: &str) -> Option<&str> {
        let key = source_hash(source);
        self.entries
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, svg)| svg.as_str())
    }

    /// Store a rendered diagram, evicting the oldest when full.
    pub fn insert(&mut self, source: &str, svg: String) {
        let key = source_hash(source);
        self.entries.retain(|(known, _)| *known != key);
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, svg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use lumen_core::testutil::TestDir;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn extracts_mermaid_fences_and_ignores_other_languages() {
        let md = "# Doc\n```rust\nfn x() {}\n```\n```mermaid\ngraph TD\nA-->B\n```\n~~~~mmd\npie\n~~~~\n```\n";
        let blocks = extract_blocks(md);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].start_line, 4);
        assert_eq!(blocks[0].source, "graph TD\nA-->B");
        assert_eq!(blocks[1].source, "pie");
    }

    #[test]
    fn plan_writes_temp_input_and_svg_output() {
        let plan = render_plan(Path::new("/bin/mmdc"), Path::new("/tmp/w"), 7);
        assert_eq!(plan.input, Path::new("/tmp/w/diagram-7.mmd"));
        assert_eq!(plan.output, Path::new("/tmp/w/diagram-7.svg"));
        assert_eq!(plan.args[0], "-i");
        assert_eq!(plan.args[2], "-o");
    }

    #[test]
    fn cache_is_bounded_and_hits_by_source() {
        let mut cache = DiagramCache::new(2);
        cache.insert("a", "<svg>a</svg>".into());
        cache.insert("b", "<svg>b</svg>".into());
        assert_eq!(cache.get("a"), Some("<svg>a</svg>"));
        cache.insert("c", "<svg>c</svg>".into());
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.get("b"), Some("<svg>b</svg>"));
        assert_eq!(cache.get("c"), Some("<svg>c</svg>"));
    }

    #[cfg(unix)]
    #[test]
    fn absent_mmdc_falls_back_and_a_fake_mmdc_renders_svg() {
        let work = TestDir::new("mmd-work");
        let empty = TestDir::new("mmd-empty");
        let result = render("graph TD\nA-->B", &[empty.to_path_buf()], &work, 1).expect("no tool");
        assert!(result.is_none());

        let tools = TestDir::new("mmd-tools");
        let fake = tools.join("mmdc");
        fs::write(
            &fake,
            "#!/bin/sh\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nprintf '<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>' > \"$out\"\n",
        )
        .expect("script");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("chmod");
        let svg = render("graph TD\nA-->B", &[tools.to_path_buf()], &work, 2)
            .expect("render")
            .expect("svg");
        assert!(svg.contains("<svg"));
        assert!(!work.join("diagram-2.mmd").exists());
        assert!(!work.join("diagram-2.svg").exists());
    }
}
