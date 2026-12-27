// SPDX-License-Identifier: MIT
//! The MCP tools: Tcl evaluation, the command catalog, the windows, rendering.

use crate::base64;
use crate::json::Json;
use rmg_core::Handle;
use std::path::PathBuf;

/// Server name reported by `initialize`.
pub const SERVER_NAME: &str = "rmagic";

/// Magic's command table (client, name, debug, usage, function, where), from the C sources
/// (`commands.tsv`, written by `xtask/audit/scripts/inventory.py`).
pub const COMMANDS: &str = include_str!("commands.tsv");

/// Longest tool text returned, in characters (the rest is cut, with a note).
const MAX_TEXT: usize = 200_000;

/// Tcl run around each `eval_tcl` script: `exit` / `quit` return an error while it runs,
/// so a client cannot close rMagic by accident (as XCircuit's remote.tcl). This is not a
/// sandbox: an MCP client can run any Tcl, as the user can in the console.
const EVAL_WRAPPER: &str = r#"
proc ::rmg::mcp_eval {script} {
    set saved {}
    foreach c {::exit ::quit ::magic::quit} {
        if {[info commands $c] ne {}} {
            rename $c ${c}_rmg_mcp_saved
            proc $c args {error "disabled for MCP clients: close rMagic from its window"}
            lappend saved $c
        }
    }
    set code [catch {uplevel #0 $script} res]
    foreach c $saved {
        rename $c {}
        rename ${c}_rmg_mcp_saved $c
    }
    if {$code == 1} { return -code error $res }
    return $res
}
"#;

/// A piece of a tool result.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// text
    Text(String),
    /// base64 image data and its MIME type
    Image {
        /// base64 data
        data: String,
        /// MIME type
        mime: &'static str,
    },
}

impl Content {
    /// MCP's JSON form.
    pub fn to_json(&self) -> Json {
        match self {
            Content::Text(t) => Json::obj([("type", Json::str("text")), ("text", Json::str(t))]),
            Content::Image { data, mime } => Json::obj([
                ("type", Json::str("image")),
                ("data", Json::str(data.clone())),
                ("mimeType", Json::str(*mime)),
            ]),
        }
    }
}

/// A tool's result: content, or an error message.
pub type ToolResult = Result<Vec<Content>, String>;

fn text(s: impl Into<String>) -> ToolResult {
    let mut s = s.into();
    if s.chars().count() > MAX_TEXT {
        s = s.chars().take(MAX_TEXT).collect();
        s.push_str("\n[... cut: more than 200000 characters]");
    }
    Ok(vec![Content::Text(s)])
}

/// A tool's definition (name, description, arguments).
pub struct ToolDef {
    /// name
    pub name: &'static str,
    /// description
    pub description: &'static str,
    /// `(name, type, description)` of each argument
    pub props: &'static [(&'static str, &'static str, &'static str)],
    /// required arguments
    pub required: &'static [&'static str],
}

impl ToolDef {
    /// MCP's JSON form (with the input schema).
    pub fn to_json(&self) -> Json {
        let props: Vec<(String, Json)> = self
            .props
            .iter()
            .map(|(k, ty, d)| {
                (
                    k.to_string(),
                    Json::obj([("type", Json::str(*ty)), ("description", Json::str(*d))]),
                )
            })
            .collect();
        let mut schema = vec![
            ("type".to_string(), Json::str("object")),
            ("properties".to_string(), Json::Obj(props)),
            ("additionalProperties".to_string(), Json::Bool(false)),
        ];
        if !self.required.is_empty() {
            schema.push((
                "required".to_string(),
                Json::Arr(self.required.iter().map(|r| Json::str(*r)).collect()),
            ));
        }
        Json::obj([
            ("name", Json::str(self.name)),
            ("description", Json::str(self.description)),
            ("inputSchema", Json::Obj(schema)),
        ])
    }
}

