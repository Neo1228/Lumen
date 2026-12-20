//! Every scene renders the same bytes however slowly the machine runs.
//!
//! Each scene is rendered three times in process through the same headless path as
//! `lumen --scene NAME --tree`: undisturbed; with every background job starting late and the
//! ticks at an uneven pace; and with the wall clock 1.6 s on before the first poll. The painted
//! primitives and the element tree must come out identical. A scene that shows a spinner, a
//! half-loaded list or a "Working…" status in one render and the settled state in another is a
//! flaky scene.
//!
//! Only what is inherently live is left out of the comparison, and only for scenes that show it:
//! the rows of a running terminal (what the shell printed before the snapshot) and the
//! wall-clock seconds inside session ids.

use super::*;
use lumen_core::jobs::set_worker_start_delay;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const SIZE: (f32, f32) = (1512.0, 948.0);
const SCALE: f32 = 2.0;

/// How one render is disturbed.
struct Disturbance {
    /// Every background job starts this late (a saturated machine).
    worker_delay: Duration,
    /// Each tick sleeps up to this many milliseconds first.
    tick_jitter_ms: u32,
    /// The first tick waits this long (the wall clock moves while the scene is on screen).
    first_tick_pause: Duration,
}

const NONE: Disturbance = Disturbance {
    worker_delay: Duration::ZERO,
    tick_jitter_ms: 0,
    first_tick_pause: Duration::ZERO,
};

const RUNS: [Disturbance; 3] = [
    NONE,
    // Workers late and the ticks at an uneven pace.
    Disturbance {
        worker_delay: Duration::from_millis(120),
        tick_jitter_ms: 7,
        ..NONE
    },
    // The wall clock 1.6 s on (past the 1.5 s copy feedback and any elapsed-seconds counter)
    // before the scene is first polled, with workers a little late.
    Disturbance {
        worker_delay: Duration::from_millis(25),
        tick_jitter_ms: 2,
        first_tick_pause: Duration::from_millis(1600),
    },
];

static TICK_JITTER_MS: AtomicU32 = AtomicU32::new(0);
static FIRST_TICK_PAUSE_MS: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);

/// `State::tick` after a pseudo-random pause, so the polling cadence differs between renders.
fn jittered_tick(state: &mut State) -> bool {
    let pause = FIRST_TICK_PAUSE_MS.swap(0, Ordering::Relaxed);
    if pause > 0 {
        std::thread::sleep(Duration::from_millis(u64::from(pause)));
    }
    let limit = TICK_JITTER_MS.load(Ordering::Relaxed);
    if limit > 0 {
        let ms = TICKS.fetch_add(1, Ordering::Relaxed) % (limit + 1);
        std::thread::sleep(Duration::from_millis(u64::from(ms)));
    }
    state.tick()
}

/// What a render leaves behind for comparison.
struct Render {
    scene: lumen_framework::Scene,
    tree: String,
    /// The scene shows rows of a live terminal, so its painted text is not comparable.
    live_terminal: bool,
}

/// A scratch directory under `/tmp`, outside any checkout: a workspace inside another repository
/// (agents point `TMPDIR` into one) would show that repository's branch and dirty count, and
/// start its pull-request lookup, which moves as files are edited and needs the network.
fn scratch_dir() -> TempDir {
    lumen_core::testutil::short_temp_dir()
}

