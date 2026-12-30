//! Mermaid diagrams: fenced block extraction, the `mmdc` CLI plan and an SVG cache.
//!
//! Diagrams render through the optional `mmdc` executable when it is installed on PATH; when
//! it is absent the Markdown view keeps the original code block.
//!
//! A diagram comes from a file or a model and `mmdc` draws it in a browser, so by default that
//! browser gets no network: nothing the diagram names is fetched until the user asks for it.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_core::proc::{WaitOutcome, wait_bounded};

/// Browser settings that leave the renderer no network: every request goes to a closed local
/// proxy (loopback included) and no host name resolves. The page itself loads from disk.
const OFFLINE_PUPPETEER: &str = r#"{"args":["--proxy-server=http://127.0.0.1:9","--proxy-bypass-list=<-loopback>","--host-resolver-rules=MAP * ~NOTFOUND","--dns-prefetch-disable"]}"#;

/// What the renderer may reach while drawing a diagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    /// Nothing outside the machine's files.
    Offline,
    /// The user asked for this diagram's remote images and styles.
    Allowed,
}

/// Whether drawing `source` would fetch something: a remote address used by a construct that
/// loads it (an image, a style import or `url()`). A link a reader may click, or an address
/// written in a label, loads nothing.
#[must_use]
pub fn loads_remote(source: &str) -> bool {
    const LOADERS: [&str; 7] = [
        "<img", "<image", "img:", "url(", "@import", "<link", "<iframe",
    ];
    let lower = source.to_ascii_lowercase();
    let drawn: Vec<&str> = lower
        .lines()
        .map(str::trim_start)
        .filter(|line| {
            !line.starts_with("click ") && (!line.starts_with("%%") || line.starts_with("%%{"))
        })
        .collect();
    let drawn = drawn.join("\n");
    let remote = [
        "http://", "https://", "ftp://", "=\"//", "='//", "(//", ": \"//",
    ]
    .iter()
    .any(|start| drawn.contains(start));
    remote && LOADERS.iter().any(|loader| drawn.contains(loader))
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

/// The `mmdc` arguments that keep its browser off the network.
fn offline_args(work_dir: &Path) -> Result<[String; 2], String> {
    let config = work_dir.join("offline-puppeteer.json");
    fs::write(&config, OFFLINE_PUPPETEER).map_err(|err| format!("mermaid input: {err}"))?;
    Ok(["-p".into(), config.to_string_lossy().into_owned()])
}

/// Command that renders `source` to an SVG file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub input: PathBuf,
    pub output: PathBuf,
}

/// The `mmdc` found on the search path, which may be the repository's own. Its browser profile
/// goes to `scratch` (via `TMPDIR`), which the caller removes, so a killed render leaves no
/// profile folder in the system temp folder.
fn renderer(program: &Path, scratch: &Path) -> std::process::Command {
    let mut command = lumen_core::proc::command(program);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    // Node reads TMPDIR on Unix and TEMP/TMP on Windows.
    for name in ["TMPDIR", "TEMP", "TMP"] {
        command.env(name, scratch);
    }
    command
}

/// The per-render scratch folder under `work_dir`.
fn scratch_dir(work_dir: &Path, sequence: u64) -> PathBuf {
    work_dir.join(format!("scratch-{sequence}"))
}

