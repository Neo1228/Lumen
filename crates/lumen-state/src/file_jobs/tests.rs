use super::*;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lumen-fjobs-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn tree(root: &Path, files: usize) {
    for n in 0..files {
        let dir = root.join(format!("d{}", n % 4));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("f{n}.txt")), "x").unwrap();
    }
}

#[test]
fn remove_tree_counts_every_entry_and_leaves_links_targets_alone() {
    let dir = scratch("rm");
    let victim = dir.join("victim");
    tree(&victim, 20);
    let outside = dir.join("outside.txt");
    fs::write(&outside, "keep").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, victim.join("link")).unwrap();
    let done = AtomicU64::new(0);
    remove_tree(&victim, &AtomicBool::new(false), &done).unwrap();
    assert!(!victim.exists());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    assert!(
        done.load(Ordering::Relaxed) >= 25,
        "files, folders and the link are counted"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_the_state_cancels_a_running_file_job() {
    let dir = scratch("drop-cancel");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    state.start_file_job(
        FileJobKind::Delete {
            shown: "parked".into(),
        },
        move |cancel, _| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !cancel.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let _ = done_tx.send(cancel.load(Ordering::Relaxed));
            Ok(())
        },
    );
    drop(state);
    let cancelled = done_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("worker was still running when the state was dropped");
    assert!(
        cancelled,
        "worker was not cancelled when the state was dropped"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_cancelled_delete_stops_and_a_cancelled_copy_cleans_up_after_itself() {
    let dir = scratch("cancel");
    let src = dir.join("src");
    tree(&src, 40);
    let cancel = AtomicBool::new(true);
    let err = remove_tree(&src, &cancel, &AtomicU64::new(0)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(src.exists());
    let dst = dir.join("dst");
    let err = copy_tree(&src, &dst, &cancel, &AtomicU64::new(0)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(!dst.exists());
    let copied = dir.join("copied");
    copy_tree(&src, &copied, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
    assert_eq!(fs::read_to_string(copied.join("d1/f1.txt")).unwrap(), "x");
    let _ = fs::remove_dir_all(&dir);
}
