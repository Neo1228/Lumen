//! Server lifecycle: handle counting, stop latency and the request deadline.

use std::io::Write;
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Ceiling for every wait: a passing run returns at the first success, only a hang costs the full time.
const CEILING: Duration = Duration::from_secs(60);

use super::harness::*;
use crate::pwa::http::read_request_within;
use crate::pwa::store::lock;

#[test]
fn drop_stops_server_and_clone_keeps_alive() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("drop")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let clone = server.clone();
    drop(server);
    if send(addr, "GET", "/", "", None)?.status != 200 {
        return Err("clone should keep server alive".into());
    }
    drop(clone);
    let deadline = Instant::now() + CEILING;
    let mut still_open = true;
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_err() {
            still_open = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if still_open {
        return Err("server still accepting after last handle dropped".into());
    }
    Ok(())
}

#[test]
fn slow_trickle_hits_total_request_deadline() -> Result<(), String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let client = std::thread::spawn(move || {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            // One byte per 100 ms for far longer than the 500 ms deadline: it never completes in time.
            let request = b"GET / HTTP/1.1\r\nHost: x\r\nX-Pad: "
                .iter()
                .chain([b'a'; 400].iter());
            for byte in request {
                if stream.write_all(&[*byte]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
    let (mut server_side, _) = listener.accept().map_err(|e| e.to_string())?;
    let result = read_request_within(&mut server_side, Duration::from_millis(500));
    drop(server_side);
    let _ = client.join();
    match result {
        Err(err) if err.status == 408 => Ok(()),
        Err(err) => Err(format!("expected 408 at the deadline, got {}", err.status)),
        Ok(_) => Err("trickled request must not complete".into()),
    }
}

#[test]
fn stop_wakes_blocking_accept_and_closes_listener() -> Result<(), String> {
    let (_dir, server) = start_test_server("stop-wake")?;
    let addr = server.addr();
    // `stop` joins the accept thread: returning at all proves the blocking accept was woken.
    server.stop();
    assert!(
        TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err(),
        "listener must be closed after stop"
    );
    // Second stop and drop are no-ops.
    server.stop();
    Ok(())
}

#[test]
fn drop_stops_accept_thread_promptly() -> Result<(), String> {
    let (_dir, server) = start_test_server("drop-wake")?;
    let addr = server.addr();
    drop(server);
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
    Ok(())
}

/// `cargo test -p lumen-companion --release companion_stop_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark"]
fn companion_stop_bench() -> Result<(), String> {
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let runs = 20;
    for _ in 0..runs {
        let (_dir, server) = start_test_server("stop-bench")?;
        std::thread::sleep(Duration::from_millis(25));
        let started = Instant::now();
        server.stop();
        let took = started.elapsed();
        worst = worst.max(took);
        total += took;
    }
    println!(
        "companion stop latency: mean {:?} worst {worst:?}",
        total / runs
    );
    Ok(())
}

#[test]
fn a_hundred_connections_return_slots_and_threads_to_baseline() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let (_dir, server) = start_test_server("soak-connections")?;
    let addr = server.addr();
    for index in 0..100 {
        let response = send(addr, "GET", "/", "", None)?;
        assert_eq!(response.status, 200, "request {index}");
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while (server.open_connections() != 0 || crate::pwa::server::active_connection_threads() != 0)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.open_connections(), 0, "connection slots leaked");
    assert_eq!(
        crate::pwa::server::active_connection_threads(),
        0,
        "connection threads outlived their requests"
    );
    server.stop();
    Ok(())
}

#[test]
fn a_concurrent_burst_over_the_cap_drains_back_to_zero() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let (_dir, server) = start_test_server("soak-burst")?;
    let addr = server.addr();
    let handles: Vec<_> = (0..80)
        .map(|_| std::thread::spawn(move || send(addr, "GET", "/", "", None).map(|r| r.status)))
        .collect();
    for handle in handles {
        let _ = handle.join();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while (server.open_connections() != 0 || crate::pwa::server::active_connection_threads() != 0)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.open_connections(), 0);
    assert_eq!(crate::pwa::server::active_connection_threads(), 0);
    // The server still serves after the burst.
    assert_eq!(send(addr, "GET", "/", "", None)?.status, 200);
    server.stop();
    Ok(())
}
