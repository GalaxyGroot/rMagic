// SPDX-License-Identifier: MIT
//! rmg-mcp (L3): an MCP (Model Context Protocol) server, so Claude Code and other MCP
//! clients can drive rMagic (P8-1).
//!
//! JSON-RPC 2.0, one message per line (MCP's stdio transport), over:
//! - **stdio** (`rmagic mcp`): the server starts its own Magic off screen;
//! - **local TCP** ([`tcp`]): a running rMagic window serves its Magic on 127.0.0.1, on a
//!   port chosen by the system (or the user), to clients that first send a random token. Port and token
//!   are in a file readable by the user only (as XCircuit's `remote.tcl`);
//!   `rmagic mcp --attach` bridges stdio to it.
//!
//! Magic's `socketcmd.tcl` (an unauthenticated eval server on all interfaces, TOOLS_REVIEW
//! M1) is not used. Messages are untrusted input: lines are limited to [`MAX_LINE`] bytes,
//! the JSON parser is strict and bounded ([`json`], from Rxcircuit's rxc-mcp), arguments
//! are type-checked, and nothing panics.
#![forbid(unsafe_code)]

pub mod base64;
pub mod export;
pub mod json;
pub mod tcp;
pub mod tools;

use json::Json;
use rmg_core::Handle;
use std::io::{self, BufRead, Write};

/// Server version reported by `initialize`.
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Protocol versions understood; the client's is echoed if listed, else the latest.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// Longest message line accepted, in bytes.
pub const MAX_LINE: usize = json::MAX_INPUT;

/// JSON-RPC error codes.
pub const PARSE_ERROR: i64 = -32700;
/// Not a JSON-RPC request.
pub const INVALID_REQUEST: i64 = -32600;
/// Unknown method.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// Bad parameters.
pub const INVALID_PARAMS: i64 = -32602;

const INSTRUCTIONS: &str = "Drives rMagic (the Magic VLSI layout editor: Magic's C core and \
Tcl, without X11/Tk). Magic commands are Tcl commands: run them with eval_tcl (e.g. \
'load inv', 'box 0 0 10 10', 'paint metal1', 'drc why', 'extract all'). Use search_commands \
and describe_command to find a command and its usage, list_windows to see the windows, and \
render to look at a window (PNG), export to write it as SVG, PDF or EPS.";

/// The MCP server: protocol handling over the tools.
pub struct Server {
    /// the tools, on one Magic
    pub tools: tools::Tools,
    /// `notifications/initialized` received
    pub initialized: bool,
}

fn response(id: Json, result: Json) -> String {
    Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        ("result", result),
    ])
    .to_json()
}

fn error(id: Json, code: i64, message: impl Into<String>) -> String {
    Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        (
            "error",
            Json::obj([
                ("code", Json::int(code)),
                ("message", Json::str(message.into())),
            ]),
        ),
    ])
    .to_json()
}

impl Server {
    /// A server on Magic (through `magic`).
    pub fn new(magic: Handle) -> Server {
        Server {
            tools: tools::Tools::new(magic),
            initialized: false,
        }
    }

