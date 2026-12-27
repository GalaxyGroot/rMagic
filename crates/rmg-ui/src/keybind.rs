// SPDX-License-Identifier: MIT
//! Options ▸ Key Bindings: view and change Magic's key and mouse bindings.
//!
//! In Magic a binding is a macro, and each tool (box, wiring, nettool, pick: tools.tcl)
//! has its own set. The window has two lists. "Menu options" shows every menu option with
//! its keys, and adds, removes and resets them in all tools at once; a binding runs an
//! option through `::rmg::menu {File > Open...}`, or is Magic's own macro for the same
//! command (u: Edit > Undo). "All bindings" lists one tool's macros and edits them. Both
//! take a key by pressing it (its name from Magic's `MacroName`).
//!
//! rMagic's own keys for menu options are in `keybindings_default.tcl`. The user's changes
//! are a Tcl file, `~/.rmagic/keybindings.tcl`, loaded over the defaults at start-up
//! ([`load_user`]). The window writes its changes there (keeping the user's other lines),
//! and opens, checks and reloads it (the design of Rxcircuit's key bindings).

use eframe::egui;
use rmg_core::Magic;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::menus::{self, Entry, Menu};

/// rMagic's keys for menu options (`::rmg::kb_menu_key KEY PATH` lines).
const DEFAULTS: &str = include_str!("keybindings_default.tcl");

/// One binding: key name, command, interactive (an `imacro`: fills the command line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Magic's key name (`XK_a`, `Control_XK_s`, `Shift_Button1`, ...)
    pub key: String,
    /// the Tcl command ("#" = removed)
    pub cmd: String,
    /// interactive macro
    pub interactive: bool,
    /// differs from Magic's start-up binding
    pub changed: bool,
}

/// Parse `::rmg::kb_list` (key, command, interactive per line, tab-separated), marking
/// the bindings that differ from `defaults` (the same format).
pub fn parse_list(s: &str, defaults: &str) -> Vec<Binding> {
    let rows = |s: &str| -> Vec<(String, String, bool)> {
        s.lines()
            .filter(|l| !l.is_empty())
            .map(|l| {
                let mut c = l.splitn(3, '\t');
                let k = c.next().unwrap_or("").to_string();
                let v = c.next().unwrap_or("").to_string();
                let i = c.next().unwrap_or("0") == "1";
                (k, v, i)
            })
            .collect()
    };
    let def = rows(defaults);
    let mut out: Vec<Binding> = rows(s)
        .into_iter()
        .filter(|(k, v, _)| v != "#" || def.iter().any(|(dk, ..)| dk == k))
        .map(|(key, cmd, interactive)| {
            let changed = !def
                .iter()
                .any(|(dk, dv, di)| *dk == key && *dv == cmd && *di == interactive);
            Binding {
                key,
                cmd,
                interactive,
                changed,
            }
        })
        .collect();
    out.sort_by_key(|b| key_order(&b.key));
    out
}

/// Sort keys: plain characters first, then named keys, then mouse buttons, each by name
/// without modifiers.
fn key_order(k: &str) -> (u8, String, String) {
    let base = k
        .trim_start_matches("Meta_")
        .trim_start_matches("Control_")
        .trim_start_matches("Capslock_")
        .trim_start_matches("Shift_")
        .trim_start_matches("XK_")
        .to_string();
    let class = if base.starts_with("Button") {
        2
    } else if base.chars().count() == 1 || k.starts_with('^') {
        0
    } else {
        1
    };
    (class, base.to_lowercase(), k.to_string())
}

/// A key name as menus show it: `^O` is Ctrl+O, `Meta_Shift_XK_L` Alt+Shift+L.
pub fn pretty(key: &str) -> String {
    let mut out = String::new();
    let mut k = key;
    if k == "^[" {
        return "Esc".into();
    }
    if let Some(c) = k.strip_prefix('^').filter(|c| !c.is_empty()) {
        return format!("Ctrl+{c}");
    }
    loop {
        let (name, rest) = if let Some(r) = k.strip_prefix("Meta_") {
            ("Alt+", r)
        } else if let Some(r) = k.strip_prefix("Control_") {
            ("Ctrl+", r)
        } else if let Some(r) = k.strip_prefix("Capslock_") {
            ("Caps+", r)
        } else if let Some(r) = k.strip_prefix("Shift_") {
            ("Shift+", r)
        } else {
            break;
        };
        out.push_str(name);
        k = rest;
    }
    let k = k.trim_start_matches("XK_").trim_start_matches("Pointer_");
    out.push_str(match k {
        "comma" => ",",
        "period" => ".",
        "question" => "?",
        "exclam" => "!",
        "less" => "<",
        "greater" => ">",
        "slash" => "/",
        "backslash" => "\\",
        "colon" => ":",
        "semicolon" => ";",
        "plus" => "+",
        "minus" => "-",
        "equal" => "=",
        "space" => "Space",
        // Alt+A as Ctrl+O; without a modifier a and A are different keys
        c if c.len() == 1 && !out.is_empty() => return out + &c.to_uppercase(),
        other => other,
    });
    out
}

