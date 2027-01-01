//! JPEG frames while the page moves, one PNG once it rests, against a scripted DevTools socket.

use std::io::Write as _;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::BrowserLive;
use crate::browser::ws;
use crate::browser::ws::test_support::read_client_frame;

/// `FF D8 FF 00` and `FF D8 FF 01`, base64: two different JPEG frames.
const JPEG_ONE: &str = "/9j/AA==";
const JPEG_TWO: &str = "/9j/AQ==";
/// The PNG signature, base64.
const PNG: &str = "iVBORw0KGgo=";

fn send(stream: &mut std::net::TcpStream, value: &Value) {
    let payload = value.to_string().into_bytes();
    let mut frame = vec![0x81];
    // The messages of this test are short: one length byte, or two after the marker 126.
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&payload);
    let _ = stream.write_all(&frame);
}

fn screencast(data: &str) -> Value {
    json!({"method": "Page.screencastFrame", "params": {"sessionId": 1, "data": data}})
}

/// The frame shown once it starts with `magic`, waiting for the worker to take it.
fn shown(live: &BrowserLive, magic: &[u8]) -> Option<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some((_, bytes)) = live.shared().live_frame()
            && bytes.starts_with(magic)
        {
            return Some(bytes.to_vec());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn a_moving_page_shows_jpeg_and_a_resting_one_gets_one_png() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (asked, asks) = mpsc::channel::<String>();
    let (go, steps) = mpsc::channel::<&'static str>();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let Ok(head) = ws::read_http_head(&mut stream, 16 * 1024) else {
            return;
        };
        let key = head
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-key"))
            .map(|(_, value)| value.trim().to_owned())
            .unwrap_or_default();
        let _ = write!(
            stream,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            ws::accept_key(&key)
        );
        let Ok(mut writer) = stream.try_clone() else {
            return;
        };
        std::thread::spawn(move || {
            while let Ok(data) = steps.recv() {
                send(&mut writer, &screencast(data));
            }
        });
        let mut writer = stream.try_clone().ok();
        while let Ok((0x1, payload)) = read_client_frame(&mut stream) {
            let Ok(message) = serde_json::from_slice::<Value>(&payload) else {
                return;
            };
            if message["method"] == "Page.captureScreenshot"
                && let Some(writer) = writer.as_mut()
            {
                let format = message["params"]["format"].as_str().unwrap_or_default();
                let _ = asked.send(format.to_owned());
                send(
                    writer,
                    &json!({"id": message["id"], "result": {"data": PNG}}),
                );
            }
        }
    });
    let url = format!("ws://127.0.0.1:{port}/devtools/page/T1");
    let live = BrowserLive::start_direct(&url, port, 800.0, 600.0);

    assert!(go.send(JPEG_ONE).is_ok());
    assert!(shown(&live, &[0xff, 0xd8, 0xff, 0x00]).is_some(), "moving");
    assert_eq!(
        asks.recv_timeout(Duration::from_secs(10)),
        Ok("png".to_owned())
    );
    assert!(shown(&live, b"\x89PNG").is_some(), "resting");

    // The same picture again is not motion: the sharp one stays and no new one is asked for.
    std::thread::sleep(Duration::from_millis(400));
    assert!(go.send(JPEG_ONE).is_ok());
    assert!(asks.recv_timeout(Duration::from_millis(900)).is_err());
    assert!(shown(&live, b"\x89PNG").is_some());

    assert!(go.send(JPEG_TWO).is_ok());
    assert!(
        shown(&live, &[0xff, 0xd8, 0xff, 0x01]).is_some(),
        "moved on"
    );
    assert!(asks.recv_timeout(Duration::from_secs(10)).is_ok());
    live.shutdown();
}
