// SPDX-License-Identifier: MIT
//! The Help menu: the command catalog (Find Command), Quick Start, the tutorials and
//! command pages in `runtime/magic/docs` (opened with the system's programs) and the
//! tutorials' practice cells.
//!
//! The catalog joins Magic's command table (`rmg_mcp::tools::COMMANDS`) with Magic's HTML
//! command pages, read when the window is first opened.

use crate::keybind;
use eframe::egui;
use rmg_core::Magic;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Magic's website (Help ▸ Magic Website).
pub const WEBSITE: &str = "https://opencircuitdesign.com/magic/";

/// The help files: `magic/docs` in the runtime folder.
pub fn docs_dir() -> Option<PathBuf> {
    rmg_core::find_cad_root()
        .map(|r| r.join("magic").join("docs"))
        .filter(|d| d.is_dir())
}

/// A help file that is there.
pub fn doc(rel: &str) -> Result<PathBuf, String> {
    let dir = docs_dir().ok_or("the help files (magic/docs) are not installed")?;
    let f = dir.join(rel);
    if f.is_file() {
        Ok(f)
    } else {
        Err(format!("the help file {} is missing", f.display()))
    }
}

/// Open a file or web address with the system's program for it.
pub fn open_external(target: &str) -> Result<(), String> {
    let (prog, target) = if cfg!(windows) {
        // Explorer takes only backslashes in file names
        let t = if target.contains("://") {
            target.to_string()
        } else {
            target.replace('/', "\\")
        };
        ("explorer.exe", t)
    } else if cfg!(target_os = "macos") {
        ("open", target.to_string())
    } else {
        ("xdg-open", target.to_string())
    };
    let mut child = std::process::Command::new(prog)
        .arg(&target)
        .spawn()
        .map_err(|e| format!("cannot open {target}: {prog}: {e}"))?;
    // collect its exit status, so no dead process is left behind
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A command in the catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// name as typed
    pub name: String,
    /// where it works, when not in a layout window ("netlist window", ...)
    pub place: &'static str,
    /// one sentence
    pub short: String,
    /// how to write it
    pub usage: String,
    /// the page's longer text
    pub summary: String,
    /// its page in `docs/commands`, if it has one
    pub page: Option<String>,
    /// for debugging Magic itself
    pub debug: bool,
}

/// The text of a piece of HTML, as Magic's pages use it.
fn text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let push = |out: &mut String, s: &str| {
        let s = s.replace("&lt;", "<").replace("&gt;", ">");
        for w in s.replace("&amp;", "&").split_inclusive(char::is_whitespace) {
            let word = w.trim_end();
            if !word.is_empty() {
                out.push_str(word);
            }
            if word.len() < w.len() && !out.is_empty() && !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
        }
    };
    let line = |out: &mut String| {
        while out.ends_with(' ') {
            out.pop();
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    };
    while let Some(i) = rest.find('<') {
        push(&mut out, &rest[..i]);
        let Some(n) = rest[i..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[i + 1..i + n].to_ascii_uppercase();
        match tag.split_whitespace().next().unwrap_or("") {
            "BR" | "TR" | "BLOCKQUOTE" | "/BLOCKQUOTE" | "DL" | "/DL" | "/PRE" => line(&mut out),
            "DT" | "LI" => {
                line(&mut out);
                out.push_str("• ");
            }
            "DD" => {
                line(&mut out);
                out.push_str("     ");
            }
            "P" => {
                line(&mut out);
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push('\n');
                }
            }
            _ => {}
        }
        rest = &rest[i + n + 1..];
    }
    push(&mut out, rest);
    out.trim().to_string()
}

/// A command page: one sentence, usage, summary.
fn parse_page(html: &str) -> Option<(String, String, String)> {
    let body = &html[html.find("<H2>")? + 4..];
    let (_, body) = body.split_once("</H2>")?;
    let mut parts = body.split("<H3>");
    let short = text(parts.next()?).replace('\n', " ");
    let (mut usage, mut summary) = (String::new(), String::new());
    for p in parts {
        let Some((title, t)) = p.split_once("</H3>") else {
            continue;
        };
        match title.trim().trim_end_matches(':') {
            "Usage" => usage = text(t),
            "Summary" => summary = text(t),
            _ => {}
        }
    }
    Some((short, usage, summary))
}

