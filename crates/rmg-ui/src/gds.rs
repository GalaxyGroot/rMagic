// SPDX-License-Identifier: MIT
//! File ▸ Write GDS and File ▸ Read GDS: the file, the technology and its CIF/GDS style, the
//! cell, the settings of Magic's `gds` command that matter, and what is wrong before and after.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use eframe::egui;
use rmg_core::Magic;
use rmg_mcp::tools::tcl_quote;

use crate::gdsfile::{self, Info};
use crate::gdslog::{self, Log};
use crate::managers::{tcl, tcl_list};

/// The procs these windows use. The `gds` settings are put back afterwards, as commands
/// typed in the console rely on them.
const PROCS: &str = r#"
namespace eval ::rmg {
    proc gds_with {settings script} {
        set old {}
        foreach {k v} $settings {
            lappend old $k [gds $k]
            gds $k $v
        }
        set code [catch {uplevel 1 $script} result]
        foreach {k v} $old {gds $k $v}
        return -code $code $result
    }
    # the subcells of a cell at all levels, then those that can't be found
    proc gds_tree {cell} {
        if {![read_tree $cell]} {return {{} {}}}
        set todo [list $cell]
        set all {}
        set missing {}
        while {[llength $todo] > 0} {
            set next {}
            foreach c $todo {
                foreach k [cellname list children $c] {
                    if {[dict exists $all $k]} continue
                    dict set all $k 1
                    if {"available" in [cellname list flags $k]} {
                        lappend next $k
                    } else {
                        lappend missing $k
                    }
                }
            }
            set todo $next
        }
        return [list [dict size $all] $missing]
    }
}
"#;

/// What was pressed in one of the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Browse,
    Go,
    ShowLog,
    Close,
}

/// How something stands: the light before a line of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Good,
    Warn,
    Info,
}

fn line(ui: &mut egui::Ui, light: Light, text: &str) {
    ui.horizontal(|ui| {
        let color = match light {
            Light::Good => egui::Color32::from_rgb(30, 160, 60),
            Light::Warn => egui::Color32::from_rgb(230, 140, 0),
            Light::Info => ui.visuals().weak_text_color(),
        };
        let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 4.5, color);
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(text);
    });
}

/// `n cell` / `n cells`.
fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// The first names of a list, and how many more there are.
fn some(names: &[String]) -> String {
    let shown = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(5) {
        0 => shown,
        n => format!("{shown} and {n} more"),
    }
}

/// A typed path, from the folder rMagic works in.
fn full(typed: &str) -> PathBuf {
    let t = typed.trim().trim_matches('"');
    std::env::current_dir().unwrap_or_default().join(t)
}

fn is_gz(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".gz")
}

/// A path for Magic, which takes only `/`, as a Tcl word.
fn word(p: &Path) -> String {
    tcl_quote(&rmg_core::paths::argument(&p.to_string_lossy()))
}

fn yes(on: bool) -> &'static str {
    if on {
        "yes"
    } else {
        "no"
    }
}

/// The CIF/GDS styles of the technology.
#[derive(Default)]
struct Styles {
    all: Vec<String>,
    chosen: String,
}

impl Styles {
    /// `which`: `ostyle` or `istyle`. A style remembered is chosen if there still is one.
    fn read(magic: &Magic, which: &str, remembered: Option<String>) -> Styles {
        let all = tcl_list(magic, &format!("cif listall {which}"));
        let chosen = remembered
            .filter(|s| all.contains(s))
            .unwrap_or_else(|| tcl(magic, &format!("cif list {which}")));
        Styles { all, chosen }
    }

    fn pick(&mut self, ui: &mut egui::Ui, id: &str) {
        if self.all.is_empty() {
            ui.weak("none: this technology can't do it");
            return;
        }
        choose(ui, id, &mut self.chosen, &self.all);
    }
}

/// A drop-down list of names. True if another one was chosen.
fn choose(ui: &mut egui::Ui, id: &str, chosen: &mut String, all: &[String]) -> bool {
    let before = chosen.clone();
    egui::ComboBox::from_id_salt(id)
        .width(300.0)
        .selected_text(chosen.as_str())
        .show_ui(ui, |ui| {
            for name in all {
                ui.selectable_value(chosen, name.clone(), name);
            }
        });
    *chosen != before
}

