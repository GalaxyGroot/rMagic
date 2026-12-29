// SPDX-License-Identifier: MIT
//! rmg-mcp's TCP transport against Magic (P8-1): loopback only, token required (wrong or
//! missing token refused and closed), connection file private and removed on stop, MCP
//! served after the token.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use rmg_core::Magic;
use rmg_mcp::tcp;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

/// A test socket that fails instead of hanging.
fn timed(s: TcpStream) -> TcpStream {
    s.set_read_timeout(Some(Duration::from_secs(20)))
        .expect("timeout");
    s.set_write_timeout(Some(Duration::from_secs(20)))
        .expect("timeout");
    s
}

#[test]
fn tcp_transport() {
    // rMagic's driver, as `rmagic mcp`: Magic's null driver would watch stdin when it is
    // a terminal (grNull.c), which a test run from a shell has
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    m.eval("load rmg_tcp_t").expect("load");
    // ---- TCP: loopback, token, private file, removed on stop
    let dir: PathBuf = std::env::temp_dir().join(format!("rmg-mcp-{}", std::process::id()));
    let server = match tcp::TcpServer::start(m.handle(), &dir, 0) {
        Ok(s) => s,
        // some sandboxes forbid new programs to open sockets, even on 127.0.0.1
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                && std::env::var_os("RMG_REQUIRE_SOCKETS").is_none() =>
        {
            eprintln!("SKIPPED tcp_transport: binding 127.0.0.1 is not permitted here ({e}); run with RMG_REQUIRE_SOCKETS=1 where sockets are allowed");
            return;
        }
        Err(e) => panic!("tcp: {e}"),
    };
    assert!(server.info.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&server.info)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "connection file readable by the user only"
        );
    }
    let listed = tcp::servers(&dir);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].1, listed[0].2.as_str()),
        (server.port, server.token.as_str())
    );
    // bound to 127.0.0.1 only: the port is not open on another local address
    if let Some(other) = local_non_loopback() {
        assert!(
            TcpStream::connect_timeout(&(other, server.port).into(), Duration::from_secs(3))
                .is_err(),
            "the server must not listen on {other}"
        );
    }
    // a wrong token is refused and the connection closed
    let mut bad = timed(TcpStream::connect(("127.0.0.1", server.port)).expect("connect"));
    bad.write_all(b"0123456789abcdef0123456789abcdef\n")
        .expect("send");
    let mut r = BufReader::new(bad.try_clone().expect("clone"));
    let mut line = String::new();
    r.read_line(&mut line).expect("reply");
    assert!(line.starts_with("error"), "{line}");
    bad.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
        .ok();
    line.clear();
    assert_eq!(
        r.read_line(&mut line).unwrap_or(0),
        0,
        "closed after a bad token: {line}"
    );
    // without the token, a request is not served
    let mut raw = timed(TcpStream::connect(("127.0.0.1", server.port)).expect("connect"));
    raw.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
        .expect("send");
    let mut r = BufReader::new(raw);
    line.clear();
    r.read_line(&mut line).expect("reply");
    assert!(line.starts_with("error"), "{line}");
    // with the token: MCP over the socket
    let sock = timed(tcp::connect(&dir, None).expect("connect with token"));
    let mut w = sock.try_clone().expect("clone");
    w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"eval_tcl\",\"arguments\":{\"script\":\"cellname list top\"}}}\n")
        .expect("send");
    let mut r = BufReader::new(sock);
    line.clear();
    r.read_line(&mut line).expect("reply");
    assert!(line.contains("rmg_tcp_t"), "{line}");
    drop(w);
    drop(r);
    let info = server.info.clone();
    drop(server);
    assert!(
        !info.exists(),
        "connection file removed when the server stops"
    );
    assert!(tcp::connect(&dir, None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A non-loopback IPv4 address of this machine, if any (the one used for outgoing
/// traffic; no packet is sent).
fn local_non_loopback() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}