/// The workspace the gate renders in: small fixed files the viewer and editor scenes open.
fn write_workspace(ws: &Path) {
    let write = |path: &str, text: &str| {
        let path = ws.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create workspace dir");
        }
        std::fs::write(path, text).expect("write workspace file");
    };
    write("README.md", "# gate\n");
    write("src/main.rs", "fn main() {}\n");
    write("Cargo.toml", "[package]\nname = \"gate\"\n");
    write("docs/notes.md", "notes\n");
    write(
        "crates/framework/src/lib.rs",
        "pub fn gate() -> u32 {\n    let a = 1;\n    let b = 2;\n    a + b\n}\n",
    );
    write(
        "docs/guide/files.md",
        "# Files\n\nThe gate workspace is fixed.\n",
    );
    write(
        "crates/lumen-editor/src/fold.rs",
        "pub fn fold_ranges(lines: &[String]) -> Vec<(usize, usize)> {\n    let mut stack = Vec::new();\n    let mut ranges = Vec::new();\n    for (index, line) in lines.iter().enumerate() {\n        for ch in line.chars() {\n            if ch == '{' {\n                stack.push(index);\n            } else if ch == '}'\n                && let Some(open) = stack.pop()\n            {\n                ranges.push((open, index));\n            }\n        }\n    }\n    ranges\n}\n\npub fn line_count(text: &str) -> usize {\n    text.lines().count()\n}\n",
    );
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/lumen-editor/tests/fixtures");
    for name in ["photo.jpg", "photo.webp"] {
        let target = ws.join("crates/lumen-editor/tests/fixtures").join(name);
        std::fs::create_dir_all(target.parent().expect("fixture dir")).expect("create fixture dir");
        if let Ok(bytes) = std::fs::read(fixtures.join(name)) {
            std::fs::write(target, bytes).expect("copy fixture");
        }
    }
}

/// Render `scene_name` once under `disturbance`, with `settle` wired as the app wires it.
fn render_scene(root: &Path, scene_name: &str, disturbance: &Disturbance, settle: bool) -> Render {
    let ws = root.join("ws");
    let data = root.join("data");
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&data);
    write_workspace(&ws);
    // The language is thread-local and a Korean scene leaves it set: a fresh process starts in
    // English, and `State::desktop_in` reads it for the first status line.
    crate::state::i18n::set_current(crate::state::i18n::Language::En);
    let state = State::desktop_in(data, Some(ws.clone()), true);

    let mut spec = crate::app_spec().on_tick(jittered_tick);
    if !settle {
        spec.settle = None;
    }
    set_worker_start_delay(disturbance.worker_delay);
    TICK_JITTER_MS.store(disturbance.tick_jitter_ms, Ordering::Relaxed);
    FIRST_TICK_PAUSE_MS.store(
        u32::try_from(disturbance.first_tick_pause.as_millis()).unwrap_or(u32::MAX),
        Ordering::Relaxed,
    );
    let started = std::time::Instant::now();
    let rendered = lumen_framework::render_scene(&spec, state, Some(scene_name), SIZE, SCALE);
    if let Some(dir) = std::env::var_os("LUMEN_DETERMINISM_DUMP") {
        use std::io::Write as _;
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(Path::new(&dir).join("times.log"))
        {
            let _ = writeln!(
                log,
                "{scene_name} {:?} took {:?}",
                disturbance.worker_delay,
                started.elapsed()
            );
        }
    }

    set_worker_start_delay(Duration::ZERO);
    TICK_JITTER_MS.store(0, Ordering::Relaxed);

    let runtime = rendered.unwrap_or_else(|err| panic!("scene {scene_name}: {err}"));
    let (tree, live_terminal) = normalise_tree(runtime.tree_text());
    Render {
        scene: runtime.scene().clone(),
        tree,
        live_terminal,
    }
}

/// The tree with what is live by nature masked: terminal rows (dropped, the divider ends the
/// header) and the wall-clock seconds in session ids, approval ids and new-session suffixes.
/// Returns the text and whether terminal rows were present.
fn normalise_tree(text: &str) -> (String, bool) {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut out = String::with_capacity(text.len());
    let mut grid: Option<usize> = None;
    let mut had_rows = false;
    for line in text.lines() {
        let depth = indent(line);
        if let Some(root) = grid {
            if depth > root {
                had_rows = true;
                continue;
            }
            grid = None;
        }
        if line.contains("terminal.grid ") && line.contains("key=") {
            grid = Some(depth);
        }
        out.push_str(&mask_ids(line));
        out.push('\n');
    }
    (out, had_rows)
}