/// The tools.
pub fn defs() -> &'static [ToolDef] {
    &[
        ToolDef {
            name: "eval_tcl",
            description: "Evaluate a Tcl script in Magic's interpreter (every Magic command is a \
                Tcl command) and return what it printed and its result. Acts on the open layout, \
                as typed in rMagic's console. When Magic asks something it does nothing until \
                you run `::rmg::answer CHOICE`. exit/quit are disabled.",
            props: &[("script", "string", "the Tcl script")],
            required: &["script"],
        },
        ToolDef {
            name: "search_commands",
            description: "Search Magic's commands (name and usage text, case-insensitive). \
                Returns name, usage and the window type it applies to (all windows, layout, color, \
                netlist, 3D).",
            props: &[
                (
                    "query",
                    "string",
                    "words to look for (all must match); empty lists all",
                ),
                ("client", "string", "only this window type, e.g. layout"),
            ],
            required: &["query"],
        },
        ToolDef {
            name: "describe_command",
            description: "Usage of a Magic command and, when found, its documentation page \
                (Magic's doc/html) as text.",
            props: &[("name", "string", "the command name, e.g. paint")],
            required: &["name"],
        },
        ToolDef {
            name: "list_windows",
            description: "Magic's windows by type (layout, color, netlist, 3D) and the top cells.",
            props: &[],
            required: &[],
        },
        ToolDef {
            name: "render",
            description: "A PNG image of a Magic window as drawn (default: the first layout \
                window).",
            props: &[("window", "integer", "the window id (see list_windows)")],
            required: &[],
        },
        ToolDef {
            name: "export",
            description: "A Magic window as vector graphics, drawn as on screen (colours, \
                stipples, labels): SVG, PDF or EPS. With `path` the file is written there; \
                without, SVG is returned as text (PDF / EPS need a path).",
            props: &[
                (
                    "format",
                    "string",
                    "svg, pdf or eps (default: from path, else svg)",
                ),
                ("path", "string", "file to write"),
                (
                    "window",
                    "integer",
                    "the window id (default: the first layout window)",
                ),
            ],
            required: &[],
        },
    ]
}

/// The tools on one Magic.
pub struct Tools {
    magic: Handle,
    wrapped: bool,
}

/// One row of [`COMMANDS`].
struct Cmd<'a> {
    client: &'a str,
    name: &'a str,
    debug: bool,
    usage: &'a str,
}

fn commands() -> impl Iterator<Item = Cmd<'static>> {
    COMMANDS.lines().skip(1).filter_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        Some(Cmd {
            client: c.first()?,
            name: c.get(1)?,
            debug: c.get(2).is_some_and(|d| !d.is_empty()),
            usage: c.get(3).copied().unwrap_or(""),
        })
    })
}

/// Magic's command-table client names as users know them.
fn client_name(c: &str) -> &str {
    match c {
        "wind" => "all windows",
        "DBW" => "layout",
        "CMW" => "color",
        "NM" => "netlist",
        "W3D" => "3D",
        other => other,
    }
}

/// Search the command table: every word of `query` in the name or usage.
pub fn search(query: &str, client: Option<&str>) -> Vec<String> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let client = client.map(str::to_lowercase);
    commands()
        .filter(|c| !c.debug)
        .filter(|c| {
            client.as_deref().is_none_or(|w| {
                client_name(c.client).to_lowercase() == w || c.client.to_lowercase() == w
            })
        })
        .filter(|c| {
            let hay = format!("{} {}", c.name, c.usage).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|c| format!("{}\t{}\t[{}]", c.name, c.usage, client_name(c.client)))
        .collect()
}

