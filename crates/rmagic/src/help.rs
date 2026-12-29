// SPDX-License-Identifier: MIT
//! The help pages (`rmagic --help`, `rmagic help <topic>`) and the check of the command
//! line before Magic starts.
//!
//! rmagic's only commands are `help` and `mcp`: otherwise what it does depends on its
//! options, as Magic's, so the pages are topics. Overview and pages come from [`TOPICS`]. A new way to start rmagic needs an
//! entry there with at least one example, and lines of 80 columns at most (tested below).

/// What `main` does with the command line.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Start as asked.
    Start,
    /// Print on standard output, exit 0.
    Help(String),
    /// Print on standard error, exit 2.
    Wrong(String),
}

struct Topic {
    name: &'static str,
    /// The option (or command) that selects it, if it has one.
    flag: Option<&'static str>,
    summary: &'static str,
    usage: &'static str,
    details: &'static str,
    options: &'static [(&'static str, &'static str)],
    examples: &'static [&'static str],
}

const START: &[(&str, &str)] = &[
    (
        "-T <tech>",
        "technology, e.g. scmos (default: the start-up file's)",
    ),
    (
        "-rcfile <file>",
        "start-up file, e.g. a PDK's (default: .magicrc)",
    ),
    ("-norcfile", "read no start-up file"),
];

const TOPICS: &[Topic] = &[
    Topic {
        name: "gui",
        flag: None,
        summary: "open the layout window (the default)",
        usage: "rmagic [options] [file ...]",
        details: "\
Files are cells (.mag, the extension is optional), .gds, .cif, .lef or .def
files. A .tcl file is run as a script; what follows it is left to the script.",
        options: &[
            ("-noconsole", "start without the Tcl console"),
            ("-r", "recover the cells of a crashed session"),
            (
                "--mcp-serve [port]",
                "start the window's MCP server (see help mcp)",
            ),
        ],
        examples: &[
            "rmagic -T scmos",
            "rmagic -T scmos inverter",
            "rmagic -rcfile $PDK_ROOT/ihp-sg13g2/libs.tech/magic/ihp-sg13g2.magicrc",
        ],
    },
    Topic {
        name: "batch",
        flag: Some("-dnull"),
        summary: "run a Tcl script without a window (-dnull)",
        usage: "rmagic -dnull -noconsole [options] <script.tcl> [argument ...]",
        details: "\
The script uses Magic's commands (load, box, paint, extract, gds, ...). $argv
is the whole command line; the script's own arguments are at its end.
End the script with `quit -noprompt`: without that, rmagic goes on reading
commands from standard input.",
        options: &[],
        examples: &[
            "rmagic -dnull -noconsole -T scmos script.tcl",
            "rmagic -dnull -noconsole -T scmos < commands.txt",
        ],
    },
    Topic {
        name: "mcp",
        flag: Some("mcp"),
        summary: "serve MCP on standard input and output",
        usage: "rmagic mcp [options]\n       rmagic mcp --attach [server]",
        details: "\
Started by an MCP client such as Claude Code, not by hand.
Alone it has a Magic of its own, without a window; the technology is scmos
unless -T is given. --attach connects to the layout in an open window; start
the server there first, with File > MCP Server > Start or by opening the
window with `rmagic --mcp-serve` (`--mcp-serve=8123` for a fixed port).
A cell called mcp opens with `rmagic mcp.mag`.",
        options: &[(
            "--attach [server]",
            "an open window; with several, name it: rmagic-<process id>",
        )],
        examples: &[
            "claude mcp add rmagic -- rmagic mcp",
            "claude mcp add rmagic-window -- rmagic mcp --attach",
            "rmagic mcp -T scmos",
            "rmagic --mcp-serve -T scmos inverter",
        ],
    },
    Topic {
        name: "render-view",
        flag: Some("--render-view"),
        summary: "draw a view script to a PNG (development)",
        usage: "rmagic --render-view <view.tcl> <out.png> [width height]",
        details: "\
For comparing rMagic's drawing with C Magic's. The size is 800 600 by default.",
        options: &[],
        examples: &["rmagic --render-view view.tcl out.png 800 600"],
    },
    Topic {
        name: "write-iconset",
        flag: Some("--write-iconset"),
        summary: "write the macOS icon files (development)",
        usage: "rmagic --write-iconset <folder>",
        details: "Used by the script that builds rMagic.app.",
        options: &[],
        examples: &["rmagic --write-iconset rMagic.iconset"],
    },
];

