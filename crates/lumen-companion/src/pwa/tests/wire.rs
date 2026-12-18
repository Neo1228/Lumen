//! `read_request_within` over a real socket pair: chunking, body framing and error statuses.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use crate::pwa::http::{Header, HttpError, Method, Request, read_request_within};

/// Send each `parts` entry as its own write (with a short pause), then close, and parse the
/// request the server side reads.
fn read(parts: &[&[u8]]) -> Result<Result<Request, HttpError>, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let chunks: Vec<Vec<u8>> = parts.iter().map(|part| part.to_vec()).collect();
    let client = std::thread::spawn(move || {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            for chunk in chunks {
                if stream.write_all(&chunk).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    });
    let (mut server_side, _) = listener.accept().map_err(|e| e.to_string())?;
    let result = read_request_within(&mut server_side, Duration::from_secs(3));
    drop(server_side);
    let _ = client.join();
    Ok(result)
}

fn request(parts: &[&[u8]]) -> Result<Request, String> {
    read(parts)?.map_err(|err| format!("{} {}", err.status, err.message))
}

fn error(parts: &[&[u8]]) -> Result<(u16, String), String> {
    match read(parts)? {
        Ok(_) => Err("request unexpectedly parsed".into()),
        Err(err) => Ok((err.status, err.message.into_owned())),
    }
}

#[test]
fn head_and_body_split_across_many_writes_are_reassembled() -> Result<(), String> {
    let req = request(&[
        b"POST /api/reply HTTP/1.1\r\nHo",
        b"st: x\r\nContent-Length: 11\r",
        b"\n\r",
        b"\nhello ",
        b"world",
    ])?;
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.target, "/api/reply");
    assert_eq!(req.headers.first(Header::Host), Some("x"));
    assert_eq!(req.body, b"hello world");
    Ok(())
}

#[test]
fn bytes_past_content_length_are_dropped() -> Result<(), String> {
    let req =
        request(&[b"POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\nabcGET /evil HTTP/1.1\r\n\r\n"])?;
    assert_eq!(req.body, b"abc");
    Ok(())
}

#[test]
fn bodyless_get_has_an_empty_body() -> Result<(), String> {
    let req = request(&[b"GET /x?y=1 HTTP/1.1\r\nHost: h\r\n\r\n"])?;
    assert_eq!((req.method, req.target.as_str()), (Method::Get, "/x?y=1"));
    assert!(req.body.is_empty());
    Ok(())
}

#[test]
fn truncated_and_oversized_requests_report_the_right_status() -> Result<(), String> {
    assert_eq!(
        error(&[b"POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc"])?,
        (400, "incomplete body".into())
    );
    assert_eq!(error(&[b""])?, (400, "empty request".into()));
    assert_eq!(
        error(&[b"POST / HTTP/1.1\r\nContent-Length: 65537\r\n\r\n"])?,
        (413, "body too large".into())
    );
    assert_eq!(
        error(&[b"GET / HTTP/1.1\r\nHost: x\r\n"])?,
        (400, "empty request".into())
    );
    Ok(())
}

#[test]
fn a_body_of_exactly_the_cap_is_accepted() -> Result<(), String> {
    let mut raw = b"POST / HTTP/1.1\r\nContent-Length: 65536\r\n\r\n".to_vec();
    raw.extend(std::iter::repeat_n(b'x', 65_536));
    let req = request(&[&raw])?;
    assert_eq!(req.body.len(), 65_536);
    Ok(())
}
