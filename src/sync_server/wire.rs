//! A fresh origin for discovery. An exchange reuses only its own pinned connections. An optional CA-verified WebSocket
//! is only a byte stream. The *inner* TLS peer authenticates every request.
use super::{Error, Tls, address::Endpoint};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, RootCertStore, SignatureScheme,
    StreamOwned,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{self, WebPkiSupportedAlgorithms},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    io::{self, Read, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};
use ureq::unversioned::{
    resolver::DefaultResolver,
    transport::{
        Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, TcpConnector, Transport,
        TransportAdapter,
    },
};
use ureq::{
    RequestBuilder,
    http::{HeaderMap, HeaderValue},
};
use zeroize::Zeroizing;

type Stream = StreamOwned<ClientConnection, TransportAdapter>;

struct Tunnel {
    socket: WebSocket<Stream>,
    pending: io::Cursor<tungstenite::Bytes>,
}
impl Tunnel {
    fn open(
        socket: TransportAdapter,
        ep: &Endpoint,
        name: ServerName<'static>,
    ) -> Result<Self, Error> {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[cfg(test)]
        if let Some(path) = std::env::var_os("VIDERON_SERVER_TUNNEL_DER") {
            roots
                .add(CertificateDer::from(
                    std::fs::read(path).map_err(|_| Error::Certificate)?,
                ))
                .map_err(|_| Error::Certificate)?;
        }
        let config =
            ClientConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| Error::Protocol)?
                .with_root_certificates(roots)
                .with_no_client_auth();
        let mut stream = StreamOwned::new(
            ClientConnection::new(Arc::new(config), name).map_err(|_| Error::Certificate)?,
            socket,
        );
        stream.conn.complete_io(&mut stream.sock).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                Error::Certificate
            } else {
                Error::Offline
            }
        })?;
        let mut request = format!("wss://{}/", &ep.address[8..])
            .into_client_request()
            .map_err(|_| Error::Address)?;
        request
            .headers_mut()
            .insert("Origin", ep.address.parse().map_err(|_| Error::Address)?);
        let config = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(1 << 20))
            .max_frame_size(Some(1 << 20));
        // client_with_config does the upgrade once and does not follow redirects.
        let (socket, _) = tungstenite::client::client_with_config(request, stream, Some(config))
            .map_err(|_| Error::Offline)?;
        Ok(Self {
            socket,
            pending: io::Cursor::default(),
        })
    }
}
enum Carrier {
    Direct(TransportAdapter),
    Tunnel(Box<Tunnel>),
}
impl Carrier {
    fn socket(&mut self) -> &mut TransportAdapter {
        match self {
            Self::Direct(sock) => sock,
            Self::Tunnel(ws) => ws.socket.get_mut().get_mut(),
        }
    }
}
fn tunnel_io(err: tungstenite::Error) -> io::Error {
    match err {
        tungstenite::Error::Io(e) => e,
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            io::ErrorKind::NotConnected.into()
        }
        other => io::Error::other(other),
    }
}
impl Read for Carrier {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Self::Tunnel(ws) = self else {
            return self.socket().read(buf);
        };
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let n = ws.pending.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            match ws.socket.read().map_err(tunnel_io)? {
                Message::Binary(b) => ws.pending = io::Cursor::new(b),
                Message::Close(_) => return Ok(0),
                Message::Ping(_) | Message::Pong(_) => continue,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}
impl Write for Carrier {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Self::Tunnel(ws) = self else {
            return self.socket().write(buf);
        };
        if !buf.is_empty() {
            ws.socket
                .send(Message::binary(buf.to_vec()))
                .map_err(tunnel_io)?;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Direct(s) => s.flush(),
            Self::Tunnel(ws) => ws.socket.flush().map_err(tunnel_io),
        }
    }
}

// Videron Sync uses self-signed origin certificates. Verify possession of
// the TLS private key as usual. Bind its fingerprint to the OPAQUE transcript
// on first contact or to a previously authenticated pin before HTTP writes.
#[derive(Debug)]
struct OriginVerifier(WebPkiSupportedAlgorithms);
impl ServerCertVerifier for OriginVerifier {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls12_signature(m, cert, s, &self.0)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls13_signature(m, cert, s, &self.0)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

struct Secure {
    stream: StreamOwned<ClientConnection, Carrier>,
    buffers: LazyBuffers,
}
impl fmt::Debug for Secure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Videron Sync TLS")
    }
}
impl Transport for Secure {
    fn is_tls(&self) -> bool {
        true
    }
    fn is_open(&mut self) -> bool {
        // A TCP probe alone misses close_notify and unread data already
        // buffered inside either TLS layer or the current WebSocket frame.
        if !self.stream.conn.wants_read() {
            return false;
        }
        if let Carrier::Tunnel(ws) = &self.stream.sock
            && (!ws.socket.get_ref().conn.wants_read()
                || ws.pending.position() < ws.pending.get_ref().len() as u64)
        {
            return false;
        }
        let transport = self.stream.sock.socket().get_mut();
        transport.buffers().input().is_empty() && transport.is_open()
    }
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }
    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.stream.sock.socket().set_timeout(timeout);
        self.stream.write_all(&self.buffers.output()[..amount])?;
        self.stream.flush()?;
        Ok(())
    }
    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        self.stream.sock.socket().set_timeout(timeout);
        let n = self.stream.read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(n);
        Ok(n > 0)
    }
}

