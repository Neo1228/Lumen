//! The proxy's side of an HTTP `CONNECT` and a SOCKS5 tunnel, for tests with a loopback proxy.
//! Both return the `host:port` the client asked for and leave the stream at the tunnelled bytes.

use std::io::{self, Read, Write};
use std::net::TcpStream;

/// Read the `CONNECT` request head and answer 200.
///
/// # Errors
///
/// When the stream fails or the request is not a `CONNECT`.
pub fn open_connect(stream: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let target = head
        .strip_prefix("CONNECT ")
        .and_then(|rest| rest.split(' ').next())
        .ok_or_else(|| io::Error::other(format!("not a CONNECT: {head}")))?
        .to_owned();
    stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n")?;
    Ok(target)
}

/// Accept a SOCKS5 greeting without authentication and a request that names a host.
///
/// # Errors
///
/// When the stream fails or the request does not name a host.
pub fn open_socks5(stream: &mut TcpStream) -> io::Result<String> {
    let mut greeting = [0u8; 2];
    stream.read_exact(&mut greeting)?;
    stream.read_exact(&mut vec![0u8; usize::from(greeting[1])])?;
    stream.write_all(&[5, 0])?;
    // Version, command, reserved, address type 3 (a name), name length.
    let mut request = [0u8; 5];
    stream.read_exact(&mut request)?;
    if request[3] != 3 {
        return Err(io::Error::other("the client did not send a host name"));
    }
    let mut name = vec![0u8; usize::from(request[4])];
    stream.read_exact(&mut name)?;
    let mut port = [0u8; 2];
    stream.read_exact(&mut port)?;
    stream.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])?;
    Ok(format!(
        "{}:{}",
        String::from_utf8_lossy(&name),
        u16::from_be_bytes(port)
    ))
}