/// The folder of a window client's pages, and how the catalog names the place.
fn client(c: &str) -> (&'static str, &'static str) {
    match c {
        "NM" => ("netlist/", "netlist window"),
        "CMW" => ("color/", "color map window"),
        "W3D" => ("3d/", "3D window"),
        _ => ("", ""),
    }
}

/// The catalog: Magic's command table and the pages in `docs/commands` (if installed).
pub fn catalog(docs: Option<&Path>) -> Vec<Command> {
    let mut out: Vec<Command> = Vec::new();
    for l in rmg_mcp::tools::COMMANDS.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        let (Some(cl), Some(name), Some(debug), Some(usage)) =
            (c.first(), c.get(1), c.get(2), c.get(3))
        else {
            continue;
        };
        let place = client(cl).1;
        let debug = !debug.is_empty();
        if let Some(old) = out.iter_mut().find(|o| o.name == *name && o.place == place) {
            // `extract` and `plow` are also names of debugging commands
            if old.debug && !debug {
                old.debug = false;
                old.short = usage.replace("\\\"", "\"");
            }
            continue;
        }
        out.push(Command {
            name: name.to_string(),
            place,
            short: usage.replace("\\\"", "\""),
            debug,
            ..Default::default()
        });
    }
    let folders = [("", ""), client("NM"), client("CMW")];
    for (sub, place) in folders {
        let Some(dir) = docs.map(|d| d.join("commands").join(sub)) else {
            break;
        };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = f.file_name().to_string_lossy().into_owned();
            // the file's name is the command's; the heading may hold two (gds, calma)
            let Some(name) = file.strip_suffix(".html").filter(|n| *n != "commands") else {
                continue;
            };
            let name = name.to_string();
            let Some((short, usage, summary)) = std::fs::read(f.path())
                .ok()
                .and_then(|b| parse_page(&String::from_utf8_lossy(&b)))
            else {
                continue;
            };
            let i = match out.iter().position(|o| o.name == name && o.place == place) {
                Some(i) => i,
                None => {
                    out.push(Command::default());
                    out.len() - 1
                }
            };
            out[i] = Command {
                name,
                place,
                short,
                usage,
                summary,
                page: Some(format!("commands/{sub}{file}")),
                debug: false,
            };
        }
    }
    out.sort_by(|a, b| (a.debug, &a.name, a.place).cmp(&(b.debug, &b.name, b.place)));
    out
}

/// The commands that match every word of `query`, best first: the name, then the one
/// sentence, then the rest of the page. An empty query gives all.
pub fn search(all: &[Command], query: &str) -> Vec<usize> {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hits: Vec<(u32, usize)> = Vec::new();
    for (i, c) in all.iter().enumerate() {
        let name = c.name.to_lowercase();
        let short = c.short.to_lowercase();
        let rest = format!("{}\n{}", c.usage, c.summary).to_lowercase();
        let score = |w: &&str| {
            Some(if name == *w {
                0
            } else if name.starts_with(w) {
                1
            } else if name.contains(w) {
                2
            } else if short.contains(w) {
                4
            } else if rest.contains(w) {
                12
            } else {
                return None;
            })
        };
        if let Some(s) = words.iter().map(score).sum::<Option<u32>>() {
            hits.push((s + if c.debug { 100 } else { 0 }, i));
        }
    }
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// What the Find Command window asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// put this on the console's command line
    Console(String),
    /// open this help file
    Doc(String),
}

/// The Find Command window.
#[derive(Default)]
pub struct Finder {
    /// shown
    pub open: bool,
    query: String,
    all: Vec<Command>,
    hits: Vec<usize>,
    /// index into `all`
    selected: Option<usize>,
    /// the Tcl commands there are now
    known: HashSet<String>,
    /// key (as shown) and command of each binding of the tool in use
    keys: Vec<(String, String)>,
    focus: bool,
    /// scroll the list to the selected row
    follow: bool,
}

