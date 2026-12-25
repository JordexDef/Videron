//! Single RPC per TLS connection. No redirects, proxies, compressed bodies,
//! chunked framing, cross-origin requests, pooled connections or retries.
use super::{ENDED, Result};
use std::io::{BufRead, BufReader, Read, Write};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const HEAD_LIMIT: u64 = 8192;
pub(super) const REQUEST_LIMIT: usize = 384 << 10;
const REPLY_LIMIT: usize = 4 << 20;

fn head(input: &mut impl BufRead) -> Result<Zeroizing<Vec<u8>>> {
    let mut limited = input.take(HEAD_LIMIT);
    let mut raw = Zeroizing::new(Vec::new());
    while !raw.ends_with(b"\r\n\r\n") {
        if limited.read_until(b'\n', &mut raw).map_err(|_| ENDED)? == 0 {
            return Err(ENDED);
        }
    }
    Ok(raw)
}

fn one<'a>(headers: &[httparse::Header<'a>], key: &str) -> Result<&'a [u8]> {
    let mut matches = headers.iter().filter(|h| h.name.eq_ignore_ascii_case(key));
    let value = matches.next().ok_or(ENDED)?.value;
    if matches.next().is_some() {
        return Err(ENDED);
    }
    Ok(value)
}

fn body(input: &mut impl Read, headers: &[httparse::Header<'_>], max: usize) -> Result<Vec<u8>> {
    if headers.iter().any(|h| {
        ["transfer-encoding", "content-encoding", "origin"]
            .iter()
            .any(|k| h.name.eq_ignore_ascii_case(k))
    }) || one(headers, "content-type")? != b"application/json"
    {
        return Err(ENDED);
    }
    let raw = one(headers, "content-length")?;
    if !raw.iter().all(u8::is_ascii_digit) {
        return Err(ENDED);
    }
    let n = std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=max).contains(n))
        .ok_or(ENDED)?;
    let mut data = vec![0; n];
    input.read_exact(&mut data).map_err(|_| ENDED)?;
    Ok(data)
}

pub(super) fn receive(io: &mut impl Read, host: &str, token: &str) -> Result<Zeroizing<Vec<u8>>> {
    let mut input = BufReader::new(io);
    let raw = head(&mut input)?;
    let mut space = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut space);
    if !req.parse(&raw).map_err(|_| ENDED)?.is_complete()
        || req.version != Some(1)
        || req.method != Some("POST")
        || req.path != Some("/mcp")
        || one(req.headers, "host")? != host.as_bytes()
    {
        return Err(ENDED);
    }
    let received = one(req.headers, "authorization")?
        .strip_prefix(b"Bearer ")
        .ok_or(ENDED)?;
    if !bool::from(received.ct_eq(token.as_bytes())) {
        return Err(ENDED);
    }
    body(&mut input, req.headers, REQUEST_LIMIT).map(Zeroizing::new)
}

fn write(io: &mut impl Write, head: &str, data: &[u8]) -> Result<()> {
    io.write_all(head.as_bytes())
        .and_then(|_| io.write_all(data))
        .and_then(|_| io.flush())
        .map_err(|_| ENDED)
}

pub(super) fn reply(io: &mut impl Write, data: &[u8]) -> Result<()> {
    if !(1..=REPLY_LIMIT).contains(&data.len()) {
        return Err(ENDED);
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        data.len()
    );
    write(io, &head, data)
}

pub(super) fn send(
    io: &mut (impl Read + Write),
    host: &str,
    token: &str,
    data: &[u8],
) -> Result<Vec<u8>> {
    let req = Zeroizing::new(format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        data.len()
    ));
    write(io, &req, data)?;
    let mut input = BufReader::new(io);
    let raw = head(&mut input)?;
    let mut space = [httparse::EMPTY_HEADER; 32];
    let mut resp = httparse::Response::new(&mut space);
    if !resp.parse(&raw).map_err(|_| ENDED)?.is_complete()
        || resp.code != Some(200)
        || resp.version != Some(1)
    {
        return Err(ENDED);
    }
    body(&mut input, resp.headers, REPLY_LIMIT)
}
