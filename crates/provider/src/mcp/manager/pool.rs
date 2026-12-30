//! Server processes kept alive between turns.

use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::*;

/// Idle servers kept for the next turn, and for how long.
const MAX_POOLED: usize = 16;
pub(super) const POOL_IDLE: Duration = Duration::from_secs(10 * 60);
/// How often the pool reaper checks for idle servers.
const POOL_REAP_INTERVAL: Duration = Duration::from_secs(30);

/// Whether servers are shared across turns and agents (pooled) instead of started per turn.
pub(super) static SHARE_PROCESSES: AtomicBool = AtomicBool::new(true);

/// Choose between one shared process per server (the default, less memory) and a fresh process
/// for every turn that is stopped when the turn ends.
pub fn set_shared_processes(on: bool) {
    SHARE_PROCESSES.store(on, Ordering::Relaxed);
}

/// Servers kept alive between turns (and between requests) of the same workspace.
pub(super) static POOL: Mutex<Vec<(Instant, Server)>> = Mutex::new(Vec::new());

/// Drop pooled servers that idled past [`POOL_IDLE`] or whose process is gone.
pub(super) fn retain_live(pool: &mut Vec<(Instant, Server)>, now: Instant) {
    pool.retain_mut(|(idle_since, server)| {
        now.saturating_duration_since(*idle_since) < POOL_IDLE
            && server
                .client
                .as_mut()
                .is_some_and(|client| client.is_alive())
    });
}

/// Start the one process-lifetime pool reaper so idle servers are stopped even when no later
/// turn checks a server out.
fn ensure_reaper() {
    static REAPER: OnceLock<()> = OnceLock::new();
    REAPER.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("lumen-mcp-reaper".to_string())
            .spawn(|| {
                loop {
                    std::thread::sleep(POOL_REAP_INTERVAL);
                    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
                    retain_live(&mut pool, Instant::now());
                }
            });
    });
}

pub(super) fn checkout(cwd: &Path, config: &McpServerConfig) -> Server {
    ensure_reaper();
    let fresh = Server::new(cwd, config.clone());
    let key = fresh.key();
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    retain_live(&mut pool, Instant::now());
    match pool.iter().position(|(_, server)| server.key() == key) {
        Some(index) => pool.swap_remove(index).1,
        None => fresh,
    }
}

pub(super) fn check_in(mut server: Server) {
    ensure_reaper();
    let alive = server
        .client
        .as_mut()
        .is_some_and(|client| client.is_alive());
    if !alive {
        return;
    }
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    if pool.len() < MAX_POOLED {
        pool.push((Instant::now(), server));
    }
}