/// `s9-1797678153` -> `s9-T`, `s9-T-9f3a` -> `s9-T-X`, `approval.tool.12345` -> `approval.tool.N`.
fn mask_ids(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'-' && i > 0 && bytes[i - 1].is_ascii_digit() {
            let digits = bytes[i + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits >= 9 {
                out.push_str("-T");
                i += 1 + digits;
                let hex = bytes[i..].strip_prefix(b"-").map_or(0, |rest| {
                    rest.iter().take_while(|b| b.is_ascii_hexdigit()).count()
                });
                if hex >= 1 {
                    out.push_str("-X");
                    i += 1 + hex;
                }
                continue;
            }
        }
        if line[i..].starts_with("approval.") {
            // `approval.<kind>.<digits>`
            let rest = &line[i + "approval.".len()..];
            if let Some(dot) = rest.find('.') {
                let digits = rest[dot + 1..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                if digits >= 5 {
                    out.push_str(&line[i..i + "approval.".len() + dot + 1]);
                    out.push('N');
                    i += "approval.".len() + dot + 1 + digits;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

/// The first few lines where two trees differ, with their line numbers.
fn first_tree_difference(a: &str, b: &str) -> String {
    let mut out = String::new();
    let mut shown = 0;
    for (index, (left, right)) in a.lines().zip(b.lines()).enumerate() {
        if left != right {
            out.push_str(&format!(
                "\n      line {}:\n        first: {}\n        later: {}",
                index + 1,
                left.trim(),
                right.trim()
            ));
            shown += 1;
            if shown == 4 {
                break;
            }
        }
    }
    if a.lines().count() != b.lines().count() {
        out.push_str(&format!(
            "\n      line count {} vs {}",
            a.lines().count(),
            b.lines().count()
        ));
    }
    out
}

/// What differs between two renders of one scene, empty when they are identical.
fn differences(first: &Render, other: &Render) -> Vec<String> {
    let mut out = Vec::new();
    if first.tree != other.tree {
        out.push(format!(
            "element tree differs:{}",
            first_tree_difference(&first.tree, &other.tree)
        ));
    }
    if first.live_terminal || other.live_terminal {
        return out;
    }
    let (a, b) = (&first.scene, &other.scene);
    if a.rects != b.rects {
        let at = a.rects.iter().zip(&b.rects).position(|(x, y)| x != y);
        out.push(format!(
            "rects differ ({} vs {}), first at {at:?}",
            a.rects.len(),
            b.rects.len()
        ));
    }
    if a.texts != b.texts {
        let at = a.texts.iter().zip(&b.texts).position(|(x, y)| x != y);
        let detail = at.map_or_else(String::new, |i| {
            format!(": {:?} vs {:?}", a.texts[i].content, b.texts[i].content)
        });
        out.push(format!(
            "text runs differ ({} vs {}), first at {at:?}{detail}",
            a.texts.len(),
            b.texts.len()
        ));
    }
    if a.icons != b.icons {
        out.push(format!(
            "icons differ ({} vs {})",
            a.icons.len(),
            b.icons.len()
        ));
    }
    if a.images != b.images {
        out.push(format!(
            "images differ ({} vs {})",
            a.images.len(),
            b.images.len()
        ));
    }
    out
}

/// Render each scene under every disturbance and report the scenes whose output moved.
/// `LUMEN_DETERMINISM_SCENE=name` renders only that scene; `LUMEN_DETERMINISM_DUMP=dir` writes
/// every render's element tree to `dir/<scene>.<n>.tree` for diffing.
fn check_scenes(names: &[&str]) {
    let root = scratch_dir();
    let only = std::env::var("LUMEN_DETERMINISM_SCENE").ok();
    let dump = std::env::var_os("LUMEN_DETERMINISM_DUMP").map(std::path::PathBuf::from);
    let mut failures = Vec::new();
    for name in names {
        if only.as_deref().is_some_and(|only| only != *name) {
            continue;
        }
        let renders: Vec<Render> = RUNS
            .iter()
            .map(|disturbance| render_scene(&root, name, disturbance, true))
            .collect();
        if let Some(dir) = &dump {
            for (index, render) in renders.iter().enumerate() {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(dir.join(format!("{name}.{index}.tree")), &render.tree);
            }
        }
        for (index, other) in renders.iter().enumerate().skip(1) {
            let moved = differences(&renders[0], other);
            if !moved.is_empty() {
                failures.push(format!(
                    "scene {name}: render {index} (worker delay {:?}) differs from render 0:\n    {}",
                    RUNS[index].worker_delay,
                    moved.join("\n    ")
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} scene(s) depend on timing:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Scenes `shard`, `shard + SHARDS`, ... of `SCENES`: every scene belongs to exactly one shard,
/// however many scenes there are, and neighbouring scenes (which share set-up cost) spread out.
fn scene_names(shard: usize) -> Vec<&'static str> {
    crate::state::scenes()
        .iter()
        .skip(shard)
        .step_by(SHARDS)
        .map(|(name, _)| *name)
        .collect()
}

/// Shards run as separate tests so each stays well under nextest's slow-test threshold.
const SHARDS: usize = 32;

macro_rules! determinism_shards {
    ($($name:ident = $shard:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                check_scenes(&scene_names($shard));
            }
        )*
    };
}

determinism_shards!(
    scenes_are_deterministic_00 = 0,
    scenes_are_deterministic_01 = 1,
    scenes_are_deterministic_02 = 2,
    scenes_are_deterministic_03 = 3,
    scenes_are_deterministic_04 = 4,
    scenes_are_deterministic_05 = 5,
    scenes_are_deterministic_06 = 6,
    scenes_are_deterministic_07 = 7,
    scenes_are_deterministic_08 = 8,
    scenes_are_deterministic_09 = 9,
    scenes_are_deterministic_10 = 10,
    scenes_are_deterministic_11 = 11,
    scenes_are_deterministic_12 = 12,
    scenes_are_deterministic_13 = 13,
    scenes_are_deterministic_14 = 14,
    scenes_are_deterministic_15 = 15,
    scenes_are_deterministic_16 = 16,
    scenes_are_deterministic_17 = 17,
    scenes_are_deterministic_18 = 18,
    scenes_are_deterministic_19 = 19,
    scenes_are_deterministic_20 = 20,
    scenes_are_deterministic_21 = 21,
    scenes_are_deterministic_22 = 22,
    scenes_are_deterministic_23 = 23,
    scenes_are_deterministic_24 = 24,
    scenes_are_deterministic_25 = 25,
    scenes_are_deterministic_26 = 26,
    scenes_are_deterministic_27 = 27,
    scenes_are_deterministic_28 = 28,
    scenes_are_deterministic_29 = 29,
    scenes_are_deterministic_30 = 30,
    scenes_are_deterministic_31 = 31,
);

#[test]
fn every_scene_belongs_to_a_shard() {
    let covered: usize = (0..SHARDS).map(|shard| scene_names(shard).len()).sum();
    assert_eq!(covered, crate::state::scenes().len());
}

/// The control: without `settle` the pump gives up on a slow job after its wall-clock budget,
/// so the same scene shows the half-loaded state (a "Working…" status). If this stops
/// failing, the disturbance above no longer reaches the code it is meant to test.
#[test]
fn without_settle_a_slow_worker_changes_the_snapshot() {
    let root = scratch_dir();
    let slow = Disturbance {
        worker_delay: Duration::from_millis(900),
        ..NONE
    };
    let settled = render_scene(&root, "settings-repository", &NONE, true);
    let hurried = render_scene(&root, "settings-repository", &slow, false);
    assert!(
        !differences(&settled, &hurried).is_empty(),
        "a 900 ms worker delay must leave the unsettled pump with a different snapshot"
    );
    let settled_slow = render_scene(&root, "settings-repository", &slow, true);
    assert_eq!(
        differences(&settled, &settled_slow),
        Vec::<String>::new(),
        "settling makes the slow render identical to the quick one"
    );
}

#[test]
fn id_masking_keeps_the_rest_of_the_line() {
    assert_eq!(
        mask_ids("key=tab.session.s9-1797678153 role=tab"),
        "key=tab.session.s9-T role=tab"
    );
    assert_eq!(mask_ids("key=s9-1797678153-9f3a2c"), "key=s9-T-X");
    assert_eq!(
        mask_ids("key=approval.allow.1797678153 x"),
        "key=approval.allow.N x"
    );
    assert_eq!(mask_ids("key=session.0 a-b-12"), "key=session.0 a-b-12");
}
