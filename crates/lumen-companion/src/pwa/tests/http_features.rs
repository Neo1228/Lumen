//! Chunked request bodies, `Range` and `If-None-Match` on static assets, over a real socket.

use super::harness::*;
use crate::pwa::store::lock;

#[test]
fn a_chunked_pairing_post_pairs_like_a_length_framed_one() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("chunked-pair")?;
    let server = new_server(&dir)?;
    let code = server.pairing_code().to_string();
    let body = format!("code={code}&name=Chunk%20Phone");
    let (first, second) = body.split_at(7);
    let raw = format!(
        "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: application/json\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nTransfer-Encoding: chunked\r\n\r\n\
         {:x};note=1\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\nX-Trailer: ignored\r\n\r\n",
        first.len(),
        second.len()
    );
    let paired = http_raw(server.addr(), &raw)?;
    assert_eq!(paired.status, 200, "{}", paired.body);
    assert!(paired.header("set-cookie").is_some());
    Ok(())
}

#[test]
fn chunked_framing_errors_are_400_and_oversize_is_413() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("chunked-bad")?;
    let server = new_server(&dir)?;
    let head = "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n";
    let both = "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 3\r\n\r\n3\r\nabc\r\n0\r\n\r\n";
    let huge = format!("{head}\r\n{:x}\r\n", 70_000);
    for (name, raw, status) in [
        ("bad hex", format!("{head}\r\nzz\r\nab\r\n0\r\n\r\n"), 400),
        (
            "bad chunk end",
            format!("{head}\r\n2\r\nabX\r\n0\r\n\r\n"),
            400,
        ),
        ("length and chunked", both.to_owned(), 400),
        ("declared over the cap", huge, 413),
    ] {
        let response = http_raw(server.addr(), &raw)?;
        assert_eq!(response.status, status, "{name}");
    }
    Ok(())
}
