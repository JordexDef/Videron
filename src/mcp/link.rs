//! Device-local MCP transport between a saved stdio agent and one desktop
//! grant. There is no listener until the user shares a note. Revocation tears
//! down established connections too, including requests waiting on the UI.
mod http;
mod route;
#[cfg(test)]
mod tests;
mod tls;

use route::{Published, Route};
use rustls::{ServerConnection, StreamOwned};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const MAX_PENDING: usize = 8;
const UNAVAILABLE: &str = "Не удалось открыть локальный канал MCP";
const UNPAIRED: &str = "No idea is shared with this client. Open Videron, unlock the workspace, and share an idea with this saved agent.";
const ENDED: &str = "The Videron connection ended before a reply arrived. Check the shared idea in Videron before retrying.";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Link {
    _published: Published,
    addr: SocketAddr,
    live: Arc<Live>,
}

// None is terminal. A blocked worker never owns the profile lock or a
// reference to Link. A new grant can start as soon as the old one is dropped.
struct Live(Mutex<Option<Vec<Arc<TcpStream>>>>);

impl Live {
    fn open(&self) -> bool {
        self.0.lock().is_ok_and(|set| set.is_some())
    }
    fn begin(self: &Arc<Self>, socket: TcpStream) -> Option<Pending> {
        let mut guard = self.0.lock().ok()?;
        let set = guard.as_mut()?;
        if set.len() >= MAX_PENDING {
            return None;
        }
        let socket = Arc::new(socket);
        set.push(Arc::clone(&socket));
        Some(Pending {
            socket,
            live: Arc::clone(self),
        })
    }
}

struct Pending {
    socket: Arc<TcpStream>,
    live: Arc<Live>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.live.0.lock()
            && let Some(set) = guard.as_mut()
        {
            set.retain(|other| !Arc::ptr_eq(other, &self.socket))
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let pending = self
            .live
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default();
        for socket in pending {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Wake a blocking accept without polling the system at idle or waiting
        // for the UI thread to process any in-flight call.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(10));
    }
}

// Bound total I/O time even when a peer sends one byte per read.
struct Timed<'a> {
    socket: &'a TcpStream,
    until: Instant,
}

impl<'a> Timed<'a> {
    fn new(socket: &'a TcpStream, seconds: u64) -> Self {
        Self {
            socket,
            until: Instant::now() + Duration::from_secs(seconds),
        }
    }
    fn remaining(&self) -> io::Result<Duration> {
        self.until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(io::ErrorKind::TimedOut.into())
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buf)
    }
}
impl Write for Timed<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

type Handler = dyn Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync;
struct Grant {
    tls: Arc<rustls::ServerConfig>,
    host: String,
    token: Zeroizing<String>,
    handler: Box<Handler>,
}

impl Grant {
    fn serve(&self, pending: Pending) -> Result<()> {
        let _ = pending.socket.set_nodelay(true);
        let conn = ServerConnection::new(Arc::clone(&self.tls)).map_err(|_| ENDED)?;
        let mut io = StreamOwned::new(conn, Timed::new(&pending.socket, 10));
        let data = http::receive(&mut io, &self.host, &self.token)?;
        if !pending.live.open() {
            return Err(ENDED);
        }
        let reply = Zeroizing::new((self.handler)(&data)?);
        if !pending.live.open() {
            return Err(ENDED);
        }
        io.sock = Timed::new(&pending.socket, 5);
        http::reply(&mut io, &reply)
    }
}

fn valid(client: &str, key: &str) -> bool {
    (1..=128).contains(&client.len())
        && client
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        && key.len() >= 32
}

pub fn listen(
    dir: &Path,
    client: &str,
    key: &str,
    handler: impl Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync + 'static,
) -> Result<Link> {
    if !valid(client, key) {
        return Err(UNAVAILABLE);
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| UNAVAILABLE)?;
    let addr = listener.local_addr().map_err(|_| UNAVAILABLE)?;
    let (tls, pin) = tls::server()?;
    let route = Route::new(client, key, addr, pin)?;
    let grant = Arc::new(Grant {
        tls,
        host: addr.to_string(),
        token: route.bearer(key),
        handler: Box::new(handler),
    });
    let live = Arc::new(Live(Mutex::new(Some(Vec::new()))));
    let link = Link {
        _published: Published::publish(dir, &route)?,
        addr,
        live: Arc::clone(&live),
    };
    thread::Builder::new()
        .name("mcp-listen".into())
        .spawn(move || {
            while live.open() {
                match listener.accept() {
                    Ok((socket, peer)) => {
                        if !peer.ip().is_loopback() {
                            continue;
                        }
                        let Some(pending) = live.begin(socket) else {
                            continue;
                        };
                        let grant = Arc::clone(&grant);
                        let _ =
                            thread::Builder::new()
                                .name("mcp-request".into())
                                .spawn(move || {
                                    let _ = grant.serve(pending);
                                });
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => thread::sleep(Duration::from_millis(150)),
                }
            }
        })
        .map_err(|_| UNAVAILABLE)?;
    Ok(link)
}

pub fn forward(dir: &Path, client: &str, key: &str, request: &[u8]) -> Result<Vec<u8>> {
    if !valid(client, key) {
        return Err(UNPAIRED);
    }
    if !(1..=http::REQUEST_LIMIT).contains(&request.len()) {
        return Err("Invalid MCP request length.");
    }
    let (route, addr) = Route::resolve(dir, client, key)?;
    let token = route.bearer(key);
    let mut conn = tls::client(route.pin.clone())?;
    let socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|_| ENDED)?;
    let _ = socket.set_nodelay(true);
    conn.complete_io(&mut Timed::new(&socket, 3))
        .map_err(|_| ENDED)?;
    let mut io = StreamOwned::new(conn, Timed::new(&socket, 50));
    let reply = http::send(&mut io, &addr.to_string(), &token, request)?;
    // A grant can change while the result is in transit. Discard rather
    // than retrying the request against a different note or workspace.
    let (current, _) = Route::resolve(dir, client, key)?;
    if current != route {
        return Err(ENDED);
    }
    Ok(reply)
}
