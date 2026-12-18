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

#[test]
fn assets_answer_range_requests_with_206_and_416() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("range")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let path = format!("{}/assets/icon.svg", env!("CARGO_MANIFEST_DIR"));
    let whole = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let total = whole.len();

    let full = send(addr, "GET", "/icon.svg", "", None)?;
    assert_eq!(full.header("accept-ranges"), Some("bytes"));
    let etag = full.header("etag").ok_or("missing etag")?.to_owned();

    let part = send(addr, "GET", "/icon.svg", "Range: bytes=2-9\r\n", None)?;
    assert_eq!(part.status, 206);
    assert_eq!(part.body, &whole[2..=9]);
    let content_range = format!("bytes 2-9/{total}");
    assert_eq!(part.header("content-range"), Some(content_range.as_str()));
    assert_eq!(part.header("content-length"), Some("8"));

    let tail = send(addr, "GET", "/icon.svg", "Range: bytes=-5\r\n", None)?;
    assert_eq!(tail.status, 206);
    assert_eq!(tail.body, &whole[total - 5..]);

    let beyond = send(
        addr,
        "GET",
        "/icon.svg",
        &format!("Range: bytes={total}-\r\n"),
        None,
    )?;
    assert_eq!(beyond.status, 416);
    let unsatisfied = format!("bytes */{total}");
    assert_eq!(beyond.header("content-range"), Some(unsatisfied.as_str()));

    // A stale `If-Range` validator and a multi-range request both get the whole file.
    let stale = send(
        addr,
        "GET",
        "/icon.svg",
        "Range: bytes=0-3\r\nIf-Range: \"old\"\r\n",
        None,
    )?;
    assert_eq!((stale.status, stale.body.len()), (200, total));
    let multi = send(addr, "GET", "/icon.svg", "Range: bytes=0-1,4-5\r\n", None)?;
    assert_eq!((multi.status, multi.body.len()), (200, total));
    let fresh = send(
        addr,
        "GET",
        "/icon.svg",
        &format!("Range: bytes=0-3\r\nIf-Range: {etag}\r\n"),
        None,
    )?;
    assert_eq!(fresh.status, 206);

    let head = send(addr, "HEAD", "/icon.svg", "Range: bytes=0-3\r\n", None)?;
    assert_eq!(head.status, 206);
    assert!(head.body.is_empty());
    Ok(())
}

#[test]
fn assets_revalidate_with_if_none_match() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("etag")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let first = send(addr, "GET", "/sw.js", "", None)?;
    let etag = first.header("etag").ok_or("missing etag")?.to_owned();
    let again = send(
        addr,
        "GET",
        "/sw.js",
        &format!("If-None-Match: {etag}\r\n"),
        None,
    )?;
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(again.header("etag"), Some(etag.as_str()));
    let other = send(addr, "GET", "/sw.js", "If-None-Match: \"nope\"\r\n", None)?;
    assert_eq!(other.status, 200);
    Ok(())
}