/// A command without what does not change its meaning (`magic::zoom 0.5` is `zoom .5`).
fn normal(cmd: &str) -> String {
    cmd.replace("magic::", "")
        .split_whitespace()
        .map(|w| {
            w.strip_prefix("0.")
                .map_or(w.to_string(), |d| format!(".{d}"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Tcl command that runs a menu option.
pub fn menu_command(path: &str) -> String {
    format!("::rmg::menu {{{path}}}")
}

/// Magic's macro for an option whose own command is written differently or is native.
fn magic_macro(path: &str) -> Option<&'static str> {
    Some(match path {
        "Cell > Down hierarchy" => "pushstack [cellname list self]",
        "Window > New" => "openwindow",
        "Window > Close" => "closewindow",
        "Drc > DRC Find next error" => "drc find; findbox zoom; zoom 16",
        _ => return None,
    })
}

/// A menu option and the commands (normalised) that do the same.
#[derive(Clone, Debug)]
pub struct MenuOption {
    /// "File > Open..."
    pub path: String,
    cmds: Vec<String>,
}

/// Every option of the menus.
pub fn options(menus: &[Menu]) -> Vec<MenuOption> {
    let mut out: Vec<MenuOption> = Vec::new();
    for m in menus {
        for e in &m.entries {
            let (label, tcl) = match e {
                Entry::Command { label, tcl, action } if action.is_empty() => (label, tcl.as_str()),
                Entry::Command { label, .. } | Entry::Check { label, .. } => (label, ""),
                Entry::Separator => continue,
            };
            let path = menus::path(&m.title, label);
            if out.iter().any(|o| o.path == path) {
                continue; // a PDK may repeat a label
            }
            let mut cmds = vec![normal(&menu_command(&path))];
            if !tcl.trim().is_empty() {
                cmds.push(normal(tcl));
            }
            cmds.extend(magic_macro(&path).map(normal));
            out.push(MenuOption { path, cmds });
        }
    }
    out
}

/// The keys in `list` that run the option: rMagic's first, then Magic's macros.
pub fn keys_of(o: &MenuOption, list: &[Binding]) -> Vec<String> {
    let mut out = Vec::new();
    for c in &o.cmds {
        for b in list {
            if !b.interactive && normal(&b.cmd) == *c && !out.contains(&b.key) {
                out.push(b.key.clone());
            }
        }
    }
    out
}

/// The text beside each menu option, by its path: up to two keys of a tool's bindings
/// (`::rmg::kb_list`), without the number pad's, which are not told from the digits.
pub fn menu_texts(menus: &[Menu], kb_list: &str) -> HashMap<String, String> {
    let list = parse_list(kb_list, "");
    options(menus)
        .iter()
        .filter_map(|o| {
            let keys: Vec<String> = keys_of(o, &list)
                .iter()
                .filter(|k| !k.contains("KP_"))
                .take(2)
                .map(|k| pretty(k))
                .collect();
            (!keys.is_empty()).then(|| (o.path.clone(), keys.join(", ")))
        })
        .collect()
}

/// The options that `::rmg::menu` keys run, by Magic's key name.
pub fn menu_keys(kb_list: &str) -> HashMap<String, String> {
    parse_list(kb_list, "")
        .into_iter()
        .filter_map(|b| {
            let path = b.cmd.strip_prefix("::rmg::menu {")?.strip_suffix('}')?;
            Some((b.key, path.to_string()))
        })
        .collect()
}

/// The user's bindings file, `~/.rmagic/keybindings.tcl`.
pub fn user_file() -> Option<PathBuf> {
    // Windows sets USERPROFILE, and HOME only in some shells
    ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|v| std::env::var_os(v).filter(|h| !h.is_empty()))
        .map(|h| PathBuf::from(h).join(".rmagic").join("keybindings.tcl"))
}

/// At start-up (after Magic's own bindings): add rMagic's keys for menu options, remember
/// all as the defaults, then apply the user's file. Returns messages for the console.
pub fn load_user(magic: &Magic) -> Option<String> {
    let mut out = Vec::new();
    if let Err(e) = tcl(magic, DEFAULTS).and_then(|_| tcl(magic, "::rmg::kb_defaults")) {
        out.push(format!("default keys: {e}"));
    }
    let _ = magic.eval("::rmg::kb_snapshot");
    if let Some(path) = user_file().filter(|p| p.is_file()) {
        for e in run_file(magic, &path) {
            out.push(format!("{}: {e}", path.display()));
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// Run the bindings file over the bindings in effect; its errors.
fn run_file(magic: &Magic, path: &Path) -> Vec<String> {
    let script = format!("::rmg::kb_load {}", quote(&path.to_string_lossy()));
    match tcl(magic, &script) {
        Ok(r) => r.lines().map(String::from).collect(),
        Err(e) => vec![e],
    }
}

/// The lines the window writes are between these.
const BEGIN: &str = "# >>> written by Options > Key Bindings: change these lines there >>>";
const END: &str = "# <<< end of the lines written by Options > Key Bindings <<<";

/// The start of a new file: how to write bindings, and the menu options.
fn header(options: &[MenuOption]) -> String {
    let mut s = String::from(
        "# rMagic key bindings: your changes to the default keys.\n\
         #\n\
         # rMagic runs this Tcl file when it starts. Options > Key Bindings writes its changes\n\
         # here; lines you add yourself stay. After editing, press Check or Reload there.\n\
         #\n\
         #   ::rmg::kb_set TOOL KEY COMMAND\n\
         #\n\
         # TOOL: all, box, wiring, nettool or pick. An empty COMMAND, {}, removes the key.\n\
         # KEY: a, A, ^O (Control), XK_F5, Meta_XK_a (Alt), Control_Shift_XK_G, Shift_Button1.\n\
         # COMMAND: a Magic or Tcl command, or a menu option. For example:\n\
         #\n\
         #   ::rmg::kb_set all ^B {::rmg::menu {File > Read GDS}}\n\
         #   ::rmg::kb_set box j {box size 9 9}\n\
         #   ::rmg::kb_set all XK_F1 {}\n\
         #\n\
         # Menu options:\n",
    );
    for o in options {
        s.push_str(&format!("#   {}\n", o.path));
    }
    s
}

/// The file with `changes` (`::rmg::kb_changes`) in the window's part. The user's lines
/// stay, except `kb_set` lines outside that part, whose effect `changes` holds.
pub fn rewrite(old: &str, changes: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut inside = false;
    for l in old.lines() {
        match l.trim_end() {
            BEGIN => inside = true,
            END if inside => inside = false,
            // a command over several lines stays, and the window's part comes after it
            t if !inside && !(t.starts_with("::rmg::kb_set ") && balanced(t)) => lines.push(l),
            _ => {}
        }
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut s = lines.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    if !changes.trim().is_empty() {
        s.push_str(&format!("\n{BEGIN}\n{}\n{END}\n", changes.trim_end()));
    }
    s
}

fn balanced(l: &str) -> bool {
    l.matches('{').count() == l.matches('}').count() && !l.ends_with('\\')
}

/// Write through a new file, so an error leaves the old one whole.
fn write_file(path: &Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(err)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            err(e)
        })
}

/// Make a loaded file the user's file.
fn keep_file(from: &Path) -> Result<(), String> {
    let to = user_file().ok_or("no home folder")?;
    let text = std::fs::read_to_string(from).map_err(|e| format!("{}: {e}", from.display()))?;
    match std::fs::read_to_string(&to) {
        Ok(old) if old == text => return Ok(()), // the same file, or loaded again
        Ok(old) => write_file(&to.with_file_name("keybindings-old.tcl"), &old)?,
        Err(_) => {}
    }
    write_file(&to, &text)
}

/// Open a file or folder with the system's program for it.
fn open_with_system(path: &Path) -> Result<(), String> {
    let folder = path.is_dir();
    let mut c = std::process::Command::new(match (cfg!(windows), cfg!(target_os = "macos")) {
        (true, _) if folder => "explorer.exe",
        // not the program for .tcl files, which may run them
        (true, _) => "notepad.exe",
        (_, true) => "open",
        _ => "xdg-open",
    });
    if cfg!(target_os = "macos") && !folder {
        c.arg("-t"); // the text editor
    }
    c.arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open {}: {e}", path.display()))
}

/// What the window asks the app to run (the Run buttons).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// a menu option, by its path
    Menu(String),
    /// a Tcl command
    Tcl(String),
    /// a file dialog: load a bindings file
    Load,
    /// a file dialog: save every key to a file
    Save,
}

/// A key captured for a menu option that already does something else.
#[derive(Clone, Debug)]
struct Pending {
    path: String,
    key: String,
    /// what it runs now
    now: String,
}

/// The Key Bindings window.
#[derive(Default)]
pub struct KeyBindings {
    /// window open
    pub open: bool,
    tools: Vec<String>,
    tool: String,
    list: Vec<Binding>,
    filter: String,
    key: String,
    cmd: String,
    interactive: bool,
    /// waiting for a key or mouse button to name
    capturing: bool,
    message: String,
    /// the list shown: one tool's bindings, or (at first) the menu options
    all_bindings: bool,
    options: Vec<MenuOption>,
    /// every tool's bindings
    lists: Vec<(String, Vec<Binding>)>,
    /// the option the captured key is for (else the edit form's)
    target: Option<String>,
    pending: Option<Pending>,
    /// errors of the last Check or Reload
    errors: Vec<String>,
}

fn tcl(magic: &Magic, s: &str) -> Result<String, String> {
    match magic.eval(s) {
        Ok(r) if r.ok() => Ok(r.result),
        Ok(r) => Err(r.result),
        Err(e) => Err(e.to_string()),
    }
}

/// Quote a Tcl word.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '\\' | '$' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

impl KeyBindings {
    /// The message line (the last change, or an error).
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Open the window on the current tool.
    pub fn open(&mut self, magic: &Magic, menus: &[Menu]) {
        self.open = true;
        self.read_tools(magic);
        let cur =
            tcl(magic, "if {[info exists ::Opts(tool)]} {set ::Opts(tool)}").unwrap_or_default();
        self.tool = if self.tools.contains(&cur) {
            cur
        } else {
            self.tools.first().cloned().unwrap_or_default()
        };
        self.options = options(menus);
        self.errors.clear();
        self.refresh(magic);
    }

    fn read_tools(&mut self, magic: &Magic) {
        self.tools = tcl(magic, "::rmg::kb_tools")
            .unwrap_or_default()
            .split_whitespace()
            .map(String::from)
            .collect();
    }

    fn refresh(&mut self, magic: &Magic) {
        self.lists = self
            .tools
            .iter()
            .map(|t| {
                let list = tcl(magic, &format!("::rmg::kb_list {t}")).unwrap_or_default();
                let def = tcl(
                    magic,
                    &format!(
                        "if {{[info exists ::rmg::kb_default({t})]}} {{set ::rmg::kb_default({t})}}"
                    ),
                )
                .unwrap_or_default();
                (t.clone(), parse_list(&list, &def))
            })
            .collect();
        self.list = self
            .lists
            .iter()
            .find(|(t, _)| *t == self.tool)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
    }

    /// Save the differences from the defaults to the user's file.
    fn save(&self, magic: &Magic) -> Result<(), String> {
        let Some(path) = user_file() else {
            return Err("no home folder: not saved".into());
        };
        let changes = tcl(magic, "::rmg::kb_changes")?;
        let old = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => header(&self.options),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        write_file(&path, &rewrite(&old, &changes))
    }

    /// Bindings that name a menu option that does not exist.
    fn unknown_options(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in self.lists.iter().flat_map(|(_, l)| l) {
            let Some(p) = b.cmd.strip_prefix("::rmg::menu ") else {
                continue;
            };
            let p = p.trim().trim_start_matches('{').trim_end_matches('}');
            let m = format!("{}: there is no menu option \"{p}\"", pretty(&b.key));
            if !self.options.iter().any(|o| o.path == p) && !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// Reload: the defaults, then the file. Check: the same, then back to the bindings
    /// that were in effect.
    pub fn run_user_file(&mut self, magic: &Magic, check: bool) {
        self.pending = None;
        let Some(path) = user_file() else {
            self.message = "no home folder".into();
            return;
        };
        let before = tcl(magic, "::rmg::kb_changes").unwrap_or_default();
        self.errors = match tcl(magic, "::rmg::kb_reset") {
            Ok(_) if path.is_file() => run_file(magic, &path),
            Ok(_) => Vec::new(),
            Err(e) => vec![e],
        };
        self.refresh(magic);
        self.errors.extend(self.unknown_options());
        if check {
            if let Err(e) = tcl(magic, &format!("::rmg::kb_reset\n{before}")) {
                self.errors.push(e);
            }
            self.refresh(magic);
        }
        let n = self.errors.len();
        let s = if n == 1 { "" } else { "s" };
        self.message = match (path.is_file(), check, n) {
            (false, ..) => "there is no file yet: the default keys are in effect".into(),
            (_, true, 0) => "checked: no problems (press Reload to use the file)".into(),
            (_, false, 0) => "reloaded: the file's keys are in effect".into(),
            (_, true, _) => format!("checked: {n} problem{s}"),
            (_, false, _) => format!("reloaded with {n} problem{s}; the rest is in effect"),
        };
    }

    /// The `keybindings` command loaded a file or reset the keys (from the console, a
    /// script or the Load dialog): keep that for the next start. A loaded file is copied
    /// whole, as its commands may use its other Tcl; the file it replaces is kept as
    /// `keybindings-old.tcl`.
    pub fn changed_by_command(&mut self, magic: &Magic, menus: &[Menu]) {
        if self.tools.is_empty() {
            self.read_tools(magic);
        }
        self.options = options(menus);
        self.pending = None;
        self.refresh(magic);
        let r = tcl(
            magic,
            "if {[info exists ::rmg::kb_loaded]} { \
               lassign $::rmg::kb_loaded rmg_p rmg_e; unset ::rmg::kb_loaded; \
               return -level 0 $rmg_p\\n$rmg_e }",
        )
        .unwrap_or_default();
        let mut lines = r.lines();
        let Some(from) = lines.next().filter(|p| !p.is_empty()) else {
            self.errors.clear();
            self.message = match self.save(magic) {
                Ok(()) => "all keys are the defaults again".into(),
                Err(e) => e,
            };
            return;
        };
        self.errors = lines.map(String::from).collect();
        self.errors.extend(self.unknown_options());
        self.message = match keep_file(Path::new(from)) {
            Ok(()) if self.errors.is_empty() => format!("loaded {from}"),
            Ok(()) => format!("loaded {from}, except for these problems"),
            Err(e) => format!("loaded, but not kept for the next start: {e}"),
        };
    }

    /// Open the file in a text editor, making it first.
    fn open_file(&mut self) {
        let Some(path) = user_file() else {
            self.message = "no home folder".into();
            return;
        };
        let made = if path.is_file() {
            Ok(())
        } else {
            write_file(&path, &header(&self.options))
        };
        self.message = match made.and_then(|()| open_with_system(&path)) {
            Ok(()) => "after editing and saving the file, press Check or Reload".into(),
            Err(e) => e,
        };
    }

    /// Give `key` to a menu option, in every tool.
    pub fn bind_option(&mut self, magic: &Magic, path: &str, key: &str) {
        let script = format!(
            "::rmg::kb_set all {} {}",
            quote(key),
            quote(&menu_command(path))
        );
        self.apply(magic, &script, &format!("{}: {path}", pretty(key)));
    }

    /// Take `key` from a menu option, in the tools where it runs it.
    pub fn unbind_option(&mut self, magic: &Magic, path: &str, key: &str) {
        let script = self.option_script(path, |o, t, l| {
            keys_of(o, l)
                .iter()
                .filter(|k| *k == key)
                .map(|k| format!("::rmg::kb_set {t} {} {{}}\n", quote(k)))
                .collect()
        });
        self.apply(magic, &script, &format!("{} removed: {path}", pretty(key)));
    }

    /// The option's keys as at start-up.
    pub fn reset_option(&mut self, magic: &Magic, path: &str) {
        let defaults: Vec<(String, Vec<Binding>)> = self
            .tools
            .iter()
            .map(|t| {
                let d = tcl(magic, &format!("set ::rmg::kb_default({t})")).unwrap_or_default();
                (t.clone(), parse_list(&d, &d))
            })
            .collect();
        let script = self.option_script(path, |o, t, l| {
            let mut keys = keys_of(o, l);
            for k in defaults
                .iter()
                .filter(|(dt, _)| dt == t)
                .flat_map(|(_, d)| keys_of(o, d))
            {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
            keys.iter()
                .map(|k| format!("::rmg::kb_restore {t} {}\n", quote(k)))
                .collect()
        });
        self.apply(magic, &script, &format!("{path}: the default keys"));
    }

    fn option_script(
        &self,
        path: &str,
        f: impl Fn(&MenuOption, &str, &[Binding]) -> String,
    ) -> String {
        let Some(o) = self.options.iter().find(|o| o.path == path) else {
            return String::new();
        };
        self.lists.iter().map(|(t, l)| f(o, t, l)).collect()
    }

    fn apply(&mut self, magic: &Magic, script: &str, done: &str) {
        self.message = match tcl(magic, script).and_then(|_| self.save(magic)) {
            Ok(()) => done.to_string(),
            Err(e) => e,
        };
        self.refresh(magic);
    }

    /// The Set button: bind the key field to the command field in the selected tool, and
    /// save.
    fn set(&mut self, magic: &Magic) {
        let script = format!(
            "::rmg::kb_set {} {} {} {}",
            quote(&self.tool),
            quote(self.key.trim()),
            quote(self.cmd.trim()),
            u8::from(self.interactive)
        );
        let done = format!(
            "{} in the {} tool: {}",
            self.key.trim(),
            self.tool,
            self.cmd.trim()
        );
        self.apply(magic, &script, &done);
    }

    /// GUI replay (H5): what the "Press key…" button does.
    pub fn start_capture(&mut self) {
        self.all_bindings = true;
        self.target = None;
        self.capturing = true;
    }

    /// GUI replay (H5): type `cmd` in the Command field and press Set.
    pub fn replay_set(&mut self, magic: &Magic, cmd: &str) {
        self.cmd = cmd.to_string();
        self.interactive = false;
        self.set(magic);
    }

    /// The Key field (a captured key's name).
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Name a captured key or button (Magic's name for its code).
    fn capture(&mut self, magic: &Magic, code: i32) {
        let name = magic
            .run(move || rmg_sys::driver::macro_name(code))
            .unwrap_or_default();
        self.capturing = false;
        if name.is_empty() {
            self.message = "Magic has no name for that key".into();
        } else if let Some(path) = self.target.take() {
            // what the key does now, in any tool
            let now = self.lists.iter().find_map(|(_, l)| {
                l.iter()
                    .find(|b| b.key == name && b.cmd != "#")
                    .map(|b| b.cmd.clone())
            });
            match now {
                Some(now) => {
                    self.pending = Some(Pending {
                        path,
                        key: name,
                        now,
                    })
                }
                None => self.bind_option(magic, &path, &name),
            }
        } else {
            if let Some(b) = self.list.iter().find(|b| b.key == name) {
                self.cmd = if b.cmd == "#" {
                    String::new()
                } else {
                    b.cmd.clone()
                };
                self.interactive = b.interactive;
                self.message = format!("{name} is bound to: {}", b.cmd);
            } else {
                self.message = format!("{name} is not bound in the {} tool", self.tool);
            }
            self.key = name;
        }
    }

    /// Draw the window's contents; what a Run button asks for.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Run> {
        if self.capturing {
            let ev = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if *key != egui::Key::Escape => crate::input::key(*key, *modifiers),
                    egui::Event::PointerButton {
                        button,
                        pressed: true,
                        modifiers,
                        ..
                    } => crate::input::button(*button, *modifiers),
                    // a plain character: its case is in the text
                    egui::Event::Text(t) if !(i.modifiers.ctrl || i.modifiers.alt) => {
                        t.chars().next().and_then(crate::input::text_char)
                    }
                    e => crate::input::clipboard(e, i.modifiers),
                })
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.capturing = false;
                self.message.clear();
            } else if let Some(code) = ev {
                self.capture(magic, code);
            }
        }
        let file = self.file_ui(ui, magic);
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.all_bindings, false, "Menu options");
            ui.selectable_value(&mut self.all_bindings, true, "All bindings");
            ui.separator();
            ui.label("Find:");
            ui.add_enabled(
                !self.capturing,
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("option, command or key")
                    .desired_width(180.0),
            );
            if ui
                .button("Reset all")
                .on_hover_text("the default keys, in every tool")
                .clicked()
            {
                self.pending = None;
                self.apply(magic, "::rmg::kb_reset", "all keys are the defaults again");
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.separator();
        let run = if self.all_bindings {
            self.bindings_ui(ui, magic)
        } else {
            self.options_ui(ui, magic)
        };
        file.or(run)
    }

    /// The user's file: its path, its buttons, and the last problems.
    fn file_ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Run> {
        let mut run = None;
        let Some(path) = user_file() else {
            ui.label("No home folder: changes last until rMagic closes.");
            return None;
        };
        ui.horizontal(|ui| {
            ui.label("Your keys:");
            ui.monospace(path.display().to_string());
        });
        ui.horizontal(|ui| {
            if ui.button("Open file").clicked() {
                self.open_file();
            }
            if ui.button("Open folder").clicked() {
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                    if let Err(e) = open_with_system(d) {
                        self.message = e;
                    }
                }
            }
            if ui
                .button("Check")
                .on_hover_text("run the file and list its problems, without keeping its keys")
                .clicked()
            {
                self.run_user_file(magic, true);
            }
            if ui
                .button("Reload")
                .on_hover_text("the default keys, then the file")
                .clicked()
            {
                self.run_user_file(magic, false);
            }
            ui.separator();
            if ui
                .button("Load file…")
                .on_hover_text("use the keys in another file, now and after a restart")
                .clicked()
            {
                run = Some(Run::Load);
            }
            if ui
                .button("Save as…")
                .on_hover_text("write every key to a file, to change and load")
                .clicked()
            {
                run = Some(Run::Save);
            }
        });
        for e in self.errors.iter().take(8) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if self.errors.len() > 8 {
            ui.label(format!("and {} more", self.errors.len() - 8));
        }
        run
    }

    /// The capture prompt and the question about a key that is taken.
    fn question_ui(&mut self, ui: &mut egui::Ui, magic: &Magic) {
        if let Some(t) = self.target.clone().filter(|_| self.capturing) {
            ui.horizontal(|ui| {
                ui.strong(format!("Press the key for {t}"));
                ui.label("(Esc: cancel)");
            });
            ui.separator();
        }
        let Some(p) = self.pending.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{} already runs: {}", pretty(&p.key), p.now),
            );
            if ui
                .button("Replace")
                .on_hover_text(format!("{} runs {} instead", pretty(&p.key), p.path))
                .clicked()
            {
                self.pending = None;
                self.bind_option(magic, &p.path, &p.key);
            }
            if ui.button("Cancel").clicked() {
                self.pending = None;
            }
        });
        ui.separator();
    }

    /// Every menu option with its keys.
    fn options_ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Run> {
        enum Act {
            Add(String),
            Remove(String, String),
            Reset(String),
            Run(String),
        }
        self.question_ui(ui, magic);
        let f = self.filter.trim().to_lowercase();
        let mut act = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut title = "";
                for o in &self.options {
                    if f.is_empty() && o.path.matches(" > ").count() > 1 {
                        continue; // tutorials and practice cells: only when searched for
                    }
                    // the option's keys, whether each is a change, and its tools
                    let mut keys: Vec<(String, bool, Vec<&str>)> = Vec::new();
                    for (t, l) in &self.lists {
                        for k in keys_of(o, l) {
                            let changed = l.iter().any(|b| b.key == k && b.changed);
                            match keys.iter_mut().find(|(x, ..)| *x == k) {
                                Some((_, c, ts)) => {
                                    *c |= changed;
                                    ts.push(t);
                                }
                                None => keys.push((k, changed, vec![t])),
                            }
                        }
                    }
                    if !f.is_empty()
                        && !o.path.to_lowercase().contains(&f)
                        && !keys.iter().any(|(k, ..)| pretty(k).to_lowercase() == f)
                    {
                        continue;
                    }
                    let (menu, label) = o.path.split_once(" > ").unwrap_or(("", &o.path));
                    if menu != title {
                        title = menu;
                        ui.add_space(6.0);
                        ui.strong(menu);
                    }
                    ui.horizontal(|ui| {
                        let left =
                            |w: f32, ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(w, 20.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(w);
                                        add(ui);
                                    },
                                );
                            };
                        left(190.0, ui, &mut |ui| {
                            ui.add(egui::Label::new(label).truncate());
                        });
                        left(250.0, ui, &mut |ui| {
                            for (k, changed, tools) in &keys {
                                let mut t =
                                    egui::RichText::new(format!("{} ×", pretty(k))).monospace();
                                if *changed {
                                    t = t.color(ui.visuals().warn_fg_color);
                                }
                                let whose = if *changed {
                                    "your key"
                                } else {
                                    "a default key"
                                };
                                let tip = if tools.len() == self.lists.len() {
                                    format!("{whose}; click to remove it")
                                } else {
                                    format!(
                                        "{whose}, in the tools: {}; click to remove it",
                                        tools.join(", ")
                                    )
                                };
                                if ui.small_button(t).on_hover_text(tip).clicked() {
                                    act = Some(Act::Remove(o.path.clone(), k.clone()));
                                }
                            }
                            if keys.is_empty() {
                                ui.weak("no key");
                            }
                        });
                        if ui.small_button("Add key…").clicked() {
                            act = Some(Act::Add(o.path.clone()));
                        }
                        if ui
                            .small_button("Reset")
                            .on_hover_text("this option's default keys")
                            .clicked()
                        {
                            act = Some(Act::Reset(o.path.clone()));
                        }
                        if ui
                            .small_button("Run")
                            .on_hover_text("as choosing it in the menu")
                            .clicked()
                        {
                            act = Some(Act::Run(o.path.clone()));
                        }
                    });
                }
            });
        match act {
            Some(Act::Add(p)) => {
                self.pending = None;
                self.message.clear();
                self.target = Some(p);
                self.capturing = true;
            }
            Some(Act::Remove(p, k)) => self.unbind_option(magic, &p, &k),
            Some(Act::Reset(p)) => self.reset_option(magic, &p),
            Some(Act::Run(p)) => return Some(Run::Menu(p)),
            None => {}
        }
        None
    }

    /// One tool's bindings, and the form that edits them.
    fn bindings_ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Run> {
        let mut run = None;
        ui.horizontal(|ui| {
            ui.label("Tool:");
            let mut pick = None;
            for t in &self.tools {
                if ui.selectable_label(*t == self.tool, t).clicked() {
                    pick = Some(t.clone());
                }
            }
            if let Some(t) = pick {
                self.tool = t;
                self.refresh(magic);
            }
        });
        ui.separator();
        let f = self.filter.to_lowercase();
        let mut pick: Option<Binding> = None;
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - 150.0).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("keybind-grid")
                    .striped(true)
                    .num_columns(2)
                    .show(ui, |ui| {
                        for b in &self.list {
                            if !f.is_empty()
                                && !b.key.to_lowercase().contains(&f)
                                && !b.cmd.to_lowercase().contains(&f)
                            {
                                continue;
                            }
                            let label = if b.changed {
                                format!("{} •", b.key)
                            } else {
                                b.key.clone()
                            };
                            if ui
                                .selectable_label(
                                    self.key == b.key,
                                    egui::RichText::new(label).monospace(),
                                )
                                .clicked()
                            {
                                pick = Some(b.clone());
                            }
                            let shown = match (b.cmd.as_str(), b.interactive) {
                                ("#", _) => "(removed)".to_string(),
                                (c, true) => format!("{c}   (interactive)"),
                                (c, false) => c.to_string(),
                            };
                            ui.label(egui::RichText::new(shown).monospace());
                            ui.end_row();
                        }
                    });
            });
        if let Some(b) = pick {
            self.key = b.key;
            self.cmd = if b.cmd == "#" { String::new() } else { b.cmd };
            self.interactive = b.interactive;
            self.message.clear();
        }
        ui.separator();
        egui::Grid::new("keybind-edit")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Key:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.key).desired_width(220.0));
                    let label = if self.capturing {
                        "Press a key or button… (Esc: cancel)"
                    } else {
                        "Press key…"
                    };
                    if ui.button(label).clicked() {
                        self.target = None;
                        self.capturing = !self.capturing;
                    }
                });
                ui.end_row();
                ui.label("Command:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.cmd).desired_width(320.0));
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("keybind-menu")
                        .selected_text("Menu option")
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for o in &self.options {
                                if ui.selectable_label(false, &o.path).clicked() {
                                    chosen = Some(menu_command(&o.path));
                                }
                            }
                        });
                    if let Some(c) = chosen {
                        self.cmd = c;
                        self.interactive = false;
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(
                    &mut self.interactive,
                    "Interactive (puts the command on the command line to complete)",
                );
                ui.end_row();
            });
        ui.horizontal(|ui| {
            let (t, k) = (quote(&self.tool), quote(self.key.trim()));
            let has_key = !self.key.trim().is_empty();
            if ui
                .add_enabled(
                    has_key && !self.cmd.trim().is_empty(),
                    egui::Button::new("Set"),
                )
                .clicked()
            {
                self.set(magic);
            }
            if ui
                .add_enabled(has_key, egui::Button::new("Remove"))
                .clicked()
            {
                let done = format!("{} removed from the {} tool", self.key.trim(), self.tool);
                self.apply(magic, &format!("::rmg::kb_set {t} {k} {{}}"), &done);
                self.cmd.clear();
            }
            if ui
                .add_enabled(
                    !self.interactive && !self.cmd.trim().is_empty(),
                    egui::Button::new("Run"),
                )
                .on_hover_text("try the command now")
                .clicked()
            {
                run = Some(Run::Tcl(self.cmd.trim().to_string()));
            }
            ui.separator();
            if ui.button("Reset tool").clicked() {
                let done = format!("the {} tool's keys are the defaults again", self.tool);
                self.apply(magic, &format!("::rmg::kb_reset {t}"), &done);
            }
            ui.weak("• = changed");
        });
        run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_marks_changes_and_hides_removed_extras() {
        let def = "a\tselect visible\t0\nXK_F1\tview\t0\nl\tlabel \t1";
        let cur = "a\tselect visible\t0\nXK_F1\tzoom 2\t0\nl\tlabel \t1\nq\t#\t0\nShift_Button1\tbox corner bl cursor\t0";
        let l = parse_list(cur, def);
        let keys: Vec<&str> = l.iter().map(|b| b.key.as_str()).collect();
        // q: removed, and not bound by default -> as if never bound; buttons last
        assert_eq!(keys, ["a", "l", "XK_F1", "Shift_Button1"]);
        assert!(!l[0].changed && l[1].interactive && l[2].changed && l[3].changed);
    }

    #[test]
    fn key_names_as_menus_show_them() {
        for (k, want) in [
            ("^O", "Ctrl+O"),
            ("Control_Shift_XK_G", "Ctrl+Shift+G"),
            ("Meta_Shift_XK_Right", "Alt+Shift+Right"),
            ("Meta_XK_a", "Alt+A"),
            ("XK_u", "u"),
            ("XK_question", "?"),
            ("^", "^"),
            ("^[", "Esc"),
            ("Shift_XK_Pointer_Button1", "Shift+Button1"),
        ] {
            assert_eq!(pretty(k), want);
        }
    }

    #[test]
    fn menu_options_show_magics_and_rmagics_keys() {
        let list = "XK_u\tundo\t0\nXK_z\tzoom .5\t0\n^O\t::rmg::menu {File > Open...}\t0\n\
                    XK_l\tdelete\t1\nShift_XK_F11\t::rmg::menu {Options > Crosshair}\t0";
        let t = menu_texts(&menus::load(), list);
        assert_eq!(t.get("Edit > Undo").map(String::as_str), Some("u"));
        assert_eq!(t.get("Window > Zoom In").map(String::as_str), Some("z"));
        assert_eq!(t.get("File > Open...").map(String::as_str), Some("Ctrl+O"));
        assert_eq!(
            t.get("Options > Crosshair").map(String::as_str),
            Some("Shift+F11")
        );
        assert_eq!(t.len(), 4, "not the interactive one: {t:?}");
        assert_eq!(
            menu_keys(list).get("^O").map(String::as_str),
            Some("File > Open...")
        );
    }

    #[test]
    fn default_keys_name_menu_options_once() {
        let all = options(&menus::load());
        let mut keys = Vec::new();
        for l in DEFAULTS
            .lines()
            .filter_map(|l| l.strip_prefix("::rmg::kb_menu_key "))
        {
            let (k, p) = l.split_once(' ').expect("key and path");
            let p = p.trim_matches(['{', '}']);
            assert!(all.iter().any(|o| o.path == p), "no menu option {p:?}");
            assert!(!keys.contains(&k), "{k} twice");
            keys.push(k);
        }
        assert!(keys.len() > 50);
    }

    #[test]
    fn the_users_lines_stay_in_the_file() {
        let old = "# mine\n::rmg::kb_set box j {box size 9 9} 0\nset n 3\n";
        let new = rewrite(old, "::rmg::kb_set all ^B {puts hi} 0");
        assert!(new.starts_with("# mine\nset n 3\n"), "{new}");
        assert_eq!(new.matches("kb_set").count(), 1);
        // again: the same file; without changes: only the user's lines
        assert_eq!(rewrite(&new, "::rmg::kb_set all ^B {puts hi} 0"), new);
        assert_eq!(rewrite(&new, ""), "# mine\nset n 3\n");
    }

    #[test]
    fn quoting_keeps_tcl_words_whole() {
        assert_eq!(quote("puts $x [y]"), "\"puts \\$x \\[y\\]\"");
        assert_eq!(quote(" "), "\" \"");
    }
}
