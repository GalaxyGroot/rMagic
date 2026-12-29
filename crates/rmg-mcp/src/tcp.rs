// SPDX-License-Identifier: MIT
//! Local TCP transport: a running rMagic serves its Magic to MCP clients on this machine.
//!
//! Security (as XCircuit's `remote.tcl`; anyone who can talk to the socket can run any Tcl,
//! and Tcl can run programs):
//! - it listens on 127.0.0.1 only, on a port chosen by the system or the user, and refuses peers that
//!   are not loopback;
//! - a client's first line must be the server's random token (128 bits, compared in
//!   constant time), else the connection is closed; port and token are in
//!   `<home>/.rmagic/mcp/rmagic-<pid>.json`, readable by the user only, deleted when the
//!   server stops;
//! - one client at a time; off unless started (File ▸ MCP server, `rmagic --mcp-serve`).
//!
//! After the token line (reply `ok`), the connection carries MCP's JSON-RPC lines, as stdio.
//! `rmagic mcp --attach [server_id]` ([`attach`]) bridges an MCP client's stdio to it.

use crate::json::{self, Json};
use crate::{read_line, serve, Server};
use rmg_core::Handle;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a client may take to send the token.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(10);

/// A running TCP server; stopped (and its file deleted) when dropped.
pub struct TcpServer {
    /// the port on 127.0.0.1
    pub port: u16,
    /// the token clients must send first
    pub token: String,
    /// the connection file
    pub info: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// `<home>/.rmagic/mcp` (HOME, else USERPROFILE).
pub fn info_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".rmagic").join("mcp")
}

/// 32 hex digits from the system's random source (`/dev/urandom`, else the OS-seeded keys
/// of std's `RandomState`, which come from the OS on every platform).
pub fn new_token() -> String {
    let mut bytes = [0u8; 16];
    let got = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !got {
        use std::hash::{BuildHasher, Hasher};
        for (i, chunk) in bytes.chunks_mut(8).enumerate() {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_usize(i);
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0),
            );
            for (b, v) in chunk.iter_mut().zip(h.finish().to_le_bytes()) {
                *b = v;
            }
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Equal without an early exit (the time does not tell how much of a guess was right).
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Write the connection file, readable by the user only.
fn write_info(path: &Path, body: &str) -> io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(body.as_bytes())
}

impl TcpServer {
    /// Start serving Magic (through `magic`) on `port` of 127.0.0.1 (0: the system
    /// chooses); the connection file goes in `dir` (normally [`info_dir`]).
    pub fn start(magic: Handle, dir: &Path, port: u16) -> io::Result<TcpServer> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = new_token();
        let id = format!("rmagic-{}", std::process::id());
        let info = dir.join(format!("{id}.json"));
        let body = Json::obj([
            ("server_id", Json::str(id)),
            ("host", Json::str("127.0.0.1")),
            ("port", Json::int(i64::from(port))),
            ("token", Json::str(token.clone())),
            ("pid", Json::int(i64::from(std::process::id()))),
        ])
        .to_pretty();
        write_info(&info, &body)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, token2) = (stop.clone(), token.clone());
        let thread = std::thread::Builder::new()
            .name("rmg-mcp-tcp".into())
            .spawn(move || accept_loop(&listener, &magic, &token2, &stop2))?;
        Ok(TcpServer {
            port,
            token,
            info,
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for TcpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_file(&self.info);
    }
}

fn accept_loop(listener: &TcpListener, magic: &Handle, token: &str, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue; // dropped: closes the connection
                }
                let _ = client(stream, magic, token, stop);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// One client: the token, then MCP until it disconnects (or the server stops).
fn client(stream: TcpStream, magic: &Handle, token: &str, stop: &AtomicBool) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(TOKEN_TIMEOUT))?;
    let mut out = stream.try_clone()?;
    let mut input = BufReader::new(stream);
    let first = read_line(&mut input, 256)?;
    let good = matches!(&first, Some(Ok(t)) if same(t.trim().as_bytes(), token.as_bytes()));
    if !good {
        out.write_all(b"error: bad token\n")?;
        return Ok(());
    }
    out.write_all(b"ok\n")?;
    // no time limit on requests from an authenticated client; check `stop` once a second
    input
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut server = Server::new(magic.clone());
    let mut reader = StopReader { inner: input, stop };
    serve(&mut server, &mut reader, &mut out)
}

/// A reader that retries read timeouts until the server is stopped (then ends the input).
struct StopReader<'a> {
    inner: BufReader<TcpStream>,
    stop: &'a AtomicBool,
}

impl Read for StopReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.inner.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(0);
                    }
                }
                r => return r,
            }
        }
    }
}

impl BufRead for StopReader<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        loop {
            // (a timeout leaves the buffer empty; ask again)
            match self.inner.fill_buf() {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(&[]);
                    }
                }
                Err(e) => return Err(e),
                Ok(_) => break,
            }
        }
        self.inner.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.inner.consume(n);
    }
}

/// The servers' connection files in `dir`: (server_id, port, token).
pub fn servers(dir: &Path) -> Vec<(String, u16, String)> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return v;
    };
    for e in rd.flatten() {
        let Ok(text) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        let Ok(j) = json::parse(&text) else { continue };
        let id = j.get("server_id").and_then(Json::as_str);
        let port = j
            .get("port")
            .and_then(Json::as_i64)
            .and_then(|p| u16::try_from(p).ok());
        let tok = j.get("token").and_then(Json::as_str);
        if let (Some(id), Some(port), Some(tok)) = (id, port, tok) {
            v.push((id.to_string(), port, tok.to_string()));
        }
    }
    v.sort();
    v
}

/// Connect to a server (by id, or the only / newest one in `dir`) and send the token.
pub fn connect(dir: &Path, server_id: Option<&str>) -> io::Result<TcpStream> {
    let list = servers(dir);
    let pick = match server_id {
        Some(id) => list.iter().find(|s| s.0 == id),
        None => list.last(),
    };
    let Some((id, port, token)) = pick else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "no rMagic MCP server in {} (start one with File ▸ MCP Server in rMagic, or `rmagic --mcp-serve`)",
                dir.display()
            ),
        ));
    };
    let mut s = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, *port)))?;
    s.write_all(format!("{token}\n").as_bytes())?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    if line.trim() != "ok" {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{id} refused the connection: {}", line.trim()),
        ));
    }
    Ok(s)
}

/// Bridge `input` / `output` (an MCP client's stdio) to a running rMagic's TCP server.
pub fn attach(
    dir: &Path,
    server_id: Option<&str>,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
) -> io::Result<()> {
    let s = connect(dir, server_id)?;
    let mut up = s.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut input, &mut up);
        let _ = up.shutdown(std::net::Shutdown::Write);
    });
    let mut down = s;
    io::copy(&mut down, &mut output)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn compares_in_full() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }
}
