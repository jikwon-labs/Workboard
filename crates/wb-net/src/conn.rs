// The byte stream under the sync connection and the /files requests: plain
// TCP for ws:// and http:// addresses (a server on the LAN or a tailnet),
// TLS on top of it for wss:// and https:// (a server behind Cloudflare
// Tunnel or another HTTPS front). Certificates are checked against the
// roots macOS trusts (the system keychain).

use rustls::pki_types::{CertificateDer, ServerName};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

pub struct Conn {
    stream: Stream,
    /// when the write going on started (see `watch_sends`)
    writing: Option<Arc<Writing>>,
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

/// The most one write hands the socket at a time: a write that waits longer
/// than the limit in `watch_sends` then means the bytes stopped moving, not
/// that a big message is still going out.
const WRITE_PIECE: usize = 64 << 10;

/// When the write going on started, in ms since `base()` plus one; 0 while
/// none is going on.
struct Writing(AtomicU64);

fn base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

fn now_ms() -> u64 {
    base().elapsed().as_millis() as u64 + 1
}

impl Conn {
    fn new(stream: Stream) -> Conn {
        Conn {
            stream,
            writing: None,
        }
    }

    /// The TCP connection underneath, for timeouts.
    pub fn tcp(&self) -> &TcpStream {
        match &self.stream {
            Stream::Plain(s) => s,
            Stream::Tls(t) => t.get_ref(),
        }
    }

    /// End the connection when one write waits more than `limit`: the
    /// socket's own write timeout doesn't end a blocked send everywhere
    /// (Windows went on waiting), so a small thread watches the writes and
    /// shuts the socket down, which ends the write with an error on every
    /// system. The thread ends with the connection.
    pub fn watch_sends(&mut self, limit: Duration) -> std::io::Result<()> {
        let writing = Arc::new(Writing(AtomicU64::new(0)));
        let tcp = self.tcp().try_clone()?;
        let weak: Weak<Writing> = Arc::downgrade(&writing);
        let every = (limit / 4).clamp(Duration::from_millis(50), Duration::from_secs(1));
        std::thread::Builder::new()
            .name("workboard-send-watch".into())
            .spawn(move || loop {
                std::thread::sleep(every);
                let Some(w) = weak.upgrade() else { return };
                let since = w.0.load(Ordering::Relaxed);
                if since != 0 && now_ms().saturating_sub(since) > limit.as_millis() as u64 {
                    let _ = tcp.shutdown(std::net::Shutdown::Both);
                    return;
                }
            })?;
        self.writing = Some(writing);
        Ok(())
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match &mut self.stream {
            Stream::Plain(s) => s.read(buf),
            // a front that closes without TLS's goodbye: the end, as with
            // plain TCP (what was read is checked by length and sha256)
            Stream::Tls(t) => match t.read(buf) {
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(0),
                r => r,
            },
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let Some(writing) = self.writing.clone() else {
            return match &mut self.stream {
                Stream::Plain(s) => s.write(buf),
                Stream::Tls(t) => t.write(buf),
            };
        };
        let buf = &buf[..buf.len().min(WRITE_PIECE)];
        writing.0.store(now_ms(), Ordering::Relaxed);
        let r = match &mut self.stream {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(t) => t.write(buf),
        };
        writing.0.store(0, Ordering::Relaxed);
        r
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let writing = self.writing.clone();
        if let Some(w) = &writing {
            w.0.store(now_ms(), Ordering::Relaxed);
        }
        let r = match &mut self.stream {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(t) => t.flush(),
        };
        if let Some(w) = &writing {
            w.0.store(0, Ordering::Relaxed);
        }
        r
    }
}

/// Certificates trusted on top of the system's (tests trust their own).
static EXTRA_ROOTS: Mutex<Vec<CertificateDer<'static>>> = Mutex::new(Vec::new());

/// Trust `der` (a DER certificate) for secure connections from now on.
/// For tests that put a TLS front with their own certificate before a
/// server; the app itself only trusts what macOS trusts.
pub fn trust_certificate(der: Vec<u8>) {
    EXTRA_ROOTS.lock().unwrap().push(CertificateDer::from(der));
    // made again with it on the next connection
    *CONFIG.lock().unwrap() = None;
}

/// The TLS setup every connection shares, made on the first secure
/// connection. One setup for all also keeps its session cache, so a
/// connection to a server talked to before resumes the TLS session instead
/// of a full handshake (each file request is a connection of its own).
static CONFIG: Mutex<Option<Arc<rustls::ClientConfig>>> = Mutex::new(None);

fn shared_tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    let mut c = CONFIG.lock().unwrap();
    if let Some(cfg) = &*c {
        return Ok(cfg.clone());
    }
    let cfg = tls_config()?;
    *c = Some(cfg.clone());
    Ok(cfg)
}

/// The roots the system trusts. None on iPad, where rustls-native-certs
/// finds nothing on a device and the Mac's files in the simulator, so the
/// simulator would pass where an iPad fails (the bundled roots stand in).
fn system_roots() -> &'static [CertificateDer<'static>] {
    static ROOTS: OnceLock<Vec<CertificateDer<'static>>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        if cfg!(target_os = "ios") {
            return Vec::new();
        }
        rustls_native_certs::load_native_certs().certs
    })
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    // a certificate the system has that this TLS library can't read is skipped
    let _ = roots.add_parsable_certificates(system_roots().iter().cloned());
    // iPad: the public roots that come with the app (see Cargo.toml)
    #[cfg(target_os = "ios")]
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for c in EXTRA_ROOTS.lock().unwrap().iter() {
        roots.add(c.clone()).map_err(|e| e.to_string())?;
    }
    if roots.is_empty() {
        return Err("This computer has no trusted certificates to check the server with.".into());
    }
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| e.to_string())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Connect to `host`:`port`, trying each address it has, and start TLS
/// when `tls`. The handshake itself happens on the first read or write.
pub fn dial(host: &str, port: u16, tls: bool, timeout: Duration) -> Result<Conn, String> {
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Can't find {}: {}", host, e))?
        .collect();
    let mut last = format!("Can't find {}", host);
    for sa in addrs {
        match TcpStream::connect_timeout(&sa, timeout) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                if !tls {
                    return Ok(Conn::new(Stream::Plain(s)));
                }
                let name = ServerName::try_from(host.to_string())
                    .map_err(|_| format!("{} isn't a name a certificate can be for.", host))?;
                let c = rustls::ClientConnection::new(shared_tls_config()?, name)
                    .map_err(|e| e.to_string())?;
                return Ok(Conn::new(Stream::Tls(Box::new(rustls::StreamOwned::new(
                    c, s,
                )))));
            }
            Err(e) => last = format!("Can't reach {}:{}: {}", host, port, e),
        }
    }
    Err(last)
}