#[derive(Debug)]
struct Origin {
    endpoint: Endpoint,
    pin: Option<String>,
    strict: bool,
    result: Arc<Mutex<Result<Tls, Error>>>,
}
/// Match the negotiated TLS group, never a self-reported server capability.
/// This classification neither advertises unsupported groups nor changes the
/// crypto provider's preference order.
fn hybrid_exchange(version: rustls::ProtocolVersion, group: Option<rustls::NamedGroup>) -> bool {
    use rustls::NamedGroup::{X25519MLKEM768, secp256r1MLKEM768, secp384r1MLKEM1024};
    version == rustls::ProtocolVersion::TLSv1_3
        && matches!(
            group,
            Some(X25519MLKEM768 | secp256r1MLKEM768 | secp384r1MLKEM1024)
        )
}

impl Origin {
    fn handshake(&self, tcp: TransportAdapter) -> Result<(Secure, Tls), Error> {
        let ep = &self.endpoint;
        let name = ServerName::try_from(ep.host.clone()).map_err(|_| Error::Address)?;
        let carrier = if ep.tunnel {
            Carrier::Tunnel(Box::new(Tunnel::open(tcp, ep, name.clone())?))
        } else {
            Carrier::Direct(tcp)
        };
        let provider = crypto::aws_lc_rs::default_provider();
        let verifier = OriginVerifier(provider.signature_verification_algorithms);
        let config = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|_| Error::Protocol)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let mut stream = StreamOwned::new(
            ClientConnection::new(Arc::new(config), name).map_err(|_| Error::Protocol)?,
            carrier,
        );
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| Error::Offline)?;
        let conn = &stream.conn;
        let cert = conn
            .peer_certificates()
            .and_then(|certs| certs.first())
            .ok_or(Error::Certificate)?;
        let pin = Sha256::digest(cert.as_ref())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if self.pin.as_ref().is_some_and(|required| required != &pin) {
            return Err(Error::Certificate);
        }
        let protocol = conn.protocol_version().ok_or(Error::Protocol)?;
        let version = match protocol {
            rustls::ProtocolVersion::TLSv1_3 => "TLS 1.3",
            rustls::ProtocolVersion::TLSv1_2 => "TLS 1.2",
            _ => return Err(Error::Protocol),
        };
        let group = conn.negotiated_key_exchange_group().map(|g| g.name());
        let hybrid = hybrid_exchange(protocol, group);
        if self.strict && !hybrid {
            return Err(Error::Policy);
        }
        let tls = Tls {
            pin,
            version,
            hybrid,
            exchange: group.map(|v| format!("{v:?}")).unwrap_or_default(),
        };
        Ok((
            Secure {
                stream,
                buffers: LazyBuffers::new(16 * 1024, 16 * 1024),
            },
            tls,
        ))
    }
}
impl<T: Transport> Connector<T> for Origin {
    type Out = Secure;
    fn connect(
        &self,
        details: &ConnectionDetails,
        chain: Option<T>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let mut tcp = TransportAdapter::new(
            chain.ok_or(ureq::Error::ConnectionFailed)?.boxed(),
            details.current_time.clone(),
        );
        tcp.set_timeout(details.timeout);
        let handshake = self.handshake(tcp);
        *self.result.lock().unwrap() = handshake
            .as_ref()
            .map(|(_, tls)| tls.clone())
            .map_err(|e| *e);
        handshake
            .map(|(stream, _)| Some(stream))
            .map_err(|_| ureq::Error::ConnectionFailed)
    }
}

pub(super) enum Request<'a> {
    Begin(&'a [u8]),
    Finish(&'a str, &'a [u8]),
    Projects(&'a str, &'a str),
    Summary(&'a str, &'a str),
}
pub(super) struct Response {
    pub tls: Tls,
    pub data: Zeroizing<Vec<u8>>,
    pub can_manage: bool,
}

pub(super) fn authorize<T>(
    req: RequestBuilder<T>,
    token: &str,
) -> Result<RequestBuilder<T>, Error> {
    let auth = Zeroizing::new(format!("Bearer {token}"));
    let mut value = HeaderValue::from_bytes(auth.as_bytes()).map_err(|_| Error::Auth)?;
    value.set_sensitive(true);
    Ok(req.header("Authorization", value))
}

fn header_matches(headers: &HeaderMap, key: &str, expected: &[u8]) -> bool {
    let mut values = headers.get_all(key).iter();
    let actual = values.next().map(|h| h.as_bytes()).unwrap_or_default();
    actual == expected && values.next().is_none()
}

pub(super) fn project_matches(headers: &HeaderMap, id: &str) -> bool {
    header_matches(headers, "X-Videron-Project", id.as_bytes())
}