impl Finder {
    /// Show the window; `bindings` is the tool's `::rmg::kb_list`.
    pub fn show(&mut self, magic: &Magic, bindings: &str) {
        self.open = true;
        self.focus = true;
        if self.all.is_empty() {
            self.all = catalog(docs_dir().as_deref());
        }
        self.known = magic
            .eval("concat [info commands] [info commands ::magic::*]")
            .map(|r| r.result.split_whitespace().map(String::from).collect())
            .unwrap_or_default();
        self.keys = keybind::parse_list(bindings, "")
            .into_iter()
            .map(|b| (keybind::pretty(&b.key), b.cmd))
            .collect();
        self.find();
    }

    /// Search for `q` (also the replay's `ui find`).
    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
        self.find();
    }

    fn find(&mut self) {
        self.hits = search(&self.all, &self.query);
        self.selected = self.hits.first().copied();
        self.follow = true;
    }

    /// The number of hits and the selected command (replay checks).
    pub fn state(&self) -> String {
        let name = self.selected.and_then(|i| self.all.get(i));
        format!(
            "{} {} {}",
            self.open,
            self.hits.len(),
            name.map_or("", |c| &c.name)
        )
    }

    /// The command as it can be typed now: some of Magic's scripts are only in its namespace.
    fn typed(&self, name: &str) -> Option<String> {
        let own = format!("magic::{name}");
        if self.known.contains(name) {
            Some(name.to_string())
        } else {
            self.known.contains(&format!("::{own}")).then_some(own)
        }
    }

    fn keys_for(&self, name: &str) -> Vec<String> {
        self.keys
            .iter()
            .filter(|(_, cmd)| {
                let first = cmd.split_whitespace().next().unwrap_or("");
                first.trim_start_matches("::").trim_start_matches("magic::") == name
            })
            .map(|(k, cmd)| format!("{k}  ({})", cmd.trim()))
            .collect()
    }

    /// Draw the window's contents.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Ask> {
        let mut ask = None;
        let (up, down, enter) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if up || down {
            let at = self
                .hits
                .iter()
                .position(|h| Some(*h) == self.selected)
                .unwrap_or(0);
            let to = if up { at.saturating_sub(1) } else { at + 1 };
            if let Some(h) = self.hits.get(to) {
                self.selected = Some(*h);
                self.follow = true;
            }
        }
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("What do you want to do? For example: wire, gds, rotate")
                    .desired_width(ui.available_width() - 110.0),
            );
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            if r.changed() {
                self.find();
            }
            if enter && r.lost_focus() {
                ask = self
                    .selected
                    .and_then(|i| self.all.get(i))
                    .and_then(|c| self.typed(&c.name))
                    .map(|t| Ask::Console(format!("{t} ")));
            }
            ui.weak(format!("{} commands", self.hits.len()));
        });
        ui.add_space(4.0);
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            let down = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(180.0, height), down, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("find-list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for &i in &self.hits {
                            let c = &self.all[i];
                            let on = self.selected == Some(i);
                            let mut t = egui::RichText::new(&c.name).monospace();
                            if c.debug || self.typed(&c.name).is_none() {
                                t = t.weak();
                            }
                            let r = ui.selectable_label(on, t);
                            if on && self.follow {
                                r.scroll_to_me(None);
                                self.follow = false;
                            }
                            if r.clicked() {
                                self.selected = Some(i);
                            }
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                let Some(c) = self.selected.and_then(|i| self.all.get(i)) else {
                    ui.weak("No command matches. Try one word, such as \"box\".");
                    return;
                };
                if let Some(a) = self.detail(ui, c) {
                    ask = Some(a);
                }
            });
        });
        ask
    }

    fn detail(&self, ui: &mut egui::Ui, c: &Command) -> Option<Ask> {
        let mut ask = None;
        ui.heading(&c.name);
        let typed = self.typed(&c.name);
        let here = typed.is_some();
        if !c.place.is_empty() {
            ui.weak(format!("Works in the {}.", c.place));
        } else if !here {
            ui.weak("Not a command you can type in rMagic; the page explains it.");
        } else if c.debug {
            ui.weak("For debugging Magic itself.");
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(here, egui::Button::new("Put in console"))
                .on_hover_text("Write the command on the console's command line, ready to finish")
                .clicked()
            {
                ask = typed.map(|t| Ask::Console(format!("{t} ")));
            }
            if let Some(p) = &c.page {
                if ui
                    .button("Open full page")
                    .on_hover_text("Magic's page for this command, in the web browser")
                    .clicked()
                {
                    ask = Some(Ask::Doc(p.clone()));
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("find-detail", &c.name, c.place))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(&c.short);
                let keys = self.keys_for(&c.name);
                for (title, t) in [
                    ("Keys", keys.join("\n")),
                    ("Usage", c.usage.clone()),
                    ("Summary", c.summary.clone()),
                ] {
                    if !t.is_empty() {
                        ui.add_space(8.0);
                        ui.strong(title);
                        ui.add(egui::Label::new(t).selectable(true).wrap());
                    }
                }
            });
        ask
    }
}