const OVERVIEW: &str = "\
usage: rmagic [options] [file ...]
       rmagic mcp [--attach [server]]
       rmagic help [topic]

Examples:
  rmagic -T scmos                               open the window
  rmagic -T scmos inverter.mag                  open a cell
  rmagic -rcfile <pdk>.magicrc                  start with a PDK
  rmagic -dnull -noconsole -T scmos script.tcl  run a script, no window
";

const OVERVIEW_END: &str = "\
Environment:
  CAD_ROOT     folder that holds magic/ (technologies, styles, scripts)
  TCL_LIBRARY  Tcl 9's script library

Exit status: 0 success, 1 failure, 2 usage error.

Run `rmagic help <topic>` for a topic's options and examples. Magic's own
commands are described at http://opencircuitdesign.com/magic/
More: https://github.com/GalaxyGroot/rMagic
";

fn rows(rows: &[(&str, &str)]) -> String {
    let w = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
    rows.iter()
        .map(|(a, b)| format!("  {a:<w$}  {b}\n"))
        .collect()
}

fn overview() -> String {
    let topics: Vec<(&str, &str)> = TOPICS.iter().map(|t| (t.name, t.summary)).collect();
    let mut options = START.to_vec();
    options.extend([
        ("-dnull", "no window (see the topic batch)"),
        ("-noconsole", "no Tcl console"),
        ("-r", "recover the cells of a crashed session"),
        ("--mcp-serve [port]", "start the window's MCP server"),
        ("-h, --help", "show help"),
        ("--version", "print the version"),
    ]);
    format!(
        "rmagic {} - Magic VLSI layout editor, without X11 or Tk\n\n{OVERVIEW}\n\
         Topics:\n{}\nOptions:\n{}\n{OVERVIEW_END}",
        env!("CARGO_PKG_VERSION"),
        rows(&topics),
        rows(&options),
    )
}

fn page(t: &Topic) -> String {
    let mut s = format!(
        "rmagic {} - {}\n\nusage: {}\n\n{}\n\n",
        t.name, t.summary, t.usage, t.details
    );
    let mut options: Vec<(&str, &str)> = Vec::new();
    if t.usage.contains("[options]") {
        options.extend(START);
    }
    options.extend(t.options);
    if !options.is_empty() {
        s.push_str(&format!("Options:\n{}\n", rows(&options)));
    }
    s.push_str("Examples:\n");
    for e in t.examples {
        s.push_str(&format!("  {e}\n"));
    }
    s
}

/// Edit distance, for "Did you mean".
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut next = vec![i + 1];
        for ((cb, up), diag) in b.iter().zip(row.iter().skip(1)).zip(&row) {
            let left = next.last().copied().unwrap_or(0);
            next.push((diag + usize::from(ca != *cb)).min(up + 1).min(left + 1));
        }
        row = next;
    }
    row.last().copied().unwrap_or(0)
}

fn wrong(what: &str, given: &str, known: &[&str], list: &str) -> Action {
    let near = known
        .iter()
        .map(|k| (distance(given, k), k))
        .filter(|(d, k)| *d <= 2 && 2 * *d < k.len())
        .min();
    let hint = near.map_or(String::new(), |(_, k)| format!("Did you mean `{k}`?\n"));
    Action::Wrong(format!("rmagic: unknown {what} `{given}`\n{hint}{list}\n"))
}

/// How Magic reads one of its options (`mainDoArgs` in utils/main.c, by its first
/// letters): `None` if it has no such option, else whether the next argument is its value.
fn magic_option(a: &str) -> Option<bool> {
    let mut c = a.chars().skip(1);
    match (c.next()?, c.next()) {
        // the value may be attached: -Tscmos, -dnull
        ('g' | 'i' | 'd' | 'm' | 'T', attached) => Some(attached.is_none()),
        ('r', None | Some('e')) => Some(false),
        ('r', Some('c')) => Some(true),
        ('D' | 'w', _) => Some(false),
        ('n', _) => matches!(a.chars().nth(3), Some('c' | 'w' | 'r')).then_some(false),
        _ => None,
    }
}

