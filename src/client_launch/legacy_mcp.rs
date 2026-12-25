//! Compatibility with the one-session stdio configuration emitted by Go.
//! This helper only relays messages to that session. It cannot grant access,
//! read a workspace, or fall back to a persistent device pairing.
use std::io::{BufRead, Read, Write};
use std::time::Duration;
use zeroize::Zeroizing;

const REQUEST: u64 = 384 * 1024;
const REPLY: u64 = 4 * 1024 * 1024;

pub(crate) fn run() -> Result<(), ()> {
    let endpoint = std::env::var("VIDERON_AGENT_ENDPOINT").map_err(|_| ())?;
    let token = Zeroizing::new(std::env::var("VIDERON_AGENT_TOKEN").map_err(|_| ())?);
    serve(
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        &endpoint,
        &token,
    )
}

fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    endpoint: &str,
    token: &str,
) -> Result<(), ()> {
    // The issuing client always binds to numeric IPv4 loopback on a random port.
    let port = endpoint
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix("/mcp"))
        .ok_or(())?;
    if port.is_empty()
        || !port.bytes().all(|c| c.is_ascii_digit())
        || port.parse::<u16>().map_err(|_| ())? == 0
        || token.is_empty()
        || token.len() > 8192
        || !token.bytes().all(|c| c.is_ascii_graphic())
    {
        return Err(());
    }
    let url = format!("http://127.0.0.1:{port}/mcp");
    let mut auth = ureq::http::HeaderValue::from_str(&Zeroizing::new(format!("Bearer {token}")))
        .map_err(|_| ())?;
    auth.set_sensitive(true);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(50)))
        .build()
        .into();
    loop {
        let mut line = Zeroizing::new(Vec::new());
        let size = input
            .by_ref()
            .take(REQUEST + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| ())?;
        if size == 0 {
            return Ok(());
        }
        if size as u64 > REQUEST {
            return Err(());
        }
        let data = line.trim_ascii();
        if data.is_empty() {
            continue;
        }
        let mut response = agent
            .post(&url)
            .header(ureq::http::header::AUTHORIZATION, auth.clone())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .send(data)
            .map_err(|_| ())?;
        let status = response.status();
        if !status.is_success() {
            return Err(());
        }
        let body = Zeroizing::new(
            response
                .body_mut()
                .with_config()
                .limit(REPLY)
                .read_to_vec()
                .map_err(|_| ())?,
        );
        if status == ureq::http::StatusCode::ACCEPTED {
            continue;
        }
        // MCP stdio has one JSON message per line, even with a pretty-printed reply.
        let json: serde_json::Value = serde_json::from_slice(&body).map_err(|_| ())?;
        serde_json::to_writer(&mut output, &json).map_err(|_| ())?;
        output
            .write_all(b"\n")
            .and_then(|_| output.flush())
            .map_err(|_| ())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufReader, net::TcpListener, thread};

    #[test]
    fn only_a_session_endpoint_and_explicit_token_are_accepted() {
        for value in [
            "",
            "http://localhost:3001/mcp",
            "http://127.0.0.1:1/mcp?",
            "http://127.0.0.1:0/mcp",
            "http://127.0.0.1/mcp",
            "http://127.0.0.1:42/api",
        ] {
            assert!(serve(&b""[..], Vec::new(), value, "test").is_err());
        }
        let url = "http://127.0.0.1:42/mcp";
        for token in ["", "bad\nname"] {
            assert!(serve(&b""[..], Vec::new(), url, token).is_err());
        }
        assert!(
            serve(
                &vec![b'a'; REQUEST as usize + 1][..],
                Vec::new(),
                url,
                "test"
            )
            .is_err()
        );
    }

    #[test]
    fn session_forwards_only_authorized_lines_and_stops_on_revocation() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let fixture = thread::spawn(move || {
            for (status, body, id) in [
                ("202 Accepted", "", 1),
                ("200 OK", "{\n\"id\": 2\n}", 2),
                ("403 Forbidden", "{}", 3),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut headers).unwrap() > 0);
                }
                let normalized = headers.to_ascii_lowercase();
                assert!(normalized.starts_with("post /mcp http/1.1\r\n"));
                assert!(normalized.contains("\r\nauthorization: bearer fixture\r\n"));
                let mut buf = [0; 8];
                reader.read_exact(&mut buf).unwrap();
                assert_eq!(buf.as_slice(), format!("{{\"id\":{id}}}").as_bytes());
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let mut out = vec![];
        let input = b"\r\n{\"id\":1}\r\n{\"id\":2}\n{\"id\":3}\n";
        assert!(serve(&input[..], &mut out, &url, "fixture").is_err());
        fixture.join().unwrap();
        assert_eq!(out, b"{\"id\":2}\n");
    }
}