/// What came of it: one line, and what Magic complained about.
#[derive(Default)]
struct Outcome {
    text: Option<Result<String, String>>,
    notes: Vec<String>,
    /// the log that was saved
    log: Option<PathBuf>,
}

impl Outcome {
    fn show(&self, ui: &mut egui::Ui) {
        match &self.text {
            None => {}
            Some(Ok(t)) => {
                let light = if self.notes.is_empty() {
                    Light::Good
                } else {
                    Light::Warn
                };
                line(ui, light, t);
            }
            Some(Err(e)) => {
                let e = egui::RichText::new(e).color(ui.visuals().error_fg_color);
                ui.add(egui::Label::new(e).wrap());
            }
        }
        if !self.notes.is_empty() {
            egui::ScrollArea::vertical()
                .max_height(110.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for n in &self.notes {
                        ui.add(egui::Label::new(n).wrap());
                    }
                });
        }
    }

    /// Finish `log` (None: not wanted) with the result and save it.
    fn save(&mut self, log: Option<Log>, path: &Path) {
        let Some(mut log) = log else { return };
        log.section("Result", &self.message());
        match log.save(path) {
            Ok(()) => self.log = Some(path.to_path_buf()),
            Err(e) => self.notes.push(format!("The log is not saved: {e}")),
        }
    }

    fn message(&self) -> String {
        match &self.text {
            Some(Ok(t)) if !self.notes.is_empty() => {
                format!("{t}, {}", count(self.notes.len(), "warning"))
            }
            Some(Ok(t) | Err(t)) => t.clone(),
            None => String::new(),
        }
    }
}

/// Magic's complaints, once each, without where in the file it was; layers the style does not
/// know are put together.
fn complaints(stderr: &str) -> Vec<String> {
    let mut layers: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for l in stderr.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // Error while reading cell "x" (byte position 12): Unknown layer/datatype in
        // boundary, layer=5 type=0
        let l = match l.split_once("(byte position ") {
            Some((_, rest)) => rest.split_once("): ").map_or(rest, |r| r.1),
            None => l,
        };
        let numbers = l.rsplit_once(", layer=").and_then(|(_, n)| {
            let (layer, kind) = n.split_once(" type=")?;
            Some(format!("{layer}/{kind}"))
        });
        match numbers {
            Some(n) if !layers.contains(&n) => layers.push(n),
            Some(_) => {}
            None if !l.is_empty() && seen.insert(l.to_string()) => notes.push(l.to_string()),
            None => {}
        }
    }
    let more = notes.len().saturating_sub(50);
    notes.truncate(50);
    if more > 0 {
        notes.push(format!("... and {more} more, in the console"));
    }
    if !layers.is_empty() {
        notes.insert(
            0,
            format!(
                "GDS layers this input style does not know, left out: {}",
                layers.join(", ")
            ),
        );
    }
    notes
}

/// The choices made last for each technology, in `~/.rmagic/gds`: lines of
/// `write|read <tab> technology <tab> words <tab> style`.
fn remembered(which: &str, tech: &str) -> Option<(String, String)> {
    let text = std::fs::read_to_string(crate::help::user_path("gds")?).ok()?;
    let mut found = None;
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if let [w, t, words, style] = f[..] {
            if w == which && t == tech {
                found = Some((words.to_string(), style.to_string()));
            }
        }
    }
    found
}

fn remember(which: &str, tech: &str, words: &str, style: &str) {
    let Some(path) = crate::help::user_path("gds") else {
        return;
    };
    let start = format!("{which}\t{tech}\t");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut text: String = old
        .lines()
        .filter(|l| !l.starts_with(&start))
        .map(|l| format!("{l}\n"))
        .collect();
    text.push_str(&format!("{start}{words}\t{style}\n"));
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // only a convenience: nothing is lost if it can't be written
    let _ = std::fs::write(path, text);
}

/// The File line. True if the path was typed in.
fn file_line(ui: &mut egui::Ui, file: &mut String, press: &mut Option<Press>) -> bool {
    let mut changed = false;
    ui.strong("GDS file");
    ui.horizontal(|ui| {
        changed = ui
            .add_sized(
                egui::vec2(400.0, ui.spacing().interact_size.y),
                egui::TextEdit::singleline(file),
            )
            .changed();
        if ui
            .button("Browse...")
            .on_hover_text("Choose in the system's file window")
            .clicked()
        {
            *press = Some(Press::Browse);
        }
    });
    ui.end_row();
    changed
}