// Only an authenticated, project-scoped tombstone can retire a working copy.
// A generic 404, or a stale response about another ID, is not a deletion.
pub(super) fn gone(headers: &HeaderMap, id: &str) -> Error {
    if project_matches(headers, id) && header_matches(headers, "X-Videron-Project-Deleted", b"1") {
        Error::Deleted
    } else {
        Error::Protocol
    }
}

// The HTTP connection pool is scoped to one endpoint, one authenticated
// certificate and one transport policy. Login requests use a single-use pool.
pub(super) struct Channel {
    pub(super) client: ureq::Agent,
    result: Arc<Mutex<Result<Tls, Error>>>,
}
impl Channel {
    pub(super) fn new(ep: &Endpoint, pin: Option<String>, strict: bool, timeout: Duration) -> Self {
        let result = Arc::new(Mutex::new(Err(Error::Offline)));
        let origin = Origin {
            endpoint: ep.clone(),
            pin,
            strict,
            result: result.clone(),
        };
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .proxy(None)
            .max_redirects(0)
            .max_idle_age(Duration::from_secs(15))
            .http_status_as_error(false)
            .max_response_header_size(32 * 1024)
            .timeout_global(Some(timeout))
            .timeout_connect(Some(Duration::from_secs(7)))
            .build();
        let client = ureq::Agent::with_parts(
            config,
            ().chain(TcpConnector::default()).chain(origin),
            DefaultResolver::default(),
        );
        Self { client, result }
    }

    pub(super) fn failure(&self, _: ureq::Error) -> Error {
        self.result
            .lock()
            .unwrap()
            .as_ref()
            .err()
            .copied()
            .unwrap_or(Error::Offline)
    }
}

pub(super) fn call(ep: &Endpoint, strict: bool, req: Request<'_>) -> Result<Response, Error> {
    let pin = match req {
        Request::Begin(_) => None,
        Request::Finish(p, _) | Request::Projects(p, _) | Request::Summary(p, _) => {
            Some(p.to_owned())
        }
    };
    let Channel { client, result } = Channel::new(ep, pin, strict, Duration::from_secs(12));
    let mut limit = 8192;
    let reply = match req {
        Request::Begin(bytes) | Request::Finish(_, bytes) => {
            let stage = if matches!(req, Request::Begin(_)) {
                "start"
            } else {
                "finish"
            };
            client
                .post(format!("{}/v1/auth/{stage}", ep.address))
                .content_type("application/json")
                .send(bytes)
        }
        Request::Projects(_, token) | Request::Summary(_, token) => {
            limit = 4 << 20;
            let path = if matches!(req, Request::Projects(..)) {
                "projects?version=2"
            } else {
                "index?view=summary"
            };
            authorize(client.get(format!("{}/v1/{path}", ep.address)), token)?
                .header("X-Videron-Catalog-Version", "2")
                .call()
        }
    };
    let tls = result.lock().unwrap().clone()?;
    let mut response = reply.map_err(|_| Error::Offline)?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 if !matches!(req, Request::Begin(_)) => return Err(Error::Auth),
        429 => return Err(Error::Rate),
        404 if matches!(req, Request::Projects(..)) => return Err(Error::Legacy),
        _ => return Err(Error::Protocol),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| Error::Protocol)?;
    Ok(Response {
        tls,
        data: Zeroizing::new(bytes),
        can_manage: matches!(req, Request::Projects(..))
            && header_matches(response.headers(), "X-Videron-Project-Management", b"1"),
    })
}

#[cfg(test)]
mod exchange_tests {
    use super::*;
    use rustls::{NamedGroup as Group, ProtocolVersion as Version};

    #[test]
    fn a_legacy_or_ambiguous_project_response_cannot_authorize_named_sync() {
        let mut headers = HeaderMap::new();
        let id = "a".repeat(64);
        let key = "x-videron-project";
        assert!(project_matches(&headers, ""));
        assert!(!project_matches(&headers, &id));
        let scope = HeaderValue::from_bytes(id.as_bytes()).unwrap();
        headers.insert(key, scope.clone());
        assert!(project_matches(&headers, &id));
        assert!(!project_matches(&headers, ""));
        assert!(!project_matches(&headers, &"b".repeat(64)));
        headers.append(key, scope);
        assert!(!project_matches(&headers, &id));
    }

    #[test]
    fn only_negotiated_tls13_hybrid_groups_match_go_client_policy() {
        for group in [
            Group::X25519MLKEM768,
            Group::secp256r1MLKEM768,
            Group::secp384r1MLKEM1024,
        ] {
            assert!(hybrid_exchange(Version::TLSv1_3, Some(group)));
            assert!(!hybrid_exchange(Version::TLSv1_2, Some(group)));
        }
        for group in [
            None,
            Some(Group::X25519),
            Some(Group::secp256r1),
            Some(Group::MLKEM768),
            Some(Group::Unknown(0xffff)),
        ] {
            assert!(!hybrid_exchange(Version::TLSv1_3, group));
        }
    }
}