    /// Handle one message (one line of JSON). Returns the reply line, or `None` for a
    /// notification.
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let msg = match json::parse(line) {
            Ok(m) => m,
            Err(e) => return Some(error(Json::Null, PARSE_ERROR, format!("parse error: {e}"))),
        };
        let Json::Obj(_) = msg else {
            return Some(error(
                Json::Null,
                INVALID_REQUEST,
                "invalid request: expected a JSON-RPC object (batches are not supported)",
            ));
        };
        let id = msg.get("id").cloned();
        if let Some(i) = &id {
            if !matches!(i, Json::Str(_) | Json::Num(_)) {
                return Some(error(
                    Json::Null,
                    INVALID_REQUEST,
                    "invalid request: id must be a string or a number",
                ));
            }
        }
        if msg.get("jsonrpc").and_then(Json::as_str) != Some("2.0") {
            return Some(error(
                id.unwrap_or(Json::Null),
                INVALID_REQUEST,
                "invalid request: jsonrpc must be \"2.0\"",
            ));
        }
        let Some(method) = msg.get("method").and_then(Json::as_str) else {
            return id
                .filter(|_| msg.get("result").is_none() && msg.get("error").is_none())
                .map(|i| error(i, INVALID_REQUEST, "invalid request: no method"));
        };
        let params = msg.get("params").cloned().unwrap_or(Json::Null);
        if !matches!(params, Json::Null | Json::Obj(_) | Json::Arr(_)) {
            return id.map(|i| error(i, INVALID_PARAMS, "params must be an object"));
        }
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };
        Some(self.request(id, method, &params))
    }

    fn request(&mut self, id: Json, method: &str, params: &Json) -> String {
        match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Json::as_str);
                let version = asked
                    .filter(|v| PROTOCOL_VERSIONS.contains(v))
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                response(
                    id,
                    Json::obj([
                        ("protocolVersion", Json::str(version)),
                        (
                            "capabilities",
                            Json::obj([("tools", Json::obj([("listChanged", Json::Bool(false))]))]),
                        ),
                        (
                            "serverInfo",
                            Json::obj([
                                ("name", Json::str(tools::SERVER_NAME)),
                                ("version", Json::str(SERVER_VERSION)),
                            ]),
                        ),
                        ("instructions", Json::str(INSTRUCTIONS)),
                    ]),
                )
            }
            "ping" => response(id, Json::obj::<&str>([])),
            "tools/list" => {
                let list: Vec<Json> = tools::defs().iter().map(|d| d.to_json()).collect();
                response(id, Json::obj([("tools", Json::Arr(list))]))
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Json::as_str) else {
                    return error(id, INVALID_PARAMS, "tools/call: 'name' must be a string");
                };
                let args = params.get("arguments").cloned().unwrap_or(Json::Null);
                if !matches!(args, Json::Null | Json::Obj(_)) {
                    return error(
                        id,
                        INVALID_PARAMS,
                        "tools/call: 'arguments' must be an object",
                    );
                }
                match self.tools.call(name, &args) {
                    None => error(id, INVALID_PARAMS, format!("unknown tool '{name}'")),
                    Some(r) => {
                        let (content, is_error) = match r {
                            Ok(c) => (c, false),
                            Err(t) => (vec![tools::Content::Text(t)], true),
                        };
                        response(
                            id,
                            Json::obj([
                                (
                                    "content",
                                    Json::Arr(content.iter().map(|c| c.to_json()).collect()),
                                ),
                                ("isError", Json::Bool(is_error)),
                            ]),
                        )
                    }
                }
            }
            _ => error(id, METHOD_NOT_FOUND, format!("method not found: {method}")),
        }
    }
}

/// Read one line of at most `max` bytes (without the line end). `Ok(None)` at end of
/// input; `Ok(Some(Err(..)))` for a line that is too long or not UTF-8 (the rest of the
/// line is skipped).
pub fn read_line(
    input: &mut impl BufRead,
    max: usize,
) -> io::Result<Option<Result<String, String>>> {
    let mut buf: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let chunk = match input.fill_buf() {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            if !any {
                return Ok(None);
            }
            break;
        }
        any = true;
        let (part, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (chunk.get(..i).unwrap_or_default(), Some(i + 1)),
            None => (chunk, None),
        };
        if !too_long {
            if buf.len() + part.len() > max {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(part);
            }
        }
        let used = done.unwrap_or(chunk.len());
        input.consume(used);
        if done.is_some() {
            break;
        }
    }
    if too_long {
        return Ok(Some(Err(format!(
            "message too large (more than {max} bytes)"
        ))));
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    Ok(Some(
        String::from_utf8(buf).map_err(|_| "message is not valid UTF-8".to_string()),
    ))
}

/// Serve MCP over `input` / `output` until the input ends.
pub fn serve(
    server: &mut Server,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> io::Result<()> {
    while let Some(line) = read_line(input, MAX_LINE)? {
        let reply = match line {
            Ok(l) if l.trim().is_empty() => continue,
            Ok(l) => server.handle(&l),
            Err(e) => Some(error(Json::Null, PARSE_ERROR, format!("parse error: {e}"))),
        };
        if let Some(r) = reply {
            output.write_all(r.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}