/// File ▸ Write GDS.
#[derive(Default)]
pub struct WriteGds {
    pub open: bool,
    pub file: String,
    /// `file` was typed or chosen; until then it is named after the cell
    named: bool,
    tech: String,
    styles: Styles,
    /// the cell to write, and the loaded cells
    top: String,
    cells: Vec<String>,
    /// the pointer was in the window
    entered: bool,
    /// how many subcells it has, and those that can't be found
    subcells: usize,
    missing: Vec<String>,
    labels: bool,
    merge: bool,
    log: bool,
    /// Write was pressed and this is asked first
    ask: Option<String>,
    outcome: Outcome,
}

impl WriteGds {
    pub fn show(&mut self, magic: &Magic) {
        let _ = magic.ask(PROCS);
        let file = std::mem::take(&mut self.file);
        *self = WriteGds {
            open: true,
            tech: tcl(magic, "tech name").trim().to_string(),
            top: tcl(magic, "cellname list window").trim().to_string(),
            ..WriteGds::default()
        };
        let old = remembered("write", &self.tech);
        self.styles = Styles::read(magic, "ostyle", old.clone().map(|o| o.1));
        let on = |w: &str, now: &str| match &old {
            Some((words, _)) => words.split(' ').any(|x| x == w),
            None => tcl(magic, now).trim() == "1",
        };
        self.labels = on("labels", "gds labels");
        self.merge = on("merge", "gds merge");
        self.log = old
            .as_ref()
            .is_none_or(|(words, _)| words.split(' ').any(|x| x == "log"));
        let gz = match &old {
            Some((words, _)) => words.split(' ').any(|x| x == "compress"),
            None => tcl(magic, "gds compress").trim() != "0",
        };
        // the folder used last, while rMagic runs
        let folder = Path::new(&file).parent().map(Path::to_path_buf);
        self.file = folder.unwrap_or_default().to_string_lossy().into_owned();
        self.name_file(gz);
        self.check(magic);
    }

    /// Name the file after the cell, in the folder of the present path.
    fn name_file(&mut self, gz: bool) {
        let keep = |c: &char| !"/\\:*?\"<>|{}()".contains(*c);
        let name: String = self.top.chars().filter(keep).collect();
        let name = format!("{name}.gds{}", if gz { ".gz" } else { "" });
        let here = Path::new(&self.file);
        let folder = if self.named || self.file.ends_with(".gds") || is_gz(&self.file) {
            here.parent().unwrap_or(Path::new(""))
        } else {
            here
        };
        self.file = full(&folder.join(name).to_string_lossy())
            .to_string_lossy()
            .into_owned();
    }

    /// Read the cells loaded now and look for the subcells of the one to write.
    fn check(&mut self, magic: &Magic) {
        let tree = tcl_list(magic, &format!("::rmg::gds_tree {}", tcl_quote(&self.top)));
        self.subcells = tree.first().and_then(|n| n.parse().ok()).unwrap_or(0);
        let names = format!("lindex [::rmg::gds_tree {}] 1", tcl_quote(&self.top));
        self.missing = tcl_list(magic, &names);
        self.cells = tcl_list(magic, "lsort [cellname list allcells]");
    }