/// Text of an HTML page: tags removed, common entities decoded, blank lines collapsed.
pub fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    for ch in html.chars() {
        match (in_tag, ch) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                let t = tag.to_lowercase();
                if [
                    "p", "br", "/h", "h", "tr", "li", "/pre", "pre", "dt", "dd", "/table",
                ]
                .iter()
                .any(|p| t.starts_with(p))
                {
                    out.push('\n');
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    let mut lines: Vec<&str> = Vec::new();
    for l in out.lines().map(str::trim_end) {
        if l.trim().is_empty() && lines.last().is_none_or(|p| p.trim().is_empty()) {
            continue;
        }
        lines.push(l);
    }
    lines.join("\n").trim().to_string()
}

/// Where Magic's HTML documentation may be: the runtime's, then the source tree's.
fn doc_dirs() -> Vec<PathBuf> {
    let mut d = Vec::new();
    if let Some(c) = std::env::var_os("CAD_ROOT") {
        d.push(PathBuf::from(c).join("magic/doc/html"));
    }
    d.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/html"));
    d
}

/// Command names are letters, digits, '_' and '-' (no paths).
fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() < 64
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl Tools {
    /// Tools on Magic (through `magic`).
    pub fn new(magic: Handle) -> Tools {
        Tools {
            magic,
            wrapped: false,
        }
    }

    /// Run tool `name`; `None` if there is no such tool.
    pub fn call(&mut self, name: &str, args: &Json) -> Option<ToolResult> {
        let def = defs().iter().find(|d| d.name == name)?;
        if let Err(e) = check_args(def, args) {
            return Some(Err(e));
        }
        let s = |k: &str| args.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        Some(match name {
            "eval_tcl" => self.eval_tcl(&s("script")),
            "search_commands" => {
                let client = args.get("client").and_then(Json::as_str);
                let hits = search(&s("query"), client);
                if hits.is_empty() {
                    text("no command matches")
                } else {
                    text(format!("{} commands:\n{}", hits.len(), hits.join("\n")))
                }
            }
            "describe_command" => describe(&s("name")),
            "list_windows" => self.list_windows(),
            "export" => self.export(args),
            _ => self.render(args.get("window").and_then(Json::as_i64)),
        })
    }

    fn eval_tcl(&mut self, script: &str) -> ToolResult {
        if !self.wrapped {
            let r = self.magic.eval(EVAL_WRAPPER).map_err(|e| e.to_string())?;
            if !r.ok() {
                return Err(format!("setting up eval_tcl: {}", r.result));
            }
            let r = self
                .magic
                .eval(rmg_core::QUESTIONS)
                .map_err(|e| e.to_string())?;
            if !r.ok() {
                return Err(format!("setting up Magic's questions: {}", r.result));
            }
            self.wrapped = true;
        }
        let quoted = format!("::rmg::mcp_eval {}", tcl_quote(script));
        let r = self.magic.eval(&quoted).map_err(|e| e.to_string())?;
        let mut out = String::new();
        out.push_str(&r.stdout);
        out.push_str(&r.stderr);
        if r.ok() {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            if !r.result.is_empty() {
                out.push_str(&r.result);
            } else if out.is_empty() {
                out.push_str("(ok, empty result)");
            }
            text(out)
        } else {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("error: ");
            out.push_str(&r.result);
            Err(out)
        }
    }

    fn list_windows(&self) -> ToolResult {
        let r = self
            .magic
            .eval(
                "set rmg_r {}; foreach rmg_t {layout color netlist wind3d} { \
                 if {![catch {windownames $rmg_t} rmg_w] && $rmg_w ne {}} { \
                 lappend rmg_r \"$rmg_t: $rmg_w\" } }; \
                 lappend rmg_r \"top cells: [cellname list top]\"; join $rmg_r \\n",
            )
            .map_err(|e| e.to_string())?;
        if r.ok() {
            text(r.result)
        } else {
            Err(r.result)
        }
    }

    fn export(&self, args: &Json) -> ToolResult {
        let wid = self.window_id(args.get("window").and_then(Json::as_i64))?;
        let path = args
            .get("path")
            .and_then(Json::as_str)
            .map(std::path::PathBuf::from);
        let format = match args.get("format").and_then(Json::as_str) {
            Some(f) => {
                crate::export::Format::parse(f).ok_or_else(|| format!("unknown format {f:?}"))?
            }
            None => path
                .as_deref()
                .and_then(crate::export::Format::of_path)
                .unwrap_or(crate::export::Format::Svg),
        };
        let data = crate::export::export(&self.magic, wid, format)?;
        match path {
            Some(p) => {
                std::fs::write(&p, &data).map_err(|e| format!("{}: {e}", p.display()))?;
                text(format!(
                    "wrote {} ({} bytes, {format:?})",
                    p.display(),
                    data.len()
                ))
            }
            None if format == crate::export::Format::Svg => {
                text(String::from_utf8_lossy(&data).into_owned())
            }
            None => Err("PDF and EPS need a path".into()),
        }
    }

    /// `window`, or the first layout window.
    fn window_id(&self, window: Option<i64>) -> Result<i32, String> {
        match window {
            Some(w) => i32::try_from(w).map_err(|_| "window: out of range".to_string()),
            None => {
                let r = self
                    .magic
                    .eval("lindex [windownames layout] 0")
                    .map_err(|e| e.to_string())?;
                r.result
                    .trim()
                    .parse()
                    .map_err(|_| "no layout window".to_string())
            }
        }
    }

    fn render(&self, window: Option<i64>) -> ToolResult {
        let wid = match window {
            Some(w) => i32::try_from(w).map_err(|_| "window: out of range".to_string())?,
            None => {
                let r = self
                    .magic
                    .eval("lindex [windownames layout] 0")
                    .map_err(|e| e.to_string())?;
                r.result
                    .trim()
                    .parse()
                    .map_err(|_| "no layout window to render".to_string())?
            }
        };
        // bring the window's pixels up to date (as rmagic --render-view)
        let _ = self.magic.eval("redraw");
        let png = self
            .magic
            .run(move || rmg_driver::window_png(wid))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("window {wid} has no pixels (see list_windows)"))?;
        Ok(vec![Content::Image {
            data: base64::encode(&png),
            mime: "image/png",
        }])
    }
}

