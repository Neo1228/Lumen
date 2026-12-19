//! Long-run soak: many ticks, session switches, file opens, terminal open/close cycles and
//! workspace searches must not accumulate threads, file descriptors, child processes or memory.

use std::fs;

use super::support::*;
use crate::*;

#[cfg(unix)]
mod process_probe {
    use std::process::Command;

    pub(super) fn thread_count() -> usize {
        if cfg!(target_os = "linux") {
            return std::fs::read_dir("/proc/self/task")
                .map(|dir| dir.count())
                .unwrap_or(0);
        }
        let pid = std::process::id().to_string();
        let Ok(out) = Command::new("ps").args(["-M", "-p", &pid]).output() else {
            return 0;
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|line| line.split_whitespace().any(|token| token == pid))
            .count()
    }

    pub(super) fn fd_count() -> usize {
        let dir = if cfg!(target_os = "linux") {
            "/proc/self/fd"
        } else {
            "/dev/fd"
        };
        std::fs::read_dir(dir)
            .map(|entries| entries.count())
            .unwrap_or(0)
    }

    /// `(direct children, zombies among them)` of this process, excluding the `ps` probe itself.
    pub(super) fn child_stats() -> (usize, usize) {
        let pid = std::process::id().to_string();
        let Ok(out) = Command::new("ps")
            .args(["-axo", "pid=,ppid=,stat=,comm="])
            .output()
        else {
            return (0, 0);
        };
        let mut children = 0;
        let mut zombies = 0;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let mut fields = line.split_whitespace();
            let Some(_pid) = fields.next() else {
                continue;
            };
            let Some(ppid) = fields.next() else { continue };
            let Some(stat) = fields.next() else { continue };
            let Some(comm) = fields.next() else { continue };
            if ppid != pid {
                continue;
            }
            let name = comm.rsplit('/').next().unwrap_or(comm);
            if name == "ps" || name == "kill" {
                continue;
            }
            children += 1;
            if stat.starts_with('Z') {
                zombies += 1;
            }
        }
        (children, zombies)
    }

    pub(super) fn rss_kib() -> u64 {
        if cfg!(target_os = "linux") {
            let Ok(text) = std::fs::read_to_string("/proc/self/statm") else {
                return 0;
            };
            let pages: u64 = text
                .split_whitespace()
                .nth(1)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            return pages * 4;
        }
        let pid = std::process::id().to_string();
        let Ok(out) = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output() else {
            return 0;
        };
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .unwrap_or(0)
    }
}

#[cfg(unix)]
fn wait_search_done(state: &mut State) {
    assert!(
        wait_until(|| {
            state.tick();
            !state.search().is_running() && !state.search().is_replacing()
        }),
        "search did not finish: phase={:?} status={}",
        state.search().phase,
        state.status
    );
}

#[cfg(unix)]
fn wait_resources_settle(
    state: &mut State,
    base_threads: usize,
    base_fds: usize,
) -> (usize, usize, (usize, usize)) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        state.tick();
        let threads = process_probe::thread_count();
        let fds = process_probe::fd_count();
        let children = process_probe::child_stats();
        if threads <= base_threads + 4
            && fds <= base_fds + 12
            && children == (0, 0)
            && !state.has_pending_io()
        {
            return (threads, fds, children);
        }
        assert!(
            Instant::now() < end,
            "resources grew: threads {threads} (baseline {base_threads}), \
             fds {fds} (baseline {base_fds}), children {children:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn no_stale_temp_files(root: &Path) -> Vec<String> {
    let mut stale = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains(".tmp") {
                stale.push(path.display().to_string());
            }
        }
    }
    stale
}

