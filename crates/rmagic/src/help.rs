// SPDX-License-Identifier: MIT
//! The help pages (`rmagic --help`, `rmagic help <topic>`) and the check of the command
//! line before Magic starts.
//!
//! rmagic has no subcommands: what it does depends on its options, so the pages are
//! topics. Overview and pages come from [`TOPICS`]. A new way to start rmagic needs an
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
    /// The option that selects it, if it has one.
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
        flag: Some("--mcp"),
        summary: "serve MCP on standard input and output (--mcp)",
        usage: "rmagic --mcp [options]",
        details: "\
For Claude Code and other MCP clients. Starts its own Magic without a window;
the technology is scmos unless -T is given.",
        options: &[],
        examples: &[
            "claude mcp add rmagic -- /path/to/rmagic --mcp",
            "rmagic --mcp -T scmos",
        ],
    },
    Topic {
        name: "mcp-attach",
        flag: Some("--mcp-attach"),
        summary: "connect an MCP client to an open rMagic window",
        usage: "rmagic --mcp-attach [server]",
        details: "\
First choose File > MCP Server > Start in that window. <server> is the name
of its file in ~/.rmagic/mcp without .json; it is needed only when several
windows have a server running.",
        options: &[],
        examples: &[
            "claude mcp add rmagic -- /path/to/rmagic --mcp-attach",
            "rmagic --mcp-attach rmagic-4242",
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
        .find(|t| t.flag.is_some_and(|f| f.starts_with("--") && f == first));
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
        assert_eq!(run("help --mcp"), topic("mcp"));
        assert_eq!(run("--mcp --help"), topic("mcp"));
        assert_eq!(run("--mcp-attach -h"), topic("mcp-attach"));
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
            "--mcp -T scmos",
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
        assert!(text("--mpc").contains("unknown option `--mpc`\nDid you mean `--mcp`?"));
        assert!(text("help bach").contains("Did you mean `batch`?"));
        assert!(!text("-x").contains("--mcp"));
        assert!(text("-nofoo").contains("rmagic help"));
    }
}
