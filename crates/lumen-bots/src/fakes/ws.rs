//! A fake websocket server: every accepted connection runs the script closure on its own thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use lumen_integrations::browser::WsServerConn;

/// A listening fake websocket endpoint.
#[derive(Debug)]
pub struct FakeWs {
    port: u16,
    connections: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl FakeWs {
    /// Serve `script(connection, index)` for each connection (`index` counts from 0).
    ///
    /// When no loopback port can be bound the server is inert (port 0).
    #[must_use]
    pub fn start(script: impl Fn(WsServerConn, usize) + Send + Sync + 'static) -> Self {
        let connections = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let Some((listener, port)) = super::http::bind_loopback() else {
            return Self {
                port: 0,
                connections,
                stop,
            };
        };
        let script = Arc::new(script);
        let (count, flag) = (connections.clone(), stop.clone());
        std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let index = count.fetch_add(1, Ordering::SeqCst);
                        let script = script.clone();
                        std::thread::spawn(move || {
                            if let Ok(conn) = WsServerConn::accept(stream) {
                                script(conn, index);
                            }
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            port,
            connections,
            stop,
        }
    }

    /// `ws://127.0.0.1:<port>/gateway`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/gateway", self.port)
    }

    /// How many connections were accepted so far.
    #[must_use]
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

impl Drop for FakeWs {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}