/// The user's folder for `name` (`~/.rmagic/NAME`).
pub(crate) fn user_path(name: &str) -> Option<PathBuf> {
    keybind::user_file().and_then(|f| f.parent().map(|d| d.join(name)))
}

/// The first start of rMagic for this user (and remember it).
pub fn first_start() -> bool {
    let Some(mark) = user_path("quickstart-shown") else {
        return false;
    };
    if mark.exists() {
        return false;
    }
    // shown again next time if this cannot be written
    if let Some(d) = mark.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&mark, "");
    true
}

/// Copy the practice cells that are not there yet to `~/.rmagic/practice`, so changes to
/// them stay out of the installed files. Returns the folder.
pub fn practice_dir() -> Result<PathBuf, String> {
    // magic/tutorial is in Magic's own cell path, so `load tut2a` finds the cells too
    let from = rmg_core::find_cad_root()
        .map(|r| r.join("magic").join("tutorial"))
        .filter(|d| d.is_dir())
        .ok_or("the practice cells (magic/tutorial) are not installed")?;
    let to = user_path("practice").ok_or("no home folder")?;
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    std::fs::create_dir_all(&to).map_err(err)?;
    for f in std::fs::read_dir(&from).map_err(err)?.flatten() {
        let new = to.join(f.file_name());
        if !new.exists() {
            // written, not copied: an installed file may be read-only
            std::fs::read(f.path())
                .and_then(|b| std::fs::write(&new, b))
                .map_err(err)?;
        }
    }
    Ok(to)
}

/// The Tcl that opens practice cell `name` from `dir`. A cell of that name without a file
/// and without changes (`load tut2a` where there is no such file makes one) gives way;
/// another cell of that name is an error, as Magic keeps one cell per name.
pub fn practice_tcl(dir: &Path, name: &str) -> String {
    let d = dir.to_string_lossy().replace('\\', "/");
    // the netlists of tutorial 7 are found through the search path, which cannot hold a
    // folder with a space in its name
    let path = if d.contains(char::is_whitespace) {
        String::new()
    } else {
        format!("if {{[lsearch [path search] {{{d}}}] < 0}} {{addpath {{{d}}}}}\n")
    };
    // `cellname list filepath` gives the folder, or only the file name of a new cell
    PRACTICE
        .replace("@path@", &path)
        .replace("@dir@", &format!("{{{d}}}"))
        .replace("@cell@", name)
}