    /// A name typed or chosen for the file.
    pub fn set_file(&mut self, file: &Path) {
        self.file = file.to_string_lossy().into_owned();
        self.named = true;
        self.ask = None;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Press> {
        // coming back from the layout, which may have changed
        let here = ui.ui_contains_pointer();
        if here && !self.entered {
            self.check(magic);
        }
        self.entered = here;
        let mut press = None;
        let mut other = false;
        egui::Grid::new("gds-write")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                if file_line(ui, &mut self.file, &mut press) {
                    self.named = true;
                    self.ask = None;
                }
                ui.strong("Technology");
                ui.label(&self.tech)
                    .on_hover_text("Options ▸ Tech Manager changes it");
                ui.end_row();
                ui.strong("Output style");
                self.styles.pick(ui, "gds-ostyle");
                ui.end_row();
                ui.strong("Top cell");
                ui.horizontal(|ui| {
                    other = choose(ui, "gds-top", &mut self.top, &self.cells);
                    ui.weak(count(self.subcells, "subcell"));
                });
                ui.end_row();
                ui.strong("Options");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.labels, "Labels");
                    ui.checkbox(&mut self.merge, "Merge shapes")
                        .on_hover_text("Write touching shapes of a layer as one polygon");
                    let mut gz = is_gz(&self.file);
                    if ui.checkbox(&mut gz, "Compress (.gz)").changed() {
                        self.file = if gz {
                            format!("{}.gz", self.file)
                        } else {
                            self.file[..self.file.len() - 3].to_string()
                        };
                        self.ask = None;
                    }
                    ui.checkbox(&mut self.log, "Save log").on_hover_text(
                        "Beside the GDS file: settings, DRC errors, messages and the result",
                    );
                });
                ui.end_row();
                ui.strong("Check");
                ui.vertical(|ui| {
                    self.checks(ui);
                });
                ui.end_row();
            });
        if other {
            self.check(magic);
            self.ask = None;
            if !self.named {
                self.name_file(is_gz(&self.file));
            }
        }
        ui.add_space(4.0);
        self.outcome.show(ui);
        ui.add_space(4.0);
        if let Some(q) = self.ask.clone() {
            ui.label(q);
        }
        ui.horizontal(|ui| {
            let ready = !self.styles.all.is_empty() && !self.file.trim().is_empty();
            let asked = self.ask.is_some();
            let verb = if asked { "Write it" } else { "Write GDS" };
            if ui.add_enabled(ready, egui::Button::new(verb)).clicked() {
                self.ask = if asked { None } else { self.question() };
                if self.ask.is_none() {
                    press = Some(Press::Go);
                }
            }
            if asked && ui.button("Cancel").clicked() {
                self.ask = None;
            }
            if !asked && self.outcome.log.is_some() && ui.button("Show log").clicked() {
                press = Some(Press::ShowLog);
            }
            if !asked && ui.button("Close").clicked() {
                press = Some(Press::Close);
            }
        });
        press
    }

    fn checks(&self, ui: &mut egui::Ui) {
        if self.missing.is_empty() {
            line(ui, Light::Good, "All subcells found");
        } else {
            let n = count(self.missing.len(), "subcell");
            let text = format!("{n} not found: {}", some(&self.missing));
            line(ui, Light::Warn, &text);
        }
        if self.unnamed() {
            let text = "This cell has no name yet: File ▸ Save gives it one";
            line(ui, Light::Warn, text);
        }
    }

    fn unnamed(&self) -> bool {
        self.top.starts_with("(UNNAMED)")
    }

    /// The file to write: `.gds` is added to a name without an extension.
    fn target(&self) -> PathBuf {
        let mut p = full(&self.file);
        if p.extension().is_none() {
            p.set_extension("gds");
        }
        p
    }

    /// What to ask before writing.
    fn question(&self) -> Option<String> {
        let mut q = Vec::new();
        if !self.missing.is_empty() {
            q.push("The missing subcells will be empty places in the layout.".to_string());
        }
        let p = self.target();
        if p.exists() {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            q.push(format!("{name} exists already and will be replaced."));
        }
        (!q.is_empty()).then(|| q.join(" "))
    }

    /// Write the file. It is written beside its place first, so that a file already there is
    /// lost only to a complete one.
    ///
    /// For the log: `wid` is the layout window, `drc` the state of the check of its cell and
    /// the number of errors.
    pub fn write(&mut self, magic: &Magic, wid: i32, drc: (&str, u32)) -> String {
        let path = self.target();
        let mut part = path.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let gz = is_gz(&path.to_string_lossy());
        let script = format!(
            "cif ostyle {}; ::rmg::gds_with {{labels {} merge {} compress {} undefined {}}} \
             {{::rmg::gds_write {} {}}}",
            tcl_quote(&self.styles.chosen),
            yes(self.labels),
            yes(self.merge),
            if gz { 6 } else { 0 },
            if self.missing.is_empty() {
                "disallow"
            } else {
                "allow"
            },
            tcl_quote(&self.top),
            word(&part),
        );
        self.outcome = Outcome::default();
        let mut log = self.log.then(|| self.log_start(magic, &path, wid, drc));
        let done = match magic.eval(&script) {
            Ok(r) => {
                if let Some(l) = &mut log {
                    l.section("Messages", &r.stdout);
                    l.section("Warnings and errors", &r.stderr);
                }
                self.outcome.notes = complaints(&r.stderr);
                let problems = r.stdout.lines().filter(|l| l.contains("problems occurred"));
                self.outcome
                    .notes
                    .extend(problems.map(|l| l.trim().to_string()));
                if r.ok() {
                    std::fs::rename(&part, &path).map_err(|e| e.to_string())
                } else {
                    Err(r.result.trim().to_string())
                }
            }
            Err(e) => Err(e.to_string()),
        };
        self.outcome.text = Some(match done {
            Ok(()) => {
                let words = [
                    (self.labels, "labels"),
                    (self.merge, "merge"),
                    (gz, "compress"),
                    (self.log, "log"),
                ];
                let words: Vec<&str> = words.iter().filter(|w| w.0).map(|w| w.1).collect();
                remember("write", &self.tech, &words.join(" "), &self.styles.chosen);
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                Ok(format!(
                    "Wrote {} ({})",
                    path.display(),
                    if size < 100_000 {
                        format!("{size} bytes")
                    } else {
                        format!("{:.1} MB", size as f64 / 1e6)
                    }
                ))
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(format!("Not written: {e}"))
            }
        });
        self.outcome.save(log, &gdslog::beside(&path, ".log"));
        self.outcome.message()
    }

    fn log_start(&self, magic: &Magic, path: &Path, wid: i32, drc: (&str, u32)) -> Log {
        let mut l = Log::new(magic, "rMagic: Write GDS");
        l.field("GDS file", &path.display().to_string());
        l.field("Technology", &self.tech);
        l.field("Output style", &self.styles.chosen);
        l.field("Top cell", &self.top);
        l.field("Subcells", &self.subcells.to_string());
        l.field("Labels", yes(self.labels));
        l.field("Merge shapes", yes(self.merge));
        l.field("Compress", yes(is_gz(&path.to_string_lossy())));
        let shown = tcl(magic, "cellname list window");
        let (total, rules) = if shown.trim() == self.top {
            gdslog::drc(magic, wid, drc)
        } else {
            let why = "not checked: another cell was open in the window";
            (why.to_string(), String::new())
        };
        l.field("DRC", &total);
        l.section("DRC errors", &rules);
        l.section("Subcells not found", &self.missing.join("\n"));
        l
    }

    /// The log saved last.
    pub fn log_file(&self) -> Option<&Path> {
        self.outcome.log.as_deref()
    }

    /// Whether the window needs another size: it has complaints or a question.
    pub fn shape(&self) -> (usize, bool, usize) {
        (
            self.outcome.notes.len().min(8),
            self.outcome.text.is_some(),
            usize::from(self.ask.is_some()) + 2 * usize::from(self.unnamed()),
        )
    }

    /// Replay scripts: `cell NAME`, `file PATH`, `labels`, `merge`, `log`.
    pub fn choose(&mut self, magic: &Magic, what: &str) {
        match what.split_once(' ').unwrap_or((what, "")) {
            ("cell", c) => {
                self.top = c.into();
                self.check(magic);
            }
            ("file", f) => self.set_file(&full(f)),
            ("labels", _) => self.labels = !self.labels,
            ("merge", _) => self.merge = !self.merge,
            ("log", _) => self.log = !self.log,
            _ => {}
        }
    }
}

