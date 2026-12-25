// SPDX-License-Identifier: MIT
//! rmg-mcp against Magic (P8-1): the protocol and every tool (the TCP transport: tcp.rs).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use rmg_core::Magic;
use rmg_mcp::json::{self, Json};
use rmg_mcp::{serve, Server};

fn call(s: &mut Server, id: i64, method: &str, params: Json) -> Json {
    let msg = Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", Json::int(id)),
        ("method", Json::str(method)),
        ("params", params),
    ]);
    let r = s.handle(&msg.to_json()).expect("a reply");
    json::parse(&r).expect("reply is JSON")
}

fn tool(s: &mut Server, name: &str, args: Json) -> (bool, Vec<Json>) {
    let r = call(
        s,
        7,
        "tools/call",
        Json::obj([("name", Json::str(name)), ("arguments", args)]),
    );
    let res = r.get("result").unwrap_or_else(|| panic!("{name}: {r:?}"));
    let err = res.get("isError").and_then(Json::as_bool).unwrap_or(true);
    (
        err,
        res.get("content")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .to_vec(),
    )
}

fn text_of(c: &[Json]) -> String {
    c.iter()
        .filter_map(|c| c.get("text").and_then(Json::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

fn script(s: &str) -> Json {
    Json::obj([("script", Json::str(s))])
}

#[test]
fn mcp_against_magic() {
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    let mut s = Server::new(m.handle());

    // ---- protocol
    let init = call(
        &mut s,
        1,
        "initialize",
        Json::obj([("protocolVersion", Json::str("2025-03-26"))]),
    );
    let res = init.get("result").expect("initialize result");
    assert_eq!(
        res.get("protocolVersion").and_then(Json::as_str),
        Some("2025-03-26")
    );
    assert!(s
        .handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .is_none());
    assert!(s.initialized);
    let list = call(&mut s, 2, "tools/list", Json::Null);
    let names: Vec<&str> = list
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Json::as_array)
        .expect("tools")
        .iter()
        .filter_map(|t| t.get("name").and_then(Json::as_str))
        .collect();
    assert_eq!(
        names,
        [
            "eval_tcl",
            "search_commands",
            "describe_command",
            "list_windows",
            "render",
            "export"
        ]
    );
    let bad = json::parse(&s.handle("{not json").expect("reply")).expect("json");
    assert_eq!(
        bad.get("error")
            .and_then(|e| e.get("code"))
            .and_then(Json::as_i64),
        Some(-32700)
    );
    let nom = call(&mut s, 3, "no/such", Json::Null);
    assert_eq!(
        nom.get("error")
            .and_then(|e| e.get("code"))
            .and_then(Json::as_i64),
        Some(-32601)
    );
    let (err, c) = tool(&mut s, "eval_tcl", Json::obj([("script", Json::int(3))]));
    assert!(err && text_of(&c).contains("must be a string"));

    // ---- eval_tcl: output and result; errors; exit / quit refused, Magic still running
    let (err, c) = tool(&mut s, "eval_tcl", script("puts hello; expr {1 + 2}"));
    let t = text_of(&c);
    assert!(!err && t.contains("hello") && t.ends_with('3'), "{t}");
    let (err, c) = tool(&mut s, "eval_tcl", script("nosuchcommand_xyz"));
    assert!(err && text_of(&c).contains("invalid command name"), "{c:?}");
    for q in ["exit", "quit", "magic::quit"] {
        let (err, c) = tool(&mut s, "eval_tcl", script(q));
        assert!(
            err && text_of(&c).contains("disabled for MCP"),
            "{q}: {c:?}"
        );
    }
    assert_eq!(
        m.eval("info commands ::exit").expect("eval").result,
        "::exit",
        "exit restored"
    );
    // unbalanced braces are passed as one script too
    let (err, c) = tool(
        &mut s,
        "eval_tcl",
        script("set rmg_t \"a}b\"; string length $rmg_t"),
    );
    assert!(!err && text_of(&c).ends_with('3'), "{c:?}");

    // ---- catalog
    let (err, c) = tool(
        &mut s,
        "search_commands",
        Json::obj([("query", Json::str("paint"))]),
    );
    assert!(!err && text_of(&c).contains("paint\t"), "{c:?}");
    let (err, c) = tool(
        &mut s,
        "describe_command",
        Json::obj([("name", Json::str("box"))]),
    );
    assert!(!err && text_of(&c).contains("Documentation:"), "{c:?}");
    let (err, _) = tool(
        &mut s,
        "describe_command",
        Json::obj([("name", Json::str("../x"))]),
    );
    assert!(err);

    // ---- windows and render: paint, then the PNG shows the layout
    let (err, _) = tool(
        &mut s,
        "eval_tcl",
        script("openwindow; load rmg_mcp_t; box 0 0 20 20; paint metal1; select clear; view"),
    );
    assert!(!err);
    let (err, c) = tool(&mut s, "list_windows", Json::Null);
    let t = text_of(&c);
    assert!(
        !err && t.contains("layout: ") && t.contains("rmg_mcp_t"),
        "{t}"
    );
    let (err, c) = tool(&mut s, "render", Json::Null);
    assert!(!err, "{c:?}");
    assert_eq!(
        c[0].get("mimeType").and_then(Json::as_str),
        Some("image/png")
    );
    let data = c[0].get("data").and_then(Json::as_str).expect("data");
    assert!(data.starts_with("iVBORw0KGgo"), "PNG signature");
    assert!(data.len() > 1000);
    let (err, c) = tool(&mut s, "render", Json::obj([("window", Json::int(999))]));
    assert!(err && text_of(&c).contains("no pixels"));

    // ---- export: the window as vector graphics (stippled nwell, a label)
    let (err, _) = tool(
        &mut s,
        "eval_tcl",
        script("box 30 0 40 10; paint nwell; box 0 0 0 0; label Hello; select clear; view"),
    );
    assert!(!err);
    let (err, c) = tool(&mut s, "export", Json::Null);
    let svg = text_of(&c);
    assert!(
        !err && svg.starts_with("<?xml") && svg.contains("<svg"),
        "{}",
        &svg[..svg.len().min(200)]
    );
    assert!(svg.contains("<path d=\"M"), "filled shapes");
    assert!(
        svg.contains("<pattern id="),
        "the stippled nwell keeps its pattern"
    );
    let dir = std::env::temp_dir().join(format!("rmg-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    for (f, magic_bytes) in [
        ("w.pdf", &b"%PDF-1.4"[..]),
        ("w.eps", &b"%!PS-Adobe-3.0 EPSF"[..]),
        ("w.svg", &b"<?xml"[..]),
    ] {
        let path = dir.join(f);
        let (err, c) = tool(
            &mut s,
            "export",
            Json::obj([("path", Json::str(path.to_string_lossy()))]),
        );
        assert!(!err, "{f}: {c:?}");
        let data = std::fs::read(&path).expect("written");
        assert!(data.starts_with(magic_bytes), "{f}");
    }
    let (err, c) = tool(&mut s, "export", Json::obj([("format", Json::str("pdf"))]));
    assert!(err && text_of(&c).contains("need a path"));
    let (err, _) = tool(&mut s, "export", Json::obj([("format", Json::str("png"))]));
    assert!(err);
    let _ = std::fs::remove_dir_all(&dir);

    // ---- stdio framing: one reply line per request, nothing else on the output
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"eval_tcl\",\"arguments\":{\"script\":\"puts noise\"}}}\n";
    let mut out = Vec::new();
    serve(&mut s, &mut &input[..], &mut out).expect("serve");
    let lines: Vec<&str> = std::str::from_utf8(&out).expect("utf8").lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| json::parse(l).is_ok()), "{lines:?}");
}
