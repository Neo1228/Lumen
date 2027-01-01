//! Every scene renders the same bytes however slowly the machine runs.
//!
//! Each scene is rendered twice in process through the same headless path as
//! `lumen --scene NAME --tree`: undisturbed, and with every background job starting late and the
//! ticks at an uneven pace. The painted
//! primitives and the element tree must come out identical. A scene that shows a spinner, a
//! half-loaded list or a "Working…" status in one render and the settled state in another is a
//! flaky scene.
//!
//! Only what is inherently live is left out of the comparison, and only for scenes that show it:
//! the rows of a running terminal (what the shell printed before the snapshot) and the
//! wall-clock seconds inside session ids.

use super::*;
use lumen_core::jobs::set_worker_start_delay;
use std::cell::Cell;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

const SIZE: (f32, f32) = (1512.0, 948.0);
const SCALE: f32 = 2.0;

/// How one render is disturbed.
struct Disturbance {
    /// Every background job starts this late (a saturated machine).
    worker_delay: Duration,
    /// Each tick sleeps up to this many milliseconds first.
    tick_jitter_ms: u32,
}

const NONE: Disturbance = Disturbance {
    worker_delay: Duration::ZERO,
    tick_jitter_ms: 0,
};

const RUNS: [Disturbance; 2] = [
    NONE,
    // Workers late and the ticks at an uneven pace.
    Disturbance {
        worker_delay: Duration::from_millis(120),
        tick_jitter_ms: 7,
    },
];

thread_local! {
    /// Per test thread: ticks run on the thread that renders, and shards run side by side.
    static TICK_JITTER_MS: Cell<u32> = const { Cell::new(0) };
}
static TICKS: AtomicU32 = AtomicU32::new(0);

/// The worker delay is process-wide. Under `cargo test` the control takes this alone, so that no
/// shard resets its delay half way through a render.
static WORKER_DELAY: RwLock<()> = RwLock::new(());

/// `State::tick` after a pseudo-random pause, so the polling cadence differs between renders.
fn jittered_tick(state: &mut State) -> bool {
    let limit = TICK_JITTER_MS.get();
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

/// A scratch directory outside any checkout: a workspace inside another repository
/// (agents point `TMPDIR` into one) would show that repository's branch and dirty count, and
/// start its pull-request lookup, which moves as files are edited and needs the network.
fn scratch_dir() -> TempDir {
    lumen_common::testutil::short_temp_dir()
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
    lumen_i18n::set_current(lumen_i18n::Language::En);
    // It saves as the app does: a write in flight is one of the things a frame must not show.
    let state = State::desktop_in(data, Some(ws), true);

    let mut spec = crate::app_spec().on_tick(jittered_tick);
    if !settle {
        spec.settle = None;
    }
    set_worker_start_delay(disturbance.worker_delay);
    TICK_JITTER_MS.set(disturbance.tick_jitter_ms);
    let rendered = lumen_framework::render_scene(&spec, state, Some(scene_name), SIZE, SCALE);

    set_worker_start_delay(Duration::ZERO);
    TICK_JITTER_MS.set(0);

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
    // A live shell decides by its own speed whether there is scrollback yet, so its thumb may or
    // may not exist.
    let live = first.live_terminal || other.live_terminal;
    let tree = |render: &Render| -> String {
        render
            .tree
            .lines()
            .filter(|line| !(live && line.contains(".terminal.thumb")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (first_tree, other_tree) = (tree(first), tree(other));
    if first_tree != other_tree {
        out.push(format!(
            "element tree differs:{}",
            first_tree_difference(&first_tree, &other_tree)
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
fn check_scenes(names: &[&str]) {
    let _shared = WORKER_DELAY.read().unwrap_or_else(PoisonError::into_inner);
    let root = scratch_dir();
    let mut failures = Vec::new();
    for name in names {
        let renders: Vec<Render> = RUNS
            .iter()
            .map(|disturbance| render_scene(&root, name, disturbance, true))
            .collect();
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

/// Shards run as separate tests so they use the available cores.
const SHARDS: usize = 16;

/// A render spends most of its time waiting (delayed workers, the headless tick window), not
/// computing, so a shard renders its scenes in this many processes at once. Processes, not
/// threads: the worker delay, the safety root and the font locale are process-wide.
const PARTS: usize = 3;
/// Set in a child process: which part of its shard it renders.
const PART_VAR: &str = "LUMEN_DETERMINISM_PART";

/// In the test process, run this same test once per part and report what the parts report;
/// in such a child, check the scenes of its part.
fn check_shard(shard: usize) {
    let names = scene_names(shard);
    let report = |part: usize, count: usize| format!("part {part} checked {count} scene(s)");
    if let Ok(part) = lumen_common::proc::login_env::var(PART_VAR) {
        let part: usize = part.parse().expect("part number");
        let mine: Vec<&str> = names.into_iter().skip(part).step_by(PARTS).collect();
        check_scenes(&mine);
        println!("{}", report(part, mine.len()));
        return;
    }
    let test = format!("view::tests::determinism::scenes_are_deterministic_{shard}");
    let exe = std::env::current_exe().expect("test binary");
    let children: Vec<_> = (0..PARTS)
        .map(|part| {
            lumen_common::proc::command(&exe)
                .args([test.as_str(), "--exact", "--nocapture"])
                .env(PART_VAR, part.to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("start a part")
        })
        .collect();
    let mut failures = Vec::new();
    for (part, child) in children.into_iter().enumerate() {
        let output = child.wait_with_output().expect("wait for a part");
        let text = String::from_utf8_lossy(&output.stdout);
        // The count also catches a child whose filter matched no test.
        let count = names.len().saturating_sub(part).div_ceil(PARTS);
        if !output.status.success() || !text.contains(&report(part, count)) {
            failures.push(format!(
                "part {part} ({}):\n{text}{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn scenes_are_deterministic_0() {
    check_shard(0);
}

#[test]
fn scenes_are_deterministic_1() {
    check_shard(1);
}

#[test]
fn scenes_are_deterministic_2() {
    check_shard(2);
}

#[test]
fn scenes_are_deterministic_3() {
    check_shard(3);
}

#[test]
fn scenes_are_deterministic_4() {
    check_shard(4);
}

#[test]
fn scenes_are_deterministic_5() {
    check_shard(5);
}

#[test]
fn scenes_are_deterministic_6() {
    check_shard(6);
}

#[test]
fn scenes_are_deterministic_7() {
    check_shard(7);
}

#[test]
fn scenes_are_deterministic_8() {
    check_shard(8);
}

#[test]
fn scenes_are_deterministic_9() {
    check_shard(9);
}

#[test]
fn scenes_are_deterministic_10() {
    check_shard(10);
}

#[test]
fn scenes_are_deterministic_11() {
    check_shard(11);
}

#[test]
fn scenes_are_deterministic_12() {
    check_shard(12);
}

#[test]
fn scenes_are_deterministic_13() {
    check_shard(13);
}

#[test]
fn scenes_are_deterministic_14() {
    check_shard(14);
}

#[test]
fn scenes_are_deterministic_15() {
    check_shard(15);
}

/// The control: without `settle` the pump gives up on a slow job after its wall-clock budget,
/// so the same scene shows the half-loaded state (a "Working…" status). If this stops
/// failing, the disturbance above no longer reaches the code it is meant to test.
#[test]
fn without_settle_a_slow_worker_changes_the_snapshot() {
    let _alone = WORKER_DELAY.write().unwrap_or_else(PoisonError::into_inner);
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