/// What to do with cells of the file that are already loaded under the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Same {
    #[default]
    Keep,
    /// `gds unique`: Magic renames the loaded one
    Rename,
    Replace,
}

/// File ▸ Read GDS.
#[derive(Default)]
pub struct ReadGds {
    pub open: bool,
    pub file: String,
    tech: String,
    styles: Styles,
    same: Same,
    readonly: bool,
    drc: bool,
    log: bool,
    /// the path whose contents were asked for, and the contents when they are known
    looked: String,
    looking: Option<mpsc::Receiver<Result<Info, String>>>,
    info: Option<Result<Info, String>>,
    top: String,
    /// cells of the file that are loaded already
    twice: Vec<String>,
    /// Read was pressed and this is asked first
    ask: Option<String>,
    outcome: Outcome,
}

impl ReadGds {
    pub fn show(&mut self, magic: &Magic) {
        let _ = magic.ask(PROCS);
        let file = std::mem::take(&mut self.file);
        *self = ReadGds {
            open: true,
            tech: tcl(magic, "tech name").trim().to_string(),
            ..ReadGds::default()
        };
        // the file read last, while rMagic runs; else only the folder
        self.file = if file.is_empty() {
            let mut d = full("").to_string_lossy().into_owned();
            if !d.ends_with(std::path::MAIN_SEPARATOR) {
                d.push(std::path::MAIN_SEPARATOR);
            }
            d
        } else {
            file
        };
        let old = remembered("read", &self.tech);
        self.styles = Styles::read(magic, "istyle", old.clone().map(|o| o.1));
        let words = old.map_or("drc log".to_string(), |o| o.0);
        for w in words.split(' ') {
            match w {
                "rename" => self.same = Same::Rename,
                "readonly" => self.readonly = true,
                "drc" => self.drc = true,
                "log" => self.log = true,
                _ => {}
            }
        }
    }