/// `--mcp-serve [port]` or `--mcp-serve=port` in the arguments: where it is, how many
/// arguments it takes, and the port (0: the system chooses; `None`: not a port). A number
/// after it is the port, anything else the next argument, as in Rxcircuit.
fn find_serve(args: &[String]) -> Option<(usize, usize, Option<u16>)> {
    let mut i = 0;
    while let Some(a) = args.get(i) {
        if a.to_ascii_lowercase().ends_with(".tcl") {
            return None; // the rest belongs to the script
        }
        if let Some(port) = a.strip_prefix("--mcp-serve=") {
            return Some((i, 1, port.parse().ok()));
        }
        if a == "--mcp-serve" {
            let port = args
                .get(i + 1)
                .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            return Some(match port {
                Some(p) => (i, 2, p.parse().ok()),
                None => (i, 1, Some(0)),
            });
        }
        let value = a.starts_with('-') && magic_option(a) == Some(true);
        i += 1 + usize::from(value);
    }
    None
}

/// Take `--mcp-serve` out of the arguments, which Magic does not know: the port the
/// window's MCP server is to use.
pub fn take_serve(args: &mut Vec<String>) -> Option<u16> {
    let (at, count, port) = find_serve(args)?;
    args.drain(at..at + count);
    port
}

/// Look at the arguments (without the program's name) before anything starts.
pub fn check(args: &[String]) -> Action {
    let is_help = |a: &str| matches!(a, "-h" | "-help" | "--help");
    let first = args.first().map_or("", String::as_str);
    if first == "help" {
        let Some(name) = args.get(1).map(String::as_str).filter(|a| !is_help(a)) else {
            return Action::Help(overview());
        };
        let bare = name.trim_start_matches('-');
        return match TOPICS
            .iter()
            .find(|t| t.name == bare || t.flag == Some(name))
        {
            Some(t) => Action::Help(page(t)),
            None => {
                let names: Vec<&str> = TOPICS.iter().map(|t| t.name).collect();
                wrong("topic", name, &names, "Run `rmagic help` for the topics.")
            }
        };
    }
    let mode = TOPICS
        .iter()
        .find(|t| t.flag.is_some_and(|f| f != "-dnull" && f == first));
    let usage = |what: &str| Action::Wrong(format!("rmagic: {what}\n"));
    // the options of rMagic up to 0.1.18
    match first {
        "--mcp" => return usage("`--mcp` is now `rmagic mcp`"),
        "--mcp-attach" => return usage("`--mcp-attach` is now `rmagic mcp --attach`"),
        _ => {}
    }
    if first == "mcp" && args.get(1).is_some_and(|a| a == "--attach") {
        if let Some(t) = mode.filter(|_| args.iter().any(|a| is_help(a))) {
            return Action::Help(page(t));
        }
        return match args.get(2) {
            Some(a) if a.starts_with('-') || args.len() > 3 => {
                usage("usage: rmagic mcp --attach [server]")
            }
            _ => Action::Start,
        };
    }
    let mut args = args.to_vec();
    let serve = find_serve(&args);
    if let Some((at, count, _)) = serve {
        args.drain(at..at + count);
    }
    let mut unknown = None;
    let mut batch = false;
    let mut rest = args
        .iter()
        .map(String::as_str)
        .skip(usize::from(mode.is_some()));
    while let Some(a) = rest.next() {
        if is_help(a) {
            let t = mode.or_else(|| TOPICS.iter().find(|t| batch && t.name == "batch"));
            return Action::Help(t.map_or_else(overview, page));
        }
        // what follows a script belongs to the script
        if a.to_ascii_lowercase().ends_with(".tcl") {
            break;
        }
        batch |= a == "-dnull";
        if a.starts_with('-') && a != "--version" {
            match magic_option(a) {
                Some(true) => {
                    rest.next();
                }
                Some(false) => {}
                None => unknown = unknown.or(Some(a)),
            }
        }
    }
    match unknown {
        None if serve.is_some_and(|s| s.2.is_none()) => {
            usage("--mcp-serve needs a port from 0 to 65535, or none")
        }
        None if serve.is_some() && (mode.is_some() || batch) => {
            usage("--mcp-serve is for the window; without one, use `rmagic mcp`")
        }
        Some(a) => {
            let mut known = vec![
                "-T",
                "-rcfile",
                "-norcfile",
                "-dnull",
                "-noconsole",
                "-nowindow",
                "--help",
                "--version",
                "--mcp-serve",
            ];
            known.extend(TOPICS.iter().filter_map(|t| t.flag));
            wrong("option", a, &known, "Run `rmagic help` for the options.")
        }
        None => Action::Start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Action {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        check(&args)
    }

    fn topic(name: &str) -> Action {
        Action::Help(page(TOPICS.iter().find(|t| t.name == name).unwrap()))
    }

    #[test]
    fn help_pages_are_complete_and_fit() {
        let mut pages = vec![overview()];
        for t in TOPICS {
            assert!(!t.examples.is_empty(), "{} has no example", t.name);
            assert!(overview().contains(t.summary));
            pages.push(page(t));
        }
        for line in pages.iter().flat_map(|p| p.lines()) {
            assert!(line.chars().count() <= 80, "over 80 columns: {line}");
        }
    }

    #[test]
    fn help_examples_are_accepted() {
        for e in TOPICS.iter().flat_map(|t| t.examples) {
            if let Some(line) = e.strip_prefix("rmagic ") {
                let line = line.split(" < ").next().unwrap();
                assert_eq!(run(line), Action::Start, "{e}");
            }
        }
    }

    #[test]
    fn help_is_found() {
        for l in [
            "help",
            "--help",
            "-h",
            "-T scmos --help",
            "--bogus -h",
            "help --help",
        ] {
            assert_eq!(run(l), Action::Help(overview()), "{l}");
        }
        assert_eq!(run("help batch"), topic("batch"));
        assert_eq!(run("-dnull -noconsole --help"), topic("batch"));
        assert_eq!(run("help mcp"), topic("mcp"));
        assert_eq!(run("mcp --help"), topic("mcp"));
        assert_eq!(run("mcp --attach -h"), topic("mcp"));
        assert_eq!(run("--mcp-serve --help"), Action::Help(overview()));
    }

    #[test]
    fn help_leaves_other_command_lines_alone() {
        for l in [
            "",
            "-T scmos inverter",
            "-Tscmos -d RMG -nowindow -norcfile a b",
            "-dnull -noconsole -T scmos script.tcl --help --other",
            "-T -h",
            "-rcfile --help",
            "-recover",
            "--version",
            "mcp",
            "mcp -T scmos",
            "mcp --attach",
            "mcp --attach rmagic-4242",
            "mcp.mag",
            "--mcp-serve",
            "--mcp-serve 8123 -T scmos inverter",
            "-T scmos --mcp-serve=8123 inverter",
            "-dnull -noconsole script.tcl --mcp-serve",
            "inverter help",
        ] {
            assert_eq!(run(l), Action::Start, "{l}");
        }
    }

    #[test]
    fn help_names_mistakes() {
        let text = |l: &str| match run(l) {
            Action::Wrong(s) => s,
            other => panic!("{l}: {other:?}"),
        };
        assert!(text("--versoin").contains("`--versoin`\nDid you mean `--version`?"));
        assert!(text("--mcp -T scmos").contains("is now `rmagic mcp`"));
        assert!(text("--mcp-attach").contains("is now `rmagic mcp --attach`"));
        assert!(text("mcp --attach a b").contains("usage: rmagic mcp --attach"));
        assert!(text("mcp --attach --bogus").contains("usage: rmagic mcp --attach"));
        assert!(text("--mcp-serve 70000").contains("port"));
        assert!(text("--mcp-serve=x").contains("port"));
        assert!(text("mcp --mcp-serve").contains("for the window"));
        assert!(text("--mcp-serve -dnull").contains("for the window"));
        assert!(text("help bach").contains("Did you mean `batch`?"));
        assert!(!text("-x").contains("--mcp"));
        assert!(text("-nofoo").contains("rmagic help"));
    }

    #[test]
    fn serve_is_taken_out() {
        for (line, left, port) in [
            ("-T scmos inverter", "-T scmos inverter", None),
            ("--mcp-serve", "", Some(0)),
            ("--mcp-serve 8123 inverter", "inverter", Some(8123)),
            ("--mcp-serve inverter", "inverter", Some(0)),
            ("-T scmos --mcp-serve=8123 a", "-T scmos a", Some(8123)),
            ("-T --mcp-serve", "-T --mcp-serve", None),
            ("s.tcl --mcp-serve", "s.tcl --mcp-serve", None),
        ] {
            let mut args: Vec<String> = line.split_whitespace().map(String::from).collect();
            assert_eq!(take_serve(&mut args), port, "{line}");
            assert_eq!(args.join(" "), left, "{line}");
        }
    }
}