fn describe(name: &str) -> ToolResult {
    if !valid_name(name) {
        return Err(format!("not a command name: {name:?}"));
    }
    let rows: Vec<String> = commands()
        .filter(|c| c.name == name)
        .map(|c| {
            format!(
                "{} [{}{}]",
                c.usage,
                client_name(c.client),
                if c.debug { ", debug" } else { "" }
            )
        })
        .collect();
    let doc = doc_dirs()
        .into_iter()
        .find_map(|d| std::fs::read_to_string(d.join(format!("{name}.html"))).ok())
        .map(|h| html_text(&h));
    if rows.is_empty() && doc.is_none() {
        return Err(format!(
            "unknown command {name:?} (try search_commands; Tcl procedures: eval_tcl 'info body ...')"
        ));
    }
    let mut out = format!("Usage:\n{}", rows.join("\n"));
    if let Some(d) = doc {
        out.push_str("\n\nDocumentation:\n");
        out.push_str(&d);
    }
    text(out)
}

/// Brace-quote `s` for Tcl when its braces balance (and it does not end in a backslash),
/// else backslash-quote every special character.
pub fn tcl_quote(s: &str) -> String {
    let mut depth: i64 = 0;
    let mut ok = true;
    let mut prev_bs = false;
    for c in s.chars() {
        if prev_bs {
            prev_bs = false;
            continue;
        }
        match c {
            '\\' => prev_bs = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    ok = false;
                    break;
                }
            }
            _ => {}
        }
    }
    if ok && depth == 0 && !prev_bs {
        return format!("{{{s}}}");
    }
    let mut out = String::new();
    for c in s.chars() {
        if "\\{}[]$\"; \t\n".contains(c) {
            out.push('\\');
            match c {
                '\n' => out.push('n'),
                '\t' => out.push('t'),
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Check `args` against the tool's arguments: known names, right types, required present.
fn check_args(def: &ToolDef, args: &Json) -> Result<(), String> {
    let members = args.as_object().unwrap_or_default();
    for (k, v) in members {
        let Some((_, ty, _)) = def.props.iter().find(|(n, _, _)| n == k) else {
            return Err(format!("{}: unknown argument '{k}'", def.name));
        };
        let good = match *ty {
            "string" => v.as_str().is_some(),
            "integer" => v.as_i64().is_some(),
            _ => true,
        };
        if !good {
            return Err(format!("{}: argument '{k}' must be a {ty}", def.name));
        }
    }
    for r in def.required {
        if !members.iter().any(|(k, _)| k == r) {
            return Err(format!("{}: missing argument '{r}'", def.name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_the_command_table() {
        let hits = search("paint", None);
        assert!(hits.iter().any(|h| h.starts_with("paint\t")), "{hits:?}");
        assert!(search("zzznotacommand", None).is_empty());
        let all = search("", Some("layout"));
        assert!(all.len() > 50, "{}", all.len());
    }

    #[test]
    fn describes_with_the_doc_page() {
        let c = describe("paint");
        let t = match c.as_deref() {
            Ok([Content::Text(t)]) => t.as_str(),
            _ => "",
        };
        assert!(
            t.contains("Usage:") && t.contains("Documentation:"),
            "{c:?}"
        );
        assert!(describe("../etc/passwd").is_err());
        assert!(describe("notacommand").is_err());
    }

    #[test]
    fn html_to_text() {
        assert_eq!(
            html_text("<h1>Box</h1><p>a &lt;b&gt; &amp; c</p>"),
            "Box\n\na <b> & c"
        );
    }

    #[test]
    fn quotes_tcl() {
        assert_eq!(tcl_quote("puts hi"), "{puts hi}");
        assert_eq!(tcl_quote("puts \\{"), "{puts \\{}");
        assert_eq!(tcl_quote("a}"), "a\\}");
    }

    #[test]
    fn checks_arguments() {
        let def = &defs()[0];
        let ok = Json::obj([("script", Json::str("x"))]);
        assert!(check_args(def, &ok).is_ok());
        assert!(check_args(def, &Json::obj::<&str>([])).is_err());
        assert!(check_args(def, &Json::obj([("script", Json::int(1))])).is_err());
        assert!(check_args(def, &Json::obj([("x", Json::str("1"))])).is_err());
    }
}