/// Create the scratch folder of one render.
fn make_scratch(work_dir: &Path, sequence: u64) -> Result<PathBuf, String> {
    let scratch = scratch_dir(work_dir, sequence);
    fs::create_dir_all(&scratch).map_err(|err| format!("mermaid scratch: {err}"))?;
    Ok(scratch)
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

/// Render `source` to SVG with `mmdc`, without network; `Ok(None)` when `mmdc` is not installed.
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
    let scratch = make_scratch(work_dir, sequence)?;
    let mut child = renderer(&plan.program, &scratch)
        .args(&plan.args)
        .args(offline_args(work_dir)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot start mmdc: {err}"))?;
    let outcome = wait_bounded(&mut child, Duration::from_secs(20));
    let _ = fs::remove_file(&plan.input);
    let _ = fs::remove_dir_all(&scratch);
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
    network: Network,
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
    if network == Network::Offline {
        plan.args.extend(offline_args(work_dir)?);
    }
    fs::write(&plan.input, source).map_err(|err| format!("mermaid input: {err}"))?;
    let scratch = make_scratch(work_dir, sequence)?;
    let mut child = renderer(&plan.program, &scratch)
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot start mmdc: {err}"))?;
    let outcome = wait_bounded(&mut child, Duration::from_secs(30));
    let _ = fs::remove_file(&plan.input);
    let _ = fs::remove_dir_all(&scratch);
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
    use lumen_common::testutil::TestDir;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[cfg(unix)]
    #[test]
    fn the_renderer_gets_no_lumen_secret() {
        use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};
        if rerun_with_secrets(module_path!(), "the_renderer_gets_no_lumen_secret") {
            return;
        }
        let dir = TestDir::new("mmd-env");
        renderer(&env_dumper(&dir), &dir.join("scratch"))
            .status()
            .expect("run");
        assert_clean(&dir);
    }

    #[test]
    fn the_renderer_keeps_its_browser_profile_in_the_scratch_folder() {
        let scratch = Path::new("/tmp/w/scratch-3");
        let command = renderer(Path::new("/bin/mmdc"), scratch);
        let tmpdir = command
            .get_envs()
            .find(|(key, _)| *key == "TMPDIR")
            .and_then(|(_, value)| value);
        assert_eq!(tmpdir, Some(scratch.as_os_str()));
        assert_eq!(scratch_dir(Path::new("/tmp/w"), 3), scratch);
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

    #[cfg(unix)]
    #[test]
    fn the_renderer_gets_no_network_unless_it_was_asked_for() {
        let work = TestDir::new("mmd-offline");
        let tools = TestDir::new("mmd-offline-tools");
        let fake = tools.join("mmdc");
        // Records its arguments, then writes a PNG signature where `-o` points.
        fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nprintf '\\211PNG\\r\\n\\032\\n' > \"$out\"\n",
        )
        .expect("script");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("chmod");
        let args = |network| {
            render_png("graph TD\nA-->B", &[tools.to_path_buf()], &work, 1, network)
                .expect("render")
                .expect("png");
            fs::read_to_string(tools.join("mmdc.args")).expect("args")
        };
        let offline = args(Network::Offline);
        let config = work.join("offline-puppeteer.json");
        assert!(
            offline.contains(&format!("-p\n{}\n", config.display())),
            "{offline}"
        );
        let settings = fs::read_to_string(config).expect("config");
        assert!(settings.contains("--proxy-server=http://127.0.0.1:9"));
        assert!(settings.contains("--proxy-bypass-list=<-loopback>"));
        assert!(!args(Network::Allowed).contains("-p\n"));
    }

    #[test]
    fn only_constructs_that_fetch_count_as_remote_content() {
        for source in [
            "graph TD\nA[\"<img src='https://host.invalid/x.png'/>\"]",
            "flowchart TD\nA@{ img: \"https://host.invalid/x.png\" }",
            "flowchart TD\nA@{ img: \"//host.invalid/x.png\" }",
            "%%{init: {\"themeCSS\": \"@import url(https://host.invalid/a.css);\"}}%%\ngraph TD\nA",
            "graph TD\nA\nstyle A fill:url(HTTP://host.invalid/p)",
        ] {
            assert!(loads_remote(source), "{source}");
        }
        for source in [
            "graph TD\nA-->B",
            "graph TD\nA[Read https://host.invalid/docs]",
            "graph TD\nA\nclick A \"https://host.invalid\" \"Open\"",
            "%% see <img src=https://host.invalid/x>\ngraph TD\nA",
            "graph TD\nA[\"<img src='data:image/png;base64,AA=='/>\"]",
        ] {
            assert!(!loads_remote(source), "{source}");
        }
    }
}