    pub fn set_file(&mut self, file: &Path) {
        self.file = file.to_string_lossy().into_owned();
    }

    /// Look into another file, in the background: it can be large.
    pub fn look(&mut self, ctx: &egui::Context, magic: &Magic) {
        if self.looked != self.file {
            self.looked = self.file.clone();
            self.info = None;
            self.looking = None;
            self.top.clear();
            self.twice.clear();
            self.ask = None;
            self.outcome = Outcome::default();
            let path = full(&self.file);
            if path.is_file() {
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                self.looking = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(gdsfile::read(&path));
                    ctx.request_repaint();
                });
            }
        }
        if let Some(r) = self.looking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.looking = None;
            if let Ok(i) = &r {
                self.top = i.top().cloned().unwrap_or_default();
            }
            self.info = Some(r);
            self.find_twice(magic);
        }
    }

    fn find_twice(&mut self, magic: &Magic) {
        let loaded = "lmap c [cellname list allcells] \
                      {if {\"available\" ni [cellname list flags $c]} continue; set c}";
        let loaded: HashSet<String> = tcl_list(magic, loaded).into_iter().collect();
        if let Some(Ok(i)) = &self.info {
            let both = i.cells.iter().filter(|c| loaded.contains(*c));
            self.twice = both.cloned().collect();
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Option<Press> {
        self.look(ui.ctx(), magic);
        let mut press = None;
        egui::Grid::new("gds-read")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                file_line(ui, &mut self.file, &mut press);
                ui.strong("In the file");
                ui.vertical(|ui| self.contents(ui));
                ui.end_row();
                ui.strong("Top cell");
                ui.horizontal(|ui| {
                    let none = Vec::new();
                    let tops = match &self.info {
                        Some(Ok(i)) if i.tops.is_empty() => &i.cells,
                        Some(Ok(i)) => &i.tops,
                        _ => &none,
                    };
                    choose(ui, "gds-read-top", &mut self.top, tops);
                    ui.weak("opened after reading");
                });
                ui.end_row();
                ui.strong("Technology");
                ui.label(&self.tech)
                    .on_hover_text("Options ▸ Tech Manager changes it");
                ui.end_row();
                ui.strong("Input style");
                self.styles.pick(ui, "gds-istyle");
                ui.end_row();
                ui.strong("Same names");
                ui.horizontal(|ui| {
                    for (v, name, tip) in [
                        (
                            Same::Keep,
                            "Keep mine",
                            "Cells you have loaded stay; those of the file are not read",
                        ),
                        (
                            Same::Rename,
                            "Rename mine",
                            "Your inv becomes inv_1, and the file's cell gets the name",
                        ),
                        (
                            Same::Replace,
                            "Replace mine",
                            "The file's cells take the place of yours, also unsaved ones",
                        ),
                    ] {
                        let r = ui.radio_value(&mut self.same, v, name);
                        if r.on_hover_text(tip).changed() {
                            self.ask = None;
                        }
                    }
                });
                ui.end_row();
                ui.strong("Options");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.readonly, "Read-only").on_hover_text(
                        "The cells can't be changed, and are written again exactly as in the file",
                    );
                    ui.checkbox(&mut self.drc, "Check DRC afterwards");
                    ui.checkbox(&mut self.log, "Save log")
                        .on_hover_text("Beside the GDS file: settings, messages and the result");
                });
                ui.end_row();
            });
        ui.add_space(4.0);
        self.outcome.show(ui);
        ui.add_space(4.0);
        if let Some(q) = self.ask.clone() {
            ui.label(q);
        }
        ui.horizontal(|ui| {
            let ready = matches!(self.info, Some(Ok(_))) && !self.styles.all.is_empty();
            let asked = self.ask.is_some();
            let verb = if asked { "Replace them" } else { "Read GDS" };
            if ui.add_enabled(ready, egui::Button::new(verb)).clicked() {
                self.ask = if asked { None } else { self.question() };
                if self.ask.is_none() {
                    press = Some(Press::Go);
                }
            }
            if asked && ui.button("Cancel").clicked() {
                self.ask = None;
            }
            if !asked && self.outcome.log.is_some() && ui.button("Show log").clicked() {
                press = Some(Press::ShowLog);
            }
            if !asked && ui.button("Close").clicked() {
                press = Some(Press::Close);
            }
        });
        press
    }

    /// Always two lines, so that the window keeps its size.
    fn contents(&self, ui: &mut egui::Ui) {
        let (light, text, second) = match &self.info {
            Some(Ok(i)) => {
                let cells = count(i.cells.len(), "cell");
                let unit = format!("{:.6}", i.unit);
                let unit = unit.trim_end_matches('0').trim_end_matches('.');
                let text = format!("library {}, {cells}, {unit} um units", i.library);
                let second = if !i.missing.is_empty() {
                    let n = count(i.missing.len(), "cell");
                    let text = format!("{n} used but not in it: {}", some(&i.missing));
                    (Light::Warn, text)
                } else if !self.twice.is_empty() {
                    let n = count(self.twice.len(), "cell");
                    (
                        Light::Warn,
                        format!("{n} you have loaded already: {}", some(&self.twice)),
                    )
                } else {
                    (
                        Light::Good,
                        "No cell has the name of one you have loaded".into(),
                    )
                };
                (Light::Good, text, second)
            }
            Some(Err(e)) => (Light::Warn, e.clone(), (Light::Info, String::new())),
            None if self.looking.is_some() => (
                Light::Info,
                "looking into the file...".into(),
                (Light::Info, String::new()),
            ),
            None => (
                Light::Info,
                "choose a file".into(),
                (Light::Info, String::new()),
            ),
        };
        line(ui, light, &text);
        if second.1.is_empty() {
            ui.label("");
        } else {
            line(ui, second.0, &second.1);
        }
    }

    /// What to ask before reading: replacing cells can't be undone, so it is not a choice
    /// that is remembered either.
    fn question(&self) -> Option<String> {
        (self.same == Same::Replace && !self.twice.is_empty()).then(|| {
            format!(
                "This replaces {} of yours, also changes you have not saved. It can't be undone.",
                count(self.twice.len(), "cell")
            )
        })
    }

    /// Read the file and open the top cell in the window Magic's pointer is in.
    pub fn read(&mut self, magic: &Magic) -> String {
        let top = tcl_quote(&self.top);
        // `load` only a cell that was read: else it would make an empty one
        let script = format!(
            "cif istyle {}; ::rmg::gds_with {{noduplicates {} unique {} readonly {} drccheck {}}} \
             {{gds read {}}}; \
             if {{\"available\" in [cellname list flags {top}]}} {{load {top}; view; set rmg_x 1}} \
             else {{set rmg_x 0}}",
            tcl_quote(&self.styles.chosen),
            yes(self.same == Same::Keep),
            yes(self.same == Same::Rename),
            yes(self.readonly),
            yes(self.drc),
            word(&full(&self.file)),
        );
        self.outcome = Outcome::default();
        let mut log = self.log.then(|| self.log_start(magic));
        let reply = magic.eval(&script);
        if let (Some(l), Ok(r)) = (&mut log, &reply) {
            l.section("Messages", &r.stdout);
            l.section("Warnings and errors", &r.stderr);
        }
        self.outcome.text = Some(match reply {
            Ok(r) if !r.ok() => Err(format!("Not read: {}", r.result.trim())),
            Ok(r) => {
                // Magic says this of each cell of yours it renamed
                let renamed = |l: &&str| l.contains("cell definition") && l.contains("reused");
                let moved = r.stderr.lines().filter(renamed).count();
                let rest: Vec<&str> = r.stderr.lines().filter(|l| !renamed(l)).collect();
                self.outcome.notes = complaints(&rest.join("\n"));
                let read = |l: &&str| l.trim_start().starts_with("Reading \"");
                let kept = |l: &&str| l.starts_with("Using pre-existing");
                let kept = r.stdout.lines().filter(kept).count();
                let n = r.stdout.lines().filter(read).count().saturating_sub(kept);
                let words = [
                    (self.same == Same::Rename, "rename"),
                    (self.readonly, "readonly"),
                    (self.drc, "drc"),
                    (self.log, "log"),
                ];
                let words: Vec<&str> = words.iter().filter(|w| w.0).map(|w| w.1).collect();
                remember("read", &self.tech, &words.join(" "), &self.styles.chosen);
                if r.result.trim() == "1" {
                    let mut t = format!("Read {}", count(n, "cell"));
                    if kept > 0 {
                        t.push_str(&format!(", kept {kept} of yours"));
                    }
                    if moved > 0 {
                        t.push_str(&format!(", renamed {moved} of yours"));
                    }
                    Ok(format!("{t}; {} is open", self.top))
                } else {
                    Err(format!("{} could not be read", self.top))
                }
            }
            Err(e) => Err(format!("Not read: {e}")),
        });
        self.find_twice(magic);
        self.outcome
            .save(log, &gdslog::beside(&full(&self.file), ".read.log"));
        self.outcome.message()
    }

    fn log_start(&self, magic: &Magic) -> Log {
        let mut l = Log::new(magic, "rMagic: Read GDS");
        l.field("GDS file", &full(&self.file).display().to_string());
        if let Some(Ok(i)) = &self.info {
            l.field("Library", &i.library);
            l.field("Cells", &i.cells.len().to_string());
            l.field("Units", &format!("{} um", (i.unit * 1e9).round() / 1e9));
        }
        l.field("Technology", &self.tech);
        l.field("Input style", &self.styles.chosen);
        l.field("Top cell", &self.top);
        let same = match self.same {
            Same::Keep => "keep mine",
            Same::Rename => "rename mine",
            Same::Replace => "replace mine",
        };
        l.field("Same names", same);
        l.field("Read-only", yes(self.readonly));
        l.field("Check DRC", yes(self.drc));
        l.section("Loaded before under the same name", &self.twice.join("\n"));
        if let Some(Ok(i)) = &self.info {
            l.section("Used but not in the file", &i.missing.join("\n"));
        }
        l
    }

    /// The log saved last.
    pub fn log_file(&self) -> Option<&Path> {
        self.outcome.log.as_deref()
    }

    /// As [`WriteGds::shape`].
    pub fn shape(&self) -> (usize, bool, usize) {
        (
            self.outcome.notes.len().min(8),
            self.outcome.text.is_some(),
            usize::from(self.ask.is_some()),
        )
    }

    /// Replay scripts: `file PATH`, `keep`, `rename`, `replace`, `readonly`, `log`.
    pub fn choose(&mut self, what: &str) {
        match what.split_once(' ').unwrap_or((what, "")) {
            ("file", f) => self.set_file(&full(f)),
            ("keep", _) => self.same = Same::Keep,
            ("rename", _) => self.same = Same::Rename,
            ("replace", _) => self.same = Same::Replace,
            ("readonly", _) => self.readonly = !self.readonly,
            ("log", _) => self.log = !self.log,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complaints_are_put_together() {
        let e = "Error while reading cell \"a\" (byte position 10): Unknown layer/datatype in boundary, layer=5 type=0\n\
                 Error while reading cell \"b\" (byte position 20): Unknown layer/datatype in boundary, layer=7 type=1\n\
                 Error while reading cell \"b\" (byte position 30): NODE elements not supported: skipping.\n\
                 Error while reading cell \"c\" (byte position 40): NODE elements not supported: skipping.\n\n";
        assert_eq!(
            complaints(e),
            [
                "GDS layers this input style does not know, left out: 5/0, 7/1",
                "NODE elements not supported: skipping."
            ]
        );
        assert!(complaints("\n").is_empty());
    }

    #[test]
    fn names_for_the_file() {
        let mut w = WriteGds {
            top: "inv".into(),
            ..WriteGds::default()
        };
        w.name_file(false);
        assert!(w.file.ends_with("inv.gds"));
        w.top = "(UNNAMED)".into();
        w.name_file(true);
        assert!(w.file.ends_with("UNNAMED.gds.gz"), "{}", w.file);
        w.set_file(&full("chip"));
        assert!(w.target().ends_with("chip.gds"));
        w.set_file(&full("chip.strm"));
        assert!(w.target().ends_with("chip.strm"));
    }

    #[test]
    fn lists() {
        let n: Vec<String> = (0..7).map(|i| format!("c{i}")).collect();
        assert_eq!(some(&n), "c0, c1, c2, c3, c4 and 2 more");
        assert_eq!(some(&n[..2]), "c0, c1");
        assert_eq!(
            (count(1, "cell"), count(2, "cell")),
            ("1 cell".into(), "2 cells".into())
        );
    }
}