const PRACTICE: &str = r#"@path@set rmg_own [file normalize @dir@]
set rmg_sys [file normalize [file join $CAD_ROOT magic tutorial]]
# unchanged cells that are in the way: the installed ones (`load tut2a` opens those), and an
# empty one without a file; repeated, as a cell in use can only go after its parents
for {set rmg_i 0} {$rmg_i < 5} {incr rmg_i} {
   foreach rmg_c [cellname list allcells] {
      if {[lsearch -exact [cellname list modified] $rmg_c] >= 0} {continue}
      set rmg_f [cellname list filepath $rmg_c]
      if {[file normalize $rmg_f] eq $rmg_sys
            || ($rmg_c eq {@cell@} && $rmg_f eq {@cell@.mag} && ![file exists $rmg_f])} {
         if {[cellname list window] eq $rmg_c} {load}
         cellname delete $rmg_c -noprompt
      }
   }
}
load [file join @dir@ @cell@]
if {[cellname list window] ne {@cell@}
      || [file normalize [cellname list filepath @cell@]] ne $rmg_own} {
   error "another cell named @cell@ is open: save it under a new name, or restart rMagic"
}"#;

/// What Quick Start asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// open a practice cell
    Practice,
    /// open tutorial 1
    Tutorial,
    /// open Find Command
    Find,
    /// close the window
    Close,
}

/// Keys of Magic 7 that the tutorials use, and the command that has another key (or none)
/// in Magic 8.
const TUTORIAL_KEYS: &[(&str, &str, &str)] = &[
    ("f", "select cell", "Select a cell"),
    ("C", "select clear", "Select nothing"),
    ("t", "move", "Move the selection"),
    ("T", "stretch", "Stretch the selection"),
    ("z", "findbox zoom", "Zoom to the box"),
    (",", "center", "Centre the window here"),
    ("y", "drc why", "Explain a design rule error"),
    ("q w e r", "Alt+arrows", "Move by one step"),
    ("Q W E R", "Alt+Shift+arrows", "Stretch by one step"),
    ("^R", "iroute route -dBox", "Route from here to the box"),
    ("^N", "iroute route -dSelection", "Route to the selection"),
    ("?", "help", "List the commands"),
];