#[test]
#[cfg(unix)]
#[allow(
    clippy::too_many_lines,
    reason = "one soak scenario covering threads, fds, children, memory and stale temp files"
)]
fn long_run_soak_keeps_threads_fds_children_and_memory_bounded() {
    let (mut state, dir) = fresh_state("soak");
    state.store.save_debounce = persist::SAVE_DEBOUNCE;
    state.set_terminal_shell("/bin/sh");
    let workspace = dir.join("workspace");
    fs::write(
        workspace.join("soak.txt"),
        "needle alpha\nneedle beta\nplain line\n".repeat(40),
    )
    .expect("write soak file");
    for index in 0..16 {
        let body: String = (0..12)
            .map(|line| {
                if line % 3 == 0 {
                    format!("needle file{index} line{line}\n")
                } else {
                    format!("plain file{index} line{line}\n")
                }
            })
            .collect();
        fs::write(workspace.join(format!("file{index}.txt")), body).expect("write search file");
    }

    // Warm up every path once so one-time caches and background setup are included in the
    // baseline rather than counted as growth.
    state.open_file("soak.txt");
    assert!(wait_until(|| {
        state.tick();
        state.tree.pending_open == 0 && state.viewer.is_some()
    }));
    state.toggle_search_panel();
    assert!(state.search_panel_query("needle"));
    wait_search_done(&mut state);
    state.open_terminal();
    assert!(
        state.term.session.is_some(),
        "no pty: {:?}",
        state.terminal_error
    );
    state.close_tab(tabs::TERMINAL_TAB);
    settle(&mut state);
    assert!(
        wait_until(|| {
            state.tick();
            !state.has_pending_io() && process_probe::child_stats() == (0, 0)
        }),
        "a child process or background job was still running before the soak baseline: {:?}",
        process_probe::child_stats()
    );

    let base_threads = process_probe::thread_count();
    let base_fds = process_probe::fd_count();
    let base_children = process_probe::child_stats();
    let base_rss = process_probe::rss_kib();
    let base_stale = no_stale_temp_files(&dir.join("data"));
    assert!(
        base_children.0 == 0 && base_children.1 == 0,
        "baseline children: {base_children:?}"
    );
    assert!(base_stale.is_empty(), "baseline temp files: {base_stale:?}");

    // 10k idle ticks: per-tick buffers must not grow.
    for _ in 0..10_000 {
        state.tick();
    }
    settle(&mut state);

    // 200 session switches across a fixed set of sessions.
    for index in 0..6 {
        state.new_session();
        let session = state.active_session_mut().expect("active session");
        session.title = format!("Soak {index}");
        session.messages.push(Msg::user("soak history"));
    }
    for step in 0..200 {
        state.select_session(step % 6);
        state.tick();
    }
    settle(&mut state);

    // 500 file opens of the same viewer path.
    for _ in 0..500 {
        state.open_file("soak.txt");
        assert!(wait_until(|| {
            state.tick();
            state.tree.pending_open == 0 && state.viewer.is_some()
        }));
    }
    state.close_viewer();
    for _ in 0..16 {
        state.tick();
    }

    // 100 searches over the same workspace.
    for round in 0..100 {
        let query = if round % 2 == 0 { "needle" } else { "file1" };
        assert!(state.search_panel_query(query));
        wait_search_done(&mut state);
    }

    // 100 terminal open/close cycles: a few real shells (process-tree kill) and quick
    // exiting programs for the rest, so 100 PTYs and their threads are exercised.
    for round in 0..100 {
        if round < 5 {
            state.open_terminal();
        } else {
            state
                .open_terminal_program("/bin/sh", &["-c".to_owned(), "exit 0".to_owned()], &[], "")
                .expect("terminal program failed to start");
            // Let the program finish first so the close takes the reaped-process path
            // (the shell-kill path is covered by the earlier cycles).
            assert!(wait_until(|| {
                state.tick();
                state.term.session.as_ref().is_some_and(|s| s.exited)
            }));
        }
        assert!(
            state.term.session.is_some(),
            "terminal spawn failed: {:?}",
            state.terminal_error
        );
        state.close_tab(tabs::TERMINAL_TAB);
        assert!(
            state.term.session.is_none(),
            "terminal session survived close"
        );
    }
    settle(&mut state);
    let (end_threads, end_fds, end_children) =
        wait_resources_settle(&mut state, base_threads, base_fds);
    // A tick during the resource wait may have started a debounced save; let it finish before
    // checking for temporary files.
    state.flush_saves();
    settle(&mut state);
    let end_rss = process_probe::rss_kib();
    let end_stale = no_stale_temp_files(&dir.join("data"));
    if std::env::var_os("LUMEN_SOAK_REPORT").is_some() {
        eprintln!(
            "soak threads {base_threads} -> {end_threads}, fds {base_fds} -> {end_fds}, \
             rss {base_rss} -> {end_rss} KiB, children {base_children:?} -> {end_children:?}"
        );
    }
    assert!(
        end_threads <= base_threads + 4,
        "threads grew: baseline {base_threads}, end {end_threads}"
    );
    assert!(
        end_fds <= base_fds + 12,
        "file descriptors grew: baseline {base_fds}, end {end_fds}"
    );
    assert_eq!(
        end_children,
        (0, 0),
        "child processes or zombies left behind: {end_children:?}"
    );
    assert!(
        end_rss <= base_rss + 32 * 1024,
        "RSS grew: baseline {base_rss} KiB, end {end_rss} KiB"
    );
    assert!(
        end_stale.is_empty(),
        "temp files left behind: {end_stale:?}"
    );

    drop(state);
    let leftover = no_stale_temp_files(&dir.join("data"));
    assert!(leftover.is_empty(), "temp files after drop: {leftover:?}");
    assert!(
        !dir.join("data/transcripts").exists()
            || fs::read_dir(dir.join("data/transcripts"))
                .map(
                    |entries| entries.flatten().all(|entry| entry.path().is_dir()
                        && fs::read_dir(entry.path())
                            .map(|dir| dir.count() == 0)
                            .unwrap_or(true))
                )
                .unwrap_or(true),
        "spill files left after drop"
    );
}
