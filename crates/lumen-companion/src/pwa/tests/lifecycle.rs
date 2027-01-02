//! Server lifecycle: handle counting, stop latency and the request deadline.

use std::io::Write;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::harness::*;
use crate::pwa::http::read_request_within;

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

/// A signal makes a read with a time limit fail with "interrupted"; the bytes still come.
#[test]
fn a_read_that_a_signal_interrupts_is_read_again() {
    struct Interrupted {
        once: bool,
        rest: &'static [u8],
    }
    impl std::io::Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if std::mem::take(&mut self.once) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            self.rest.read(buf)
        }
    }
    impl crate::pwa::http::HttpIo for Interrupted {
        fn set_read_timeout(&self, _timeout: Option<Duration>) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut stream = Interrupted {
        once: true,
        rest: b"GET / HTTP/1.1\r\nHost: x\r\n\r\n",
    };
    let read = read_request_within(&mut stream, Duration::from_secs(5));
    assert_eq!(read.map(drop).map_err(|err| err.status), Ok(()));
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

/// A restart keeps the port phones know, while other threads start programs: each program holds a
/// copy of the listening socket for the moment before it runs.
#[cfg(unix)]
#[test]
fn a_stopped_server_leaves_its_port_free_while_programs_start() -> Result<(), String> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let done = Arc::new(AtomicBool::new(false));
    let starters: Vec<_> = (0..8)
        .map(|_| {
            let done = Arc::clone(&done);
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let _ = lumen_common::proc::command("true").status();
                }
            })
        })
        .collect();
    let mut taken = 0;
    for _ in 0..200 {
        let (_dir, server) = start_test_server("stop-rebind")?;
        let addr = server.addr();
        server.stop();
        taken += usize::from(std::net::TcpListener::bind(addr).is_err());
    }
    done.store(true, Ordering::Relaxed);
    for starter in starters {
        let _ = starter.join();
    }
    assert_eq!(taken, 0, "the port was still taken after stop");
    Ok(())
}