/// Quick Start: one page on rMagic's own window (the tutorials describe Magic 7's).
/// `key` gives the keys that run a command, as the user has them.
pub fn quick_start(ui: &mut egui::Ui, key: &dyn Fn(&str) -> String) -> Option<Start> {
    let mut out = None;
    ui.set_max_width(560.0);
    ui.heading("Draw your first shape");
    ui.add_space(4.0);
    for (n, t) in [
        "Point in the layout area and click the left button: the box's lower left corner moves there.",
        "Click the right button higher and to the right: the box's upper right corner moves there.",
        "Middle-click a layer in the list, such as metal1: it fills the box. (Without a middle button: point at the layer and press p.)",
        "Shift and middle-click the layer: it is erased from the box.",
    ]
    .iter()
    .enumerate()
    {
        ui.horizontal_top(|ui| {
            ui.strong(format!("{}.", n + 1));
            ui.add(egui::Label::new(*t).wrap());
        });
    }
    ui.add_space(10.0);
    ui.heading("Keys to know");
    ui.weak("They work while the pointer is over the layout.");
    ui.add_space(4.0);
    egui::Grid::new("quickstart-keys")
        .num_columns(4)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for row in [
                [
                    ("undo", "Undo"),
                    ("select", "Select what is under the pointer"),
                ],
                [
                    ("redo", "Redo"),
                    ("select visible", "Select everything in the box"),
                ],
                [
                    ("view", "See the whole cell"),
                    ("move", "Move the selection to the pointer"),
                ],
                [
                    ("zoom .5", "Zoom in"),
                    ("copy", "Copy the selection to the pointer"),
                ],
                [("zoom 2", "Zoom out"), ("delete", "Delete the selection")],
                [
                    ("grid", "Grid on or off"),
                    ("drc why", "Explain a design rule error"),
                ],
            ] {
                for (cmd, what) in row {
                    let k = key(cmd);
                    ui.monospace(if k.is_empty() { "–" } else { &k });
                    ui.label(what);
                }
                ui.end_row();
            }
        });
    ui.add_space(10.0);
    ui.add(
        egui::Label::new(
            "White dots mark design rule errors. Save with File > Save. The menus show the key \
             of each option.",
        )
        .wrap(),
    );
    ui.add_space(10.0);
    ui.heading("Go on");
    ui.add(
        egui::Label::new(
            "The tutorials (Help > Tutorials) teach Magic step by step. They were written for \
             Magic 7: its windows look different, the commands are the same. Instead of \
             starting Magic with a cell, use Help > Open Practice Cell.",
        )
        .wrap(),
    );
    ui.collapsing("Keys in the tutorials that are others here", |ui| {
        ui.weak("Magic 8 changed them; q, w, e, r and W do something else now.");
        egui::Grid::new("quickstart-tutorial-keys")
            .num_columns(4)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                for row in TUTORIAL_KEYS.chunks(2) {
                    for (old, cmd, what) in row {
                        let k = key(cmd);
                        let new = if k.is_empty() { cmd } else { k.as_str() };
                        ui.monospace(format!("{old} → {new}"));
                        ui.label(*what);
                    }
                    ui.end_row();
                }
            });
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (t, a) in [
            ("Tutorial 1", Start::Tutorial),
            ("Practice with tut2a", Start::Practice),
            ("Find a command", Start::Find),
            ("Close", Start::Close),
        ] {
            if ui.button(t).clicked() {
                out = Some(a);
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/magic/docs")
    }

    #[test]
    fn html_becomes_text() {
        assert_eq!(
            text("<B>box</B> [<I>dir</I>]\n  <BR><BR> a &lt;b&gt;<DL><DT>x <DD> y\n z</DL>"),
            "box [dir]\na <b>\n• x\n     y z"
        );
    }

    #[test]
    fn catalog_has_every_command_and_page() {
        let all = catalog(Some(&docs()));
        let get = |n: &str, p: &str| {
            all.iter()
                .find(|c| c.name == n && c.place == p)
                .unwrap_or_else(|| panic!("no {n}"))
        };
        for l in rmg_mcp::tools::COMMANDS.lines().skip(1) {
            let c: Vec<&str> = l.split('\t').collect();
            get(c[1], client(c[0]).1);
        }
        let wire = get("wire", "");
        assert_eq!(wire.short, "Generate wires from the command line.");
        assert!(wire.usage.contains("horizontal"), "{}", wire.usage);
        assert_eq!(wire.page.as_deref(), Some("commands/wire.html"));
        assert!(!get("extract", "").debug);
        assert!(get("showmem", "").debug);
        for c in all.iter().filter(|c| c.page.is_some()) {
            assert!(!c.name.is_empty() && !c.short.is_empty(), "{c:?}");
            assert!(docs().join(c.page.as_deref().unwrap_or("")).is_file());
        }
        // without the pages, Magic's own table is still there
        assert!(catalog(None).iter().any(|c| c.name == "wire"));
    }

    #[test]
    fn search_ranks_names_first() {
        let all = catalog(Some(&docs()));
        let names = |q: &str| -> Vec<&str> {
            search(&all, q)
                .into_iter()
                .map(|i| all[i].name.as_str())
                .collect()
        };
        assert_eq!(names("wire")[0], "wire");
        assert_eq!(names("GDS")[0], "gds");
        assert!(
            names("rotate").contains(&"clockwise"),
            "{:?}",
            names("rotate")
        );
        assert!(names("design rule").contains(&"drc"));
        assert_eq!(names("").len(), all.len());
        assert!(names("zzzz").is_empty());
    }

    #[test]
    fn menu_documents_and_cells_exist() {
        for m in crate::menus::load() {
            for e in m.entries {
                let crate::menus::Entry::Command { action, .. } = e else {
                    continue;
                };
                if let Some(f) = action.strip_prefix("doc:") {
                    assert!(docs().join(f).is_file(), "{f}");
                }
                if let Some(c) = action.strip_prefix("cell:") {
                    let f = docs().join(format!("../tutorial/{c}.mag"));
                    let t = std::fs::read_to_string(&f).unwrap_or_default();
                    assert!(t.starts_with("magic\ntech scmos"), "{}", f.display());
                }
            }
        }
    }
}
