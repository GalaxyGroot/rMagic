// SPDX-License-Identifier: MIT
//! Native replacements for Magic's Tk manager windows (P5-6), each in its own window as
//! in Magic: the cell manager (`cellmgr.tcl`), DRC manager (`drcmgr.tcl`), library
//! manager (`libmgr.tcl`), technology manager (wrapper.tcl `techmanager`), text helper
//! (`texthelper.tcl`) and the layer reordering dialog (`reorderLayers.tcl`).
//!
//! The windows ask Magic the same questions as the Tk scripts and send the same commands
//! (one function per Tk callback, named after it, so the two can be compared line by
//! line). Commands are returned to the app, which runs them in the target layout window
//! (Tk's "Target window: default" = the first layout window).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use rmg_core::Magic;

/// Evaluate `script` (which returns a Tcl list) and return its elements.
pub fn tcl_list(magic: &Magic, script: &str) -> Vec<String> {
    magic
        .ask(&format!("join [{script}] \\n"))
        .ok()
        .filter(|r| r.ok())
        .map(|r| {
            r.result
                .lines()
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Evaluate `script` and return its result (empty on error).
pub fn tcl(magic: &Magic, script: &str) -> String {
    magic
        .ask(script)
        .ok()
        .filter(|r| r.ok())
        .map(|r| r.result)
        .unwrap_or_default()
}

/// Brace-quote a word for Tcl (names from Magic: no unbalanced braces).
fn q(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:+=()".contains(c))
    {
        s.to_string()
    } else {
        format!("{{{s}}}")
    }
}

// ---------------------------------------------------------------- cell manager

/// A cell in the cell manager's tree.
pub struct CellNode {
    /// cell definition name
    pub def: String,
    /// shown name (file tail without .mag)
    pub label: String,
    /// instance id (Tk: the first instance of this cell, `cellname list instances`)
    pub inst: String,
    children: Option<Vec<CellNode>>,
    open: bool,
}

impl CellNode {
    fn new(def: &str, inst: &str) -> CellNode {
        let tail = def.rsplit('/').next().unwrap_or(def);
        CellNode {
            def: def.to_string(),
            label: tail.strip_suffix(".mag").unwrap_or(tail).to_string(),
            inst: inst.to_string(),
            children: None,
            open: false,
        }
    }
    /// magic::addlistset: the children of this cell
    fn load_children(&mut self, magic: &Magic) {
        if self.children.is_none() {
            let kids = tcl_list(magic, &format!("cellname list children {}", q(&self.def)));
            self.children = Some(
                kids.iter()
                    .map(|k| {
                        let inst = tcl_list(magic, &format!("cellname list instances {}", q(k)));
                        CellNode::new(k, inst.first().map_or("", String::as_str))
                    })
                    .collect(),
            );
        }
    }
}

/// The cell manager (`cellmgr.tcl`).
#[derive(Default)]
pub struct CellMgr {
    /// window shown (Options ▸ Cell Manager)
    pub show: bool,
    /// top cells (`cellname list topcells`)
    pub roots: Vec<CellNode>,
    /// selected node: indexes from the root
    pub selected: Vec<usize>,
    /// the window's cell (shown bold)
    window_cell: String,
    /// tree path of the window's cell
    window_path: Vec<usize>,
    /// last selected instance followed (mgrselect runs once per change)
    followed: String,
}

/// A button of the cell manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellAction {
    /// Load
    Load,
    /// Edit
    Edit,
    /// Expand
    Expand,
    /// Place
    Place,
    /// Zoom
    Zoom,
}

impl CellMgr {
    /// The selected tree entry's cell (replay checks); empty when none.
    pub fn selected_def(&self) -> String {
        let mut level: &[CellNode] = &self.roots;
        let mut def = String::new();
        for &i in &self.selected {
            let Some(n) = level.get(i) else {
                return String::new();
            };
            def = n.def.clone();
            level = n.children.as_deref().unwrap_or_default();
        }
        def
    }

    /// magic::cellmanager update: rebuild the tree (keeps nothing but the selection path
    /// to the window's cell, as Tk).
    pub fn refresh(&mut self, magic: &Magic) {
        self.roots = tcl_list(magic, "cellname list topcells")
            .iter()
            .map(|t| CellNode::new(t, ""))
            .collect();
        self.window_cell = tcl(magic, "cellname list window").trim().to_string();
        // magic::getwindowitem: open the path from a top cell down to the window's cell
        let mut chain = vec![self.window_cell.clone()];
        loop {
            let p = tcl_list(magic, &format!("cellname list parents {}", q(&chain[0])));
            match p.first() {
                Some(p) if !chain.contains(p) => chain.insert(0, p.clone()),
                _ => break,
            }
        }
        self.selected.clear();
        let mut level = &mut self.roots;
        for (depth, name) in chain.iter().enumerate() {
            let Some(i) = level.iter().position(|n| &n.def == name) else {
                break;
            };
            self.selected.push(i);
            let node = &mut level[i];
            node.load_children(magic);
            node.open = depth + 1 < chain.len();
            level = node.children.get_or_insert_with(Vec::new);
        }
        self.window_path = self.selected.clone();
    }

    /// magic::mgrselect: when one subcell is selected, select its entry in the tree (a
    /// child of the window's cell) and say so, as the Tk cell manager does.
    pub fn follow_selection(&mut self, magic: &Magic) {
        let sel = tcl_list(magic, "lindex [what -list] 2");
        let key = sel.join(";");
        if key == self.followed {
            return;
        }
        self.followed = key;
        let [one] = sel.as_slice() else { return };
        let mut it = one.split_whitespace();
        let (Some(inst), Some(def)) = (it.next(), it.next()) else {
            return;
        };
        // the window cell's node
        let wp = self.window_path.clone();
        let Some(n) = node_at(&mut self.roots, &wp, magic) else {
            return;
        };
        n.load_children(magic);
        let Some(kids) = n.children.as_ref() else {
            return;
        };
        let Some(ci) = kids.iter().position(|k| k.def == def) else {
            return;
        };
        n.open = true;
        let mut path = self.window_path.clone();
        path.push(ci);
        let item: Vec<String> = {
            let mut names = Vec::new();
            let mut lv = &self.roots;
            for &i in &path {
                let Some(n) = lv.get(i) else { break };
                names.push(n.def.clone());
                lv = match &n.children {
                    Some(c) => c,
                    None => break,
                };
            }
            names
        };
        self.selected = path;
        let _ = magic.ask(&format!(
            "puts stdout {{Selected cell is {} ({inst} {def})}}",
            item.join("/")
        ));
    }

    fn path_nodes(&self) -> Vec<&CellNode> {
        let mut out = Vec::new();
        let mut level = &self.roots;
        for &i in &self.selected {
            let Some(n) = level.get(i) else { break };
            out.push(n);
            level = match &n.children {
                Some(c) => c,
                None => break,
            };
        }
        out
    }

    /// magic::instcallback: the commands for a button, for the selected path.
    pub fn instcallback(&self, magic: &Magic, action: CellAction) -> Vec<String> {
        let nodes = self.path_nodes();
        let Some(root) = nodes.first() else {
            return Vec::new();
        };
        let def = &nodes[nodes.len() - 1].def;
        if nodes.len() == 1 {
            return match action {
                CellAction::Load => vec![format!("load {}", q(&root.def))],
                CellAction::Place => vec![format!("getcell {}", q(&root.def))],
                CellAction::Edit => vec!["select top cell; expand; edit".into()],
                CellAction::Expand => vec!["select top cell; expand".into()],
                CellAction::Zoom => vec!["select top cell; view".into()],
            };
        }
        match action {
            CellAction::Load => vec![format!("load {}", q(def))],
            CellAction::Place => vec![format!("getcell {}", q(def))],
            _ => {
                let mut cmds = Vec::new();
                let curroot = tcl(magic, "cellname list window").trim().to_string();
                let rootpos = match nodes.iter().position(|n| n.def == curroot) {
                    Some(p) => p,
                    None => {
                        cmds.push(format!("load {}", q(&root.def)));
                        0
                    }
                };
                // magic::findinstance: instance ids below the window's root
                let usepath: Vec<&str> = nodes[rootpos + 1..]
                    .iter()
                    .map(|n| n.inst.as_str())
                    .collect();
                cmds.push(format!("select cell {}", q(&usepath.join("/"))));
                cmds.push(
                    match action {
                        CellAction::Edit => "expand; edit",
                        CellAction::Expand => "expand toggle",
                        _ => "findbox zoom",
                    }
                    .into(),
                );
                cmds
            }
        }
    }

    /// Draw the window contents; returns commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Vec<String> {
        let mut act = None;
        let mut refresh = false;
        ui.horizontal(|ui| {
            for (label, a) in [
                ("Load", CellAction::Load),
                ("Edit", CellAction::Edit),
                ("Expand", CellAction::Expand),
                ("Place", CellAction::Place),
            ] {
                if ui.button(label).clicked() {
                    act = Some(a);
                }
            }
            refresh = ui.button("Refresh").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Zoom").clicked() {
                    act = Some(CellAction::Zoom);
                }
            });
        });
        ui.separator();
        let mut new_sel = None;
        egui::ScrollArea::both()
            .auto_shrink(ui.is_sizing_pass())
            .show(ui, |ui| {
                let sel = self.selected.clone();
                let wc = self.window_cell.clone();
                for (i, n) in self.roots.iter_mut().enumerate() {
                    tree_row(ui, magic, n, vec![i], &sel, &wc, &mut new_sel);
                }
            });
        if let Some(s) = new_sel {
            self.selected = s;
        }
        if refresh {
            self.refresh(magic);
        }
        act.map(|a| self.instcallback(magic, a)).unwrap_or_default()
    }
}

/// The node at `path` (indexes from the roots), loading children on the way.
fn node_at<'a>(
    level: &'a mut [CellNode],
    path: &[usize],
    magic: &Magic,
) -> Option<&'a mut CellNode> {
    let (&first, rest) = path.split_first()?;
    let n = level.get_mut(first)?;
    if rest.is_empty() {
        return Some(n);
    }
    n.load_children(magic);
    node_at(n.children.as_mut()?, rest, magic)
}

fn tree_row(
    ui: &mut egui::Ui,
    magic: &Magic,
    n: &mut CellNode,
    path: Vec<usize>,
    sel: &[usize],
    window_cell: &str,
    new_sel: &mut Option<Vec<usize>>,
) {
    ui.horizontal(|ui| {
        ui.add_space(16.0 * (path.len() - 1) as f32);
        let has_kids = n.children.as_ref().is_none_or(|c| !c.is_empty());
        if has_kids {
            if ui.small_button(if n.open { "−" } else { "+" }).clicked() {
                n.open = !n.open;
                if n.open {
                    n.load_children(magic); // <<TreeviewOpen>>
                }
            }
        } else {
            ui.add_space(18.0);
        }
        let mut text = egui::RichText::new(&n.label);
        if n.def == window_cell {
            text = text.strong();
        }
        let r = ui.selectable_label(sel == path.as_slice(), text);
        if !n.inst.is_empty() {
            ui.weak(&n.inst);
        }
        if r.clicked() {
            *new_sel = Some(path.clone());
        }
    });
    if n.open {
        n.load_children(magic);
        if let Some(kids) = n.children.as_mut() {
            for (i, k) in kids.iter_mut().enumerate() {
                let mut p = path.clone();
                p.push(i);
                tree_row(ui, magic, k, p, sel, window_cell, new_sel);
            }
        }
    }
}

// ---------------------------------------------------------------- DRC manager

/// An area in internal units: left, bottom, right, top.
type Area = [i64; 4];

/// The DRC manager (`drcmgr.tcl`): every design rule error of the cell, by rule. A click on
/// an error shows it in the layout; the list follows the background check.
#[derive(Default)]
pub struct DrcMgr {
    /// window shown (Options ▸ DRC Manager)
    pub show: bool,
    /// rules with the areas of their errors, as `drc listall why`, each area once; without
    /// those ignored, unless they are shown too
    pub rules: Vec<(String, Vec<Area>)>,
    /// the same with those ignored
    all: Vec<(String, Vec<Area>)>,
    /// errors ignored until rMagic is closed: cell, rule, area (none: the whole rule)
    ignored: HashSet<(String, String, Option<Area>)>,
    /// list the ignored ones too
    show_ignored: bool,
    /// the rule explained above the list, and the error if it is one
    explained: Option<(String, Option<Area>)>,
    /// the list being read
    reading: Option<Reading>,
    /// rules whose errors are folded away
    folded: HashSet<String>,
    /// the error shown in the layout: rule, error
    current: Option<(usize, usize)>,
    /// where Next goes on when the error shown is no longer in the list (it was fixed)
    resume: usize,
    /// microns in an internal unit
    scale: f64,
    /// what the list was read for: the cell, and the number of checks finished
    seen: (String, String),
    /// reading the list took long: only Update reads it again
    slow: bool,
    /// the layout was checked again since the list was read
    old: bool,
    /// scroll to the error shown
    reveal: bool,
}

/// A list of errors while it is read, piece by piece, so that the window keeps running.
struct Reading {
    wid: i32,
    /// the next piece, and how many there are (not known at first)
    next: usize,
    of: Option<usize>,
    found: BTreeMap<String, BTreeSet<Area>>,
    spent: Duration,
}

/// Errors read for a frame: the number of pieces, and the rules and areas found.
type Pieces = (usize, Vec<(String, [i32; 4])>);

/// How long a frame may wait for errors to be read.
const READ_TIME: Duration = Duration::from_millis(20);

/// What was chosen in the menu of an error or a rule.
enum DrcAct {
    /// show the error, this many times as much around it
    Zoom(usize, usize, u32),
    Explain(String, Option<Area>),
    /// ignore (true) or stop ignoring an error or a rule
    Ignore(String, Option<Area>, bool),
}

/// A line of the list.
enum DrcRow {
    Rule(usize),
    Error(usize, usize),
}

impl DrcMgr {
    /// Read the errors of the cell in window `wid`, to the end. The box and the selection
    /// stay.
    pub fn refresh(&mut self, magic: &Magic, wid: i32) {
        self.start(wid);
        while self.read_on(magic) {}
    }

    /// Start to read the errors of the cell in window `wid`: [`DrcMgr::read_on`] does it.
    fn start(&mut self, wid: i32) {
        self.reading = Some(Reading {
            wid,
            next: 0,
            of: None,
            found: BTreeMap::new(),
            spent: Duration::ZERO,
        });
    }

    /// Read the list again, whatever it was read for (the window opens).
    pub fn forget(&mut self) {
        self.seen = Default::default();
        self.slow = false;
    }

    /// Read errors for a moment, if a list is being read; true while there are more. The
    /// old list is shown until the new one is complete.
    pub fn read_on(&mut self, magic: &Magic) -> bool {
        let Some(mut now) = self.reading.take() else {
            return false;
        };
        let start = Instant::now();
        let (wid, first) = (now.wid, now.next);
        let pieces = move || -> Option<Pieces> {
            let of = rmg_sys::drc::pieces(wid)?;
            let (mut piece, mut found) = (first, Vec::new());
            while piece < of && (piece == first || start.elapsed() < READ_TIME) {
                found.extend(rmg_sys::drc::errors(wid, piece)?);
                piece += 1;
            }
            Some((piece, found))
        };
        let of = magic.run(move || rmg_sys::drc::pieces(wid)).ok().flatten();
        if now.of.is_some() && of != now.of {
            // the cell grew or shrank: its pieces are others now
            self.start(wid);
            return true;
        }
        let Some((next, found)) = magic.run(pieces).ok().flatten() else {
            self.set_all(Vec::new());
            return false;
        };
        for (why, area) in found {
            now.found
                .entry(why.replace('\n', " "))
                .or_default()
                .insert(area.map(i64::from));
        }
        now.spent += start.elapsed();
        (now.next, now.of) = (next, of);
        if of.is_some_and(|of| next < of) {
            self.reading = Some(now);
            return true;
        }
        self.slow = now.spent > Duration::from_millis(1500);
        self.old = false;
        self.scale = tcl(magic, "cif scale out")
            .trim()
            .parse()
            .ok()
            .filter(|s| *s > 0.0)
            .unwrap_or(1.0);
        self.set_all(
            (now.found.into_iter())
                .map(|(why, areas)| (why, areas.into_iter().collect()))
                .collect(),
        );
        false
    }

    /// A new list of all errors.
    fn set_all(&mut self, all: Vec<(String, Vec<Area>)>) {
        self.all = all;
        self.filter();
    }

    /// Whether an error is ignored: itself or its rule, in this cell.
    fn is_ignored(&self, why: &str, area: Option<&Area>) -> bool {
        let key = |a: Option<Area>| (self.seen.0.clone(), why.to_string(), a);
        self.ignored.contains(&key(None))
            || area.is_some_and(|a| self.ignored.contains(&key(Some(*a))))
    }

    /// The number of errors ignored.
    fn ignored_count(&self) -> usize {
        (self.all.iter())
            .map(|(w, areas)| areas.iter().filter(|a| self.is_ignored(w, Some(a))).count())
            .sum()
    }

    /// List the errors that are not ignored (or all).
    fn filter(&mut self) {
        let rules = (self.all.iter())
            .filter_map(|(why, areas)| {
                let areas: Vec<Area> = (areas.iter())
                    .filter(|a| self.show_ignored || !self.is_ignored(why, Some(a)))
                    .copied()
                    .collect();
                (!areas.is_empty()).then(|| (why.clone(), areas))
            })
            .collect();
        self.set_rules(rules);
    }

    /// Ignore (or stop ignoring) an error, or a whole rule.
    fn ignore(&mut self, why: String, area: Option<Area>, on: bool) {
        let key = (self.seen.0.clone(), why, area);
        if on {
            self.ignored.insert(key);
        } else {
            self.ignored.remove(&key);
        }
        self.filter();
    }

    /// The error shown: its rule and area.
    fn shown(&self) -> Option<(String, Area)> {
        let (r, e) = self.current?;
        let (why, areas) = self.rules.get(r)?;
        Some((why.clone(), *areas.get(e)?))
    }

    /// Explain, or ignore, the error shown (the replay scripts).
    pub fn explain_current(&mut self) {
        self.explained = self.shown().map(|(why, area)| (why, Some(area)));
    }
    /// see [`DrcMgr::explain_current`]
    pub fn ignore_current(&mut self) {
        if let Some((why, area)) = self.shown() {
            self.ignore(why, Some(area), true);
        }
    }

    /// Show another list, and in it the same error as before if it is still there.
    fn set_rules(&mut self, rules: Vec<(String, Vec<Area>)>) {
        let shown = self.current.and_then(|(r, e)| {
            let (why, areas) = self.rules.get(r)?;
            Some((why.clone(), *areas.get(e)?))
        });
        if let Some(c) = self.current {
            self.resume = self.index(c);
        }
        self.rules = rules;
        self.current = shown.and_then(|(why, area)| {
            let r = self.rules.iter().position(|(w, _)| *w == why)?;
            let e = self.rules[r].1.iter().position(|a| *a == area)?;
            Some((r, e))
        });
    }

    /// Keep the list up to date with the window's cell and the number of checks finished;
    /// `busy` is a check in progress. A list that takes long to read waits for Update.
    pub fn follow(&mut self, wid: i32, cell: &str, checks: &str, busy: bool) {
        if !self.show || busy || (self.seen.0 == cell && self.seen.1 == checks) {
            return;
        }
        let same_cell = self.seen.0 == cell;
        self.seen = (cell.to_string(), checks.to_string());
        if !same_cell {
            (self.current, self.resume, self.explained) = (None, 0, None);
            self.set_all(Vec::new());
        }
        if self.slow && same_cell {
            self.old = true;
        } else {
            self.start(wid);
        }
    }

    /// The number of errors.
    pub fn total(&self) -> usize {
        self.rules.iter().map(|r| r.1.len()).sum()
    }

    /// The place of an error in the whole list, from 0.
    fn index(&self, (r, e): (usize, usize)) -> usize {
        self.rules.iter().take(r).map(|r| r.1.len()).sum::<usize>() + e
    }

    /// Show the next or the previous error, of whatever rule, and after the last the first:
    /// the commands to run.
    pub fn step(&mut self, forward: bool) -> Option<String> {
        let n = self.total();
        if n == 0 {
            return None;
        }
        let i = match (self.current, forward) {
            (Some(c), true) => (self.index(c) + 1) % n,
            (Some(c), false) => (self.index(c) + n - 1) % n,
            (None, true) => self.resume % n,
            (None, false) => (self.resume.min(n) + n - 1) % n,
        };
        self.go(i)
    }

    /// Show error `i` of the whole list.
    fn go(&mut self, mut i: usize) -> Option<String> {
        for (r, (why, areas)) in self.rules.iter().enumerate() {
            if i < areas.len() {
                self.folded.remove(why);
                self.current = Some((r, i));
                self.reveal = true;
                if let Some((_, Some(_))) = self.explained {
                    self.explain_current();
                }
                return self.zoom(r, i);
            }
            i -= areas.len();
        }
        None
    }

    /// The commands that put the box around error `e` of rule `r` and zoom to it.
    pub fn zoom(&self, r: usize, e: usize) -> Option<String> {
        self.zoom_by(r, e, 3)
    }

    /// As [`DrcMgr::zoom`], showing `times` the error's size. The layout is drawn once, at
    /// the end: each step on the way can take long in a large one.
    fn zoom_by(&self, r: usize, e: usize, times: u32) -> Option<String> {
        let b = self.rules.get(r)?.1.get(e)?;
        Some(format!(
            "set rmg_u [units list]; magic::updatedisplay suspend; \
             set rmg_c [catch {{units internal noprint; box values {} {} {} {}; \
             findbox zoom; zoom {times}}} rmg_e]; units {{*}}$rmg_u; \
             magic::updatedisplay resume; if {{$rmg_c}} {{error $rmg_e}}",
            b[0], b[1], b[2], b[3]
        ))
    }

    /// The error shown and the number of errors, for the replay scripts.
    pub fn state(&self) -> String {
        let at = self.current.map_or(0, |c| self.index(c) + 1);
        let n = self.ignored_count();
        let ignored = if n > 0 {
            format!(", {n} ignored")
        } else {
            String::new()
        };
        format!("{at} of {}{ignored}", self.total())
    }

    /// The menu of an error (or, without `at`, of a rule).
    fn menu(
        &self,
        ui: &mut egui::Ui,
        why: &str,
        at: Option<(usize, usize, Area)>,
    ) -> Option<DrcAct> {
        let mut act = None;
        let area = at.map(|a| a.2);
        let mut item = |ui: &mut egui::Ui, text: &str, tip: &str, a: DrcAct| {
            if ui.button(text).on_hover_text(tip).clicked() {
                act = Some(a);
                ui.close();
            }
        };
        if let Some((r, e, _)) = at {
            let near = "Zoom to the error, with the box around it";
            item(ui, "Zoom In", near, DrcAct::Zoom(r, e, 3));
            let far = "Zoom to the error, with more of the layout around it";
            item(ui, "Show Surroundings", far, DrcAct::Zoom(r, e, 15));
            ui.separator();
        }
        let tip = "What the rule means and how to fix the error";
        item(ui, "Explain", tip, DrcAct::Explain(why.into(), area));
        if ui.button("Copy").clicked() {
            let place = area.map(|a| format!(" {}", area_text(&a, self.scale)));
            ui.ctx()
                .copy_text(format!("{why}{}", place.unwrap_or_default()));
            ui.close();
        }
        ui.separator();
        let tip = "Take it off this list until rMagic is closed. It stays an error in the layout";
        let rule = self.is_ignored(why, None);
        if let (Some(a), false) = (area, rule) {
            let on = !self.is_ignored(why, Some(&a));
            let text = if on {
                "Ignore This Error"
            } else {
                "Stop Ignoring This Error"
            };
            item(ui, text, tip, DrcAct::Ignore(why.into(), area, on));
        }
        let text = if rule {
            "Stop Ignoring This Rule"
        } else {
            "Ignore This Rule"
        };
        item(ui, text, tip, DrcAct::Ignore(why.into(), None, !rule));
        act
    }

    /// The explanation above the list.
    fn explanation(&mut self, ui: &mut egui::Ui) {
        let Some((why, area)) = self.explained.clone() else {
            return;
        };
        let help = crate::drchelp::explain(&why);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(&why).strong()).wrap());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.small_button("Close").clicked() {
                        self.explained = None;
                    }
                });
            });
            ui.label(help.what);
            if let Some(a) = area {
                ui.label(format!("The mark: {} microns.", area_text(&a, self.scale)));
            }
            ui.label("What usually helps:");
            for f in help.fixes {
                ui.horizontal_wrapped(|ui| {
                    ui.label("•");
                    ui.label(f);
                });
            }
            if let Some(n) = help.name {
                ui.weak(format!("{n} is the rule's name in the process's manual."));
            }
        });
    }

    /// Draw the window contents; returns commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui, wid: i32) -> Vec<String> {
        let mut cmds = Vec::new();
        let n = self.total();
        ui.horizontal(|ui| {
            for (label, forward, tip) in [
                ("< Previous", false, "Show the error before this one"),
                ("Next >", true, "Show the next error in the layout"),
            ] {
                let b = ui.add_enabled(n > 0, egui::Button::new(label));
                if b.on_hover_text(tip).clicked() {
                    cmds.extend(self.step(forward));
                }
            }
            ui.label(match self.current {
                Some(c) => format!("Error {} of {n}", self.index(c) + 1),
                None if n == 1 => "1 error".to_string(),
                None => format!("{n} errors"),
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Save")
                    .on_hover_text("Write the list to drc.out, in the folder rMagic works in")
                    .clicked()
                {
                    cmds.push("magic::drc_save_report".to_string());
                }
                if ui
                    .button("Update")
                    .on_hover_text("Read the errors again")
                    .clicked()
                {
                    self.start(wid);
                }
                let hidden = self.ignored_count();
                if (hidden > 0 || self.show_ignored)
                    && ui
                        .checkbox(&mut self.show_ignored, format!("Show ignored ({hidden})"))
                        .changed()
                {
                    self.filter();
                }
            });
        });
        if let Some(now) = &self.reading {
            let part = 100 * now.next / now.of.unwrap_or(1).max(1);
            ui.weak(format!("Reading the errors: {part} %"));
        } else if self.old {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "The layout was checked again: press Update to read the errors.",
            );
        }
        ui.separator();
        if self.rules.is_empty() {
            if self.reading.is_none() && !self.seen.0.is_empty() {
                ui.label(if self.all.is_empty() {
                    "No design rule errors."
                } else {
                    "No other design rule errors."
                });
            }
            return cmds;
        }
        self.explanation(ui);
        ui.weak(
            "Click an error to show it in the layout; right-click for more. Positions and sizes \
             are in microns.",
        );
        let mut rows = Vec::new();
        for (r, (why, areas)) in self.rules.iter().enumerate() {
            rows.push(DrcRow::Rule(r));
            if !self.folded.contains(why) {
                rows.extend((0..areas.len()).map(|e| DrcRow::Error(r, e)));
            }
        }
        let reveal = std::mem::take(&mut self.reveal)
            .then(|| {
                rows.iter().position(
                    |r| matches!(r, DrcRow::Error(r, e) if Some((*r, *e)) == self.current),
                )
            })
            .flatten();
        let (mut fold, mut pick, mut act) = (None, None, None);
        let height = ui.spacing().interact_size.y;
        let pitch = height + ui.spacing().item_spacing.y;
        egui::ScrollArea::both()
            .auto_shrink(ui.is_sizing_pass())
            .show_rows(ui, height, rows.len(), |ui, range| {
                if let Some(i) = reveal {
                    let y = ui.max_rect().top() + (i as f32 - range.start as f32) * pitch;
                    let row = egui::Rect::from_min_size(
                        egui::pos2(ui.clip_rect().left(), y),
                        egui::vec2(1.0, height),
                    );
                    ui.scroll_to_rect(row, Some(egui::Align::Center));
                }
                for row in rows.get(range).unwrap_or_default() {
                    ui.horizontal(|ui| {
                        ui.set_min_height(height);
                        match *row {
                            DrcRow::Rule(r) => {
                                let (why, areas) = &self.rules[r];
                                let sign = if self.folded.contains(why) {
                                    "+"
                                } else {
                                    "−"
                                };
                                let button = ui.small_button(sign).clicked();
                                let name = egui::Label::new(egui::RichText::new(why).strong())
                                    .selectable(false)
                                    .sense(egui::Sense::click());
                                let name = ui.add(name);
                                if name.clicked() || button {
                                    fold = Some(why.clone());
                                }
                                name.context_menu(|ui| {
                                    act = self.menu(ui, why, None).or(act.take());
                                });
                                ui.weak(areas.len().to_string());
                            }
                            DrcRow::Error(r, e) => {
                                ui.add_space(28.0);
                                let (why, area) = (&self.rules[r].0, self.rules[r].1[e]);
                                let mut text = egui::RichText::new(area_text(&area, self.scale));
                                if self.show_ignored && self.is_ignored(why, Some(&area)) {
                                    text = text.weak().strikethrough();
                                }
                                let on = self.current == Some((r, e));
                                let row = ui.selectable_label(on, text);
                                // (the second click of a double click changes nothing)
                                if row.clicked() && !(on && row.double_clicked()) {
                                    pick = Some((r, e));
                                }
                                if row.secondary_clicked() {
                                    self.current = Some((r, e));
                                }
                                row.context_menu(|ui| {
                                    act = self.menu(ui, why, Some((r, e, area))).or(act.take());
                                });
                            }
                        }
                    });
                }
            });
        if let Some(why) = fold {
            if !self.folded.remove(&why) {
                self.folded.insert(why);
            }
        }
        if let Some((r, e)) = pick {
            self.current = Some((r, e));
            if let Some((_, Some(_))) = self.explained {
                self.explain_current();
            }
            cmds.extend(self.zoom(r, e));
        }
        match act {
            Some(DrcAct::Zoom(r, e, times)) => cmds.extend(self.zoom_by(r, e, times)),
            Some(DrcAct::Explain(why, area)) => self.explained = Some((why, area)),
            Some(DrcAct::Ignore(why, area, on)) => self.ignore(why, area, on),
            None => {}
        }
        cmds
    }
}

/// An area as the list shows it: lower left corner and size, in microns.
fn area_text(a: &Area, scale: f64) -> String {
    let um = |v: i64| {
        let v = (v as f64 * scale * 1000.0).round() / 1000.0;
        format!("{}", if v == 0.0 { 0.0 } else { v })
    };
    format!(
        "at {}, {}   size {} x {}",
        um(a[0]),
        um(a[1]),
        um(a[2] - a[0]),
        um(a[3] - a[1])
    )
}

// ---------------------------------------------------------------- library manager

/// A directory of the library manager.
pub struct LibDir {
    /// directory (as in Magic's path, `$CAD_ROOT` substituted)
    pub dir: String,
    /// cells: file name, cell name, technology
    pub cells: Vec<(String, String, String)>,
    open: bool,
}

/// The library manager (`libmgr.tcl`).
pub struct LibMgr {
    /// window shown (Options ▸ Library Manager)
    pub show: bool,
    /// search path directories and their cells
    pub dirs: Vec<LibDir>,
    /// "Filter": only cells of the current technology
    pub filtered: bool,
    /// selected (directory, cell)
    pub selected: Option<(usize, usize)>,
}

impl Default for LibMgr {
    fn default() -> LibMgr {
        LibMgr {
            show: false,
            dirs: Vec::new(),
            filtered: true,
            selected: None,
        }
    }
}

/// magic::addtolibset: the .mag files of `dir` whose second line is `tech <name>`.
pub fn lib_cells(dir: &Path, tech: Option<&str>) -> Vec<(String, String, String)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "mag"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let mut lines = text.lines();
        if lines.next() != Some("magic") {
            continue;
        }
        let Some(l2) = lines.next() else { continue };
        let tokens: Vec<&str> = l2.split(' ').collect();
        if tokens.len() != 2 || tokens[0] != "tech" {
            continue;
        }
        if tech.is_some_and(|t| t != tokens[1]) {
            continue;
        }
        let tail = f
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let root = f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        out.push((tail, root, tokens[1].to_string()));
    }
    out
}

impl LibMgr {
    /// magic::libmanager update
    pub fn refresh(&mut self, magic: &Magic) {
        let tech = tcl(magic, "tech name").trim().to_string();
        let mut dirs: Vec<String> = tcl_list(magic, "path search");
        dirs.extend(tcl_list(magic, "lmap rmg_i [path cell] {subst $rmg_i}"));
        let mut seen = std::collections::HashSet::new();
        self.dirs = dirs
            .into_iter()
            .filter(|d| seen.insert(d.clone()))
            .enumerate()
            .map(|(i, d)| LibDir {
                cells: lib_cells(Path::new(&d), self.filtered.then_some(tech.as_str())),
                dir: format!("{d}/"),
                open: i == 0,
            })
            .collect();
        self.selected = None;
    }

    /// Draw the window contents; returns commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Vec<String> {
        let mut cmds = Vec::new();
        ui.horizontal(|ui| {
            let cell = self
                .selected
                .and_then(|(d, c)| self.dirs.get(d)?.cells.get(c))
                .map(|c| c.0.clone());
            if ui.button("Load").clicked() {
                if let Some(c) = &cell {
                    cmds.push(format!("load {}", q(c)));
                }
            }
            if ui.button("Place").clicked() {
                if let Some(c) = &cell {
                    cmds.push(format!("getcell {} child 0 0", q(c)));
                }
            }
            // libcallback pick: pick tool, place at 0 0, drag it with the pointer
            // (magic::startselect binds <Motion>; the middle button drops it). Escape takes
            // the new cell away: no pick_mark, it was not in the layout before
            if ui
                .button("Pick")
                .on_hover_text("place, then move with the pointer; middle button drops it")
                .clicked()
            {
                if let Some(c) = &cell {
                    cmds.push(format!(
                        "magic::tool pick; getcell {} child 0 0; magic::startselect %W pick; \
                         set ::rmg::pick_mark {{}}",
                        q(c)
                    ));
                }
            }
            if ui.button("Refresh").clicked() {
                self.refresh(magic);
            }
            if ui.checkbox(&mut self.filtered, "Filter").changed() {
                self.refresh(magic);
            }
        });
        ui.separator();
        egui::ScrollArea::both()
            .auto_shrink(ui.is_sizing_pass())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Cell");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.strong("Technology");
                    });
                });
                for (di, d) in self.dirs.iter_mut().enumerate() {
                    if ui
                        .selectable_label(
                            false,
                            format!("{} {}", if d.open { "−" } else { "+" }, d.dir),
                        )
                        .clicked()
                    {
                        d.open = !d.open;
                    }
                    if d.open {
                        for (ci, c) in d.cells.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let r = ui.selectable_label(self.selected == Some((di, ci)), &c.1);
                                if r.clicked() {
                                    self.selected = Some((di, ci));
                                }
                                if r.double_clicked() {
                                    cmds.push(format!("load {}", q(&c.0)));
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(&c.2);
                                    },
                                );
                            });
                        }
                    }
                }
            });
        cmds
    }
}

// ---------------------------------------------------------------- technology manager

/// The technology manager (wrapper.tcl `maketechmanager` / `techmanager`).
#[derive(Default)]
pub struct TechMgr {
    /// window shown (Options ▸ Tech Manager)
    pub show: bool,
    /// tech name, version, description
    pub name: String,
    version: String,
    description: String,
    /// microns per lambda (CIF output scale × tech scale)
    lambda_out: String,
    lambda_in: String,
    /// internal units per lambda: the two entries (tech lambda 1 / 0)
    units: (String, String),
    tech_lambda: (f64, f64),
    istyle: String,
    ostyle: String,
    extstyle: String,
    drcstyle: String,
    /// menus
    techs: Vec<(String, String)>,
    /// a technology chosen while a layout is open: name and command, to be confirmed
    pending: Option<(String, String)>,
    /// the Open technology file button was pressed
    open_file: bool,
    /// a layout is open (a cell other than the empty first one)
    layout: bool,
    istyles: Vec<String>,
    ostyles: Vec<String>,
    extstyles: Vec<String>,
    drcstyles: Vec<String>,
}

impl TechMgr {
    /// magic::techmanager init + update
    pub fn refresh(&mut self, magic: &Magic) {
        self.istyles = tcl_list(magic, "cif listall istyle");
        self.ostyles = tcl_list(magic, "cif listall ostyle");
        self.extstyles = tcl_list(magic, "extract listall style");
        self.drcstyles = tcl_list(magic, "drc listall style");
        // technologies: *.tech / *.tech27 in the system path; open PDKs under $PDK_ROOT
        self.techs = tcl_list(
            magic,
            // (each folder by itself: on Windows $CAD_ROOT has backslashes, which list and glob
            // commands would drop, and it may hold spaces)
            "set rmg_t {}; foreach rmg_i [path sys] { \
             if {[catch {file normalize [subst -nocommands $rmg_i]} rmg_i]} continue; \
             foreach rmg_f [lsort [glob -nocomplain -directory $rmg_i *.tech *.tech27]] { \
             lappend rmg_t [list [file tail [file rootname $rmg_f]] \
             \"tech load [file tail [file rootname $rmg_f]] -noprompt\"] } }; \
             if {[info exists ::env(CAD_ROOT)]} { foreach rmg_f [lsort [glob -nocomplain \
             -directory [file normalize $::env(CAD_ROOT)] magic/technology/*/*.tech]] { \
             lappend rmg_t [list [file tail [file rootname $rmg_f]] \
             [list tech load $rmg_f -noprompt]] } }; \
             set rmg_d {}; if {[catch {set rmg_d $PDK_ROOT}]} {catch {set rmg_d $::env(PDK_ROOT)}}; \
             if {$rmg_d ne {}} { foreach rmg_i [glob -nocomplain $rmg_d/*] { set rmg_j [file tail $rmg_i]; \
             lappend rmg_t [list $rmg_j \"source $rmg_i/libs.tech/magic/$rmg_j.magicrc\"] } }; \
             lmap rmg_x $rmg_t {join $rmg_x \\t}",
        )
        .into_iter()
        .filter_map(|l| {
            let (a, b) = l.split_once('\t')?;
            Some((a.to_string(), b.to_string()))
        })
        .collect();
        self.update(magic);
    }

    /// magic::techmanager update
    fn update(&mut self, magic: &Magic) {
        let tl = tcl_list(magic, "tech lambda");
        let num = |i: usize| tl.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0);
        self.tech_lambda = (num(0), num(1));
        let tscale = self.tech_lambda.1 / self.tech_lambda.0;
        self.layout = tcl_list(magic, "cellname list allcells")
            .iter()
            .any(|c| c != "(UNNAMED)")
            || !tcl(magic, "cellname list modified").trim().is_empty();
        self.name = tcl(magic, "tech name").trim().to_string();
        let v = tcl_list(magic, "tech version");
        self.version = v.first().cloned().unwrap_or_default();
        self.description = v.get(1).cloned().unwrap_or_default();
        // Magic gives a float: 0.3, not 0.30000001192092896
        let scale = |s: &str| {
            let v = tcl(magic, s).trim().parse::<f64>().unwrap_or(0.0) * tscale;
            (v * 1e6).round() / 1e6
        };
        self.lambda_out = format!("{}", scale("cif scale output"));
        self.lambda_in = format!("{}", scale("cif scale input"));
        self.istyle = tcl(magic, "cif list istyle").trim().to_string();
        self.ostyle = tcl(magic, "cif list ostyle").trim().to_string();
        self.extstyle = tcl(magic, "extract list style").trim().to_string();
        self.drcstyle = tcl(magic, "drc list style").trim().to_string();
        self.units = (
            tl.get(1).cloned().unwrap_or_default(),
            tl.first().cloned().unwrap_or_default(),
        );
    }

    /// The technologies in the menu.
    pub fn tech_names(&self) -> Vec<&str> {
        self.techs.iter().map(|(t, _)| t.as_str()).collect()
    }

    /// Choose technology `name` in the menu: the command to run now, or none when it must be
    /// confirmed first, because a layout is open.
    pub fn choose(&mut self, name: &str) -> Option<String> {
        let t = self.techs.iter().find(|(t, _)| t == name)?.clone();
        if self.layout {
            self.pending = Some(t);
            return None;
        }
        Some(t.1)
    }

    /// Change to the technology file `cmd` loads (Open technology file): as
    /// [`TechMgr::choose`].
    pub fn choose_file(&mut self, name: &str, cmd: &str) -> Option<String> {
        if self.layout {
            self.pending = Some((name.to_string(), cmd.to_string()));
            return None;
        }
        Some(cmd.to_string())
    }

    /// The Open technology file button was pressed.
    pub fn take_open(&mut self) -> bool {
        std::mem::take(&mut self.open_file)
    }

    /// The answer to the question [`TechMgr::choose`] left open.
    pub fn confirm(&mut self, yes: bool) -> Option<String> {
        self.pending.take().filter(|_| yes).map(|(_, c)| c)
    }

    /// magic::techparseunits: the `scalegrid` command for the two entries.
    pub fn techparseunits(&self) -> Option<String> {
        let t0: f64 = self.units.0.trim().parse().ok()?;
        let t1: f64 = self.units.1.trim().parse().ok()?;
        let newval0 = t0 * self.tech_lambda.0;
        let newval1 = t1 * self.tech_lambda.1;
        Some(format!("scalegrid {newval1} {newval0}"))
    }

    /// Draw the window contents; returns commands to run (the app calls `refresh` after).
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut cmds = Vec::new();
        let mut chosen = None;
        let red = crate::theme::ink(ui, 205, 0, 0);
        let blue = crate::theme::ink(ui, 0, 0, 205);
        ui.horizontal(|ui| {
            ui.label("Technology: ");
            ui.menu_button(egui::RichText::new(&self.name).color(red), |ui| {
                for (t, _) in &self.techs {
                    if ui.button(t).clicked() {
                        chosen = Some(t.clone());
                        ui.close();
                    }
                }
                if self.techs.is_empty() {
                    ui.weak("no technology files found");
                }
            });
            ui.colored_label(blue, format!("(version {})", self.version));
        });
        if ui
            .button("Open technology file...")
            .on_hover_text("Use a Magic technology file (.tech) that is not in the list")
            .clicked()
        {
            self.open_file = true;
        }
        if let Some(t) = chosen {
            cmds.extend(self.choose(&t));
        }
        if let Some((t, _)) = &self.pending {
            let t = t.clone();
            ui.label(format!(
                "Change to {t}? The open layout was drawn in {}.\nIts shapes may disappear or change layer. Save it first.",
                self.name
            ));
            ui.horizontal(|ui| {
                if ui.button(format!("Change to {t}")).clicked() {
                    cmds.extend(self.confirm(true));
                }
                if ui.button("Cancel").clicked() {
                    self.confirm(false);
                }
            });
        }
        ui.colored_label(crate::theme::ink(ui, 139, 71, 38), &self.description);
        ui.separator();
        egui::Grid::new("techmgr").num_columns(2).show(ui, |ui| {
            ui.label("Microns per lambda (CIF): ");
            ui.colored_label(blue, &self.lambda_out);
            ui.end_row();
            ui.label("Internal units per lambda: ");
            ui.horizontal(|ui| {
                let a = ui.add(egui::TextEdit::singleline(&mut self.units.0).desired_width(30.0));
                ui.label(" / ");
                let b = ui.add(egui::TextEdit::singleline(&mut self.units.1).desired_width(30.0));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (a.lost_focus() || b.lost_focus()) && enter {
                    cmds.extend(self.techparseunits());
                }
            });
            ui.end_row();
            let mut style_row =
                |ui: &mut egui::Ui, label: &str, cur: &str, all: &[String], cmd: &str| {
                    ui.label(label);
                    ui.menu_button(egui::RichText::new(cur).color(blue), |ui| {
                        for s in all {
                            if ui.button(s).clicked() {
                                cmds.push(format!("{cmd} {}", q(s)));
                                ui.close();
                            }
                        }
                    });
                    ui.end_row();
                };
            style_row(
                ui,
                "CIF input style: ",
                &self.istyle,
                &self.istyles,
                "cif istyle",
            );
            ui.label("    Microns/lambda=");
            ui.colored_label(red, &self.lambda_in);
            ui.end_row();
            style_row(
                ui,
                "CIF output style: ",
                &self.ostyle,
                &self.ostyles,
                "cif ostyle",
            );
            ui.label("    Microns/lambda=");
            ui.colored_label(red, &self.lambda_out);
            ui.end_row();
            style_row(
                ui,
                "Extract style: ",
                &self.extstyle,
                &self.extstyles,
                "extract style",
            );
            style_row(
                ui,
                "DRC style: ",
                &self.drcstyle,
                &self.drcstyles,
                "drc style",
            );
        });
        cmds
    }
}

// ---------------------------------------------------------------- text helper

const JUSTS: [&str; 10] = [
    "default", "N", "NE", "E", "SE", "S", "SW", "W", "NW", "center",
];

/// The label form of the text helper (`texthelper.tcl`); also its `textdefaults`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelForm {
    /// text string
    pub text: String,
    /// font ("default" or a name from `setlabel fontlist`)
    pub font: String,
    /// size (um)
    pub size: String,
    /// justification (JUSTS)
    pub just: String,
    /// rotation
    pub rotate: String,
    /// offset from reference ("x y")
    pub offset: String,
    /// attach to layer
    pub layer: String,
    /// "default" layer
    pub dflt: bool,
    /// sticky
    pub sticky: bool,
    /// port enabled, port index
    pub port: bool,
    /// port index
    pub port_index: String,
}

impl Default for LabelForm {
    fn default() -> LabelForm {
        LabelForm {
            text: String::new(),
            font: "FreeSans".into(),
            size: "1".into(),
            just: "center".into(),
            rotate: "0".into(),
            offset: "0 0".into(),
            layer: String::new(),
            dflt: true,
            sticky: false,
            port: false,
            port_index: String::new(),
        }
    }
}

impl LabelForm {
    /// magic::make_new_label: the commands for a new label (empty text: none).
    pub fn make_new_label(&self) -> Vec<String> {
        let t = &self.text;
        if t.is_empty() {
            return Vec::new();
        }
        let mut cmds = Vec::new();
        if self.font.is_empty() || self.font == "default" {
            return vec![format!("label {} {}", q(t), self.just)];
        }
        let size = if self.size.is_empty() || self.size == "0" {
            "1"
        } else {
            &self.size
        };
        let rot = if self.rotate.is_empty() {
            "0"
        } else {
            &self.rotate
        };
        let off = if self.offset.is_empty() {
            "0 0"
        } else {
            &self.offset
        };
        let font = q(&self.font);
        if self.dflt || self.layer.is_empty() {
            if self.just == "default" {
                cmds.push(format!("label {} {font} {size}um {rot} {off}", q(t)));
            } else {
                cmds.push(format!(
                    "label {} {font} {size}um {rot} {off} {}",
                    q(t),
                    self.just
                ));
            }
        } else {
            let layer = if self.sticky {
                format!("-{}", self.layer)
            } else {
                self.layer.clone()
            };
            let just = if self.just == "default" {
                "center"
            } else {
                &self.just
            };
            cmds.push(format!(
                "label {} {font} {size}um {rot} {off} {just} {layer}",
                q(t)
            ));
        }
        if self.port && !self.port_index.is_empty() {
            cmds.push(format!("port make {}", self.port_index));
        } else {
            cmds.push("port remove".into());
        }
        cmds
    }

    /// magic::change_label: the commands to change the selected label(s).
    pub fn change_label(&self) -> Vec<String> {
        let mut c = vec!["set rmg_u [units]; units microns".to_string()];
        if !self.text.is_empty() {
            c.push(format!("setlabel text {}", q(&self.text)));
        }
        if !self.font.is_empty() {
            c.push(if self.font == "default" {
                "setlabel font -1".into()
            } else {
                format!("setlabel font {}", q(&self.font))
            });
        }
        if !self.just.is_empty() {
            c.push(if self.just == "default" {
                "setlabel justify -1".into()
            } else {
                format!("setlabel justify {}", self.just)
            });
        }
        if !self.size.is_empty() {
            c.push(format!("setlabel size {}", self.size));
        }
        if !self.offset.is_empty() {
            c.push(format!("setlabel offset {}", self.offset));
        }
        if !self.rotate.is_empty() {
            c.push(format!("setlabel rotate {}", self.rotate));
        }
        if !self.layer.is_empty() {
            c.push(format!("setlabel layer {}", self.layer));
        }
        c.push(format!("setlabel sticky {}", u8::from(self.sticky)));
        if self.port && !self.port_index.is_empty() {
            c.push(format!(
                "if {{[port exists] == 0}} {{port make {0}}} else {{port index {0}}}",
                self.port_index
            ));
        } else {
            c.push("if {[port exists] == 1} {port remove}".into());
        }
        c.push("units {*}$rmg_u".into());
        c
    }
}

/// The text helper (`texthelper.tcl`).
#[derive(Default)]
pub struct TextHelper {
    /// window shown (Edit ▸ Text ...)
    pub show: bool,
    /// the form
    pub form: LabelForm,
    /// textdefaults (kept between new labels)
    defaults: LabelForm,
    /// number of selected labels in the edit cell (0: new label)
    pub selected: usize,
    fonts: Vec<String>,
    /// last `what -list` seen (to follow the selection, as Tk's `tag select`)
    last_what: String,
}

impl TextHelper {
    /// magic::update_texthelper: follow the selection (call when shown, and after
    /// commands).
    pub fn refresh(&mut self, magic: &Magic) {
        if self.fonts.is_empty() {
            self.fonts = tcl_list(magic, "setlabel fontlist");
        }
        let what = tcl(magic, "what -list");
        if what == self.last_what && !self.last_what.is_empty() {
            return;
        }
        self.last_what = what;
        // labels selected in the edit cell (no cell name)
        self.selected = tcl(
            magic,
            "set rmg_n 0; foreach rmg_s [lindex [what -list] 1] { if {[lindex $rmg_s 2] eq {}} {incr rmg_n} }; set rmg_n",
        )
        .trim()
        .parse()
        .unwrap_or(0);
        if self.selected == 0 {
            let port = tcl(magic, "port last").trim().parse::<i64>().unwrap_or(-1) + 1;
            self.form = LabelForm {
                port_index: port.to_string(),
                ..self.defaults.clone()
            };
        } else {
            self.analyze_labels(magic);
        }
    }

    /// magic::analyze_labels
    fn analyze_labels(&mut self, magic: &Magic) {
        let first = |s: &str| {
            tcl(
                magic,
                &format!("set rmg_u [units]; units microns; set rmg_v [lindex [{s}] 0]; units {{*}}$rmg_u; set rmg_v"),
            )
        };
        let just = first("setlabel justify");
        let just = match just.as_str() {
            "NORTH" => "N",
            "SOUTH" => "S",
            "EAST" => "E",
            "WEST" => "W",
            "NORTHEAST" => "NE",
            "NORTHWEST" => "NW",
            "SOUTHEAST" => "SE",
            "SOUTHWEST" => "SW",
            "CENTER" => "center",
            o => o,
        }
        .to_string();
        let isport = first("port exists") == "1";
        let layer = first("setlabel layer");
        self.form = LabelForm {
            text: first("setlabel text"),
            font: first("setlabel font"),
            size: first("setlabel size"),
            just,
            rotate: first("setlabel rotate"),
            offset: tcl(
                magic,
                "set rmg_u [units]; units microns; set rmg_v [join [lindex [setlabel offset] 0]]; units {*}$rmg_u; set rmg_v",
            ),
            dflt: layer.is_empty(),
            layer,
            sticky: first("setlabel sticky") == "1",
            port: isport,
            port_index: if isport { first("port index") } else { String::new() },
        };
    }

    /// Draw the window contents; returns commands and whether to close.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> (Vec<String>, bool) {
        let mut cmds = Vec::new();
        let mut close = false;
        ui.strong(match self.selected {
            0 => "New label: ",
            1 => "Selected label: ",
            _ => "Selected labels: ",
        });
        let f = &mut self.form;
        egui::Grid::new("texthelper").num_columns(2).show(ui, |ui| {
            ui.label("Text string: ");
            ui.text_edit_singleline(&mut f.text);
            ui.end_row();
            ui.label("Font: ");
            egui::ComboBox::from_id_salt("th-font")
                .selected_text(f.font.clone())
                .show_ui(ui, |ui| {
                    for name in
                        std::iter::once("default".to_string()).chain(self.fonts.iter().cloned())
                    {
                        ui.selectable_value(&mut f.font, name.clone(), name);
                    }
                });
            ui.end_row();
            ui.label("Size (um): ");
            ui.text_edit_singleline(&mut f.size);
            ui.end_row();
            ui.label("Justification: ");
            egui::ComboBox::from_id_salt("th-just")
                .selected_text(f.just.clone())
                .show_ui(ui, |ui| {
                    for j in JUSTS {
                        ui.selectable_value(&mut f.just, j.to_string(), j);
                    }
                });
            ui.end_row();
            ui.label("Rotation: ");
            ui.text_edit_singleline(&mut f.rotate);
            ui.end_row();
            ui.label("Offset from reference: ");
            ui.text_edit_singleline(&mut f.offset);
            ui.end_row();
            ui.label("Attach to layer: ");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut f.layer).desired_width(90.0));
                if ui.checkbox(&mut f.dflt, "default").changed() && f.dflt {
                    f.layer.clear();
                }
                ui.checkbox(&mut f.sticky, "sticky");
            });
            ui.end_row();
            ui.label("Port: ");
            ui.horizontal(|ui| {
                if ui.checkbox(&mut f.port, "enable").changed() && f.port {
                    let last = tcl(magic, "port last").trim().parse::<i64>().unwrap_or(-1);
                    f.port_index = (last + 1).to_string();
                }
                ui.add_enabled(
                    f.port,
                    egui::TextEdit::singleline(&mut f.port_index).desired_width(50.0),
                );
            });
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            let mut apply = false;
            if ui.button("Okay").clicked() {
                apply = true;
                close = true;
            }
            if ui.button("Apply").clicked() {
                apply = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
            if apply {
                if self.selected == 0 {
                    // textdefaults remember the form for the next new label
                    self.defaults = LabelForm {
                        port: false,
                        port_index: String::new(),
                        ..self.form.clone()
                    };
                    cmds = self.form.make_new_label();
                } else {
                    cmds = self.form.change_label();
                }
                self.last_what.clear(); // re-read the selection after the change
            }
        });
        (cmds, close)
    }
}

// ---------------------------------------------------------------- reorder layers

/// The Layer Manager (Layers ▸ Layer Manager): replaces Magic's reorder dialog
/// (`reorderLayers.tcl`: order, presets) and adds a layer table in the manner of
/// Virtuoso's layer panel: per layer **V** (visible in the layout window: `see` /
/// `see no`) and **E** (editable: `tech unlock` / `tech lock`), all / none buttons, a
/// filter and an *active* layer (located in the table and the palette; Paint / Erase put
/// it into the box).
#[derive(Default)]
pub struct LayerMgr {
    /// window shown
    pub show: bool,
    /// the order being edited (Apply order → the palette)
    pub order: Vec<String>,
    selected: Option<usize>,
    filter: String,
    /// presets from `./<tech>_toolbars.tcl`
    presets: Vec<String>,
    preset: String,
    /// the active layer
    pub active: Option<String>,
    /// per layer: plane name, visible (None: unknown), locked
    info: HashMap<String, (String, Option<bool>, bool)>,
    /// scroll the table to this row next frame
    scroll_to: Option<usize>,
    /// the order chosen in Sort:
    sort: ListSort,
    /// the layers in use when last looked up (Sort: used), and when to look again
    used: Option<Vec<String>>,
    used_next: Option<Instant>,
    /// frames until the visibility / lock state is read again (it also changes from the
    /// console, keys and the palette)
    refresh_in: u32,
}

/// The Layer Manager's list order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListSort {
    /// all layers in Magic's order (the tech file's)
    #[default]
    Tech,
    /// by name A to Z
    AZ,
    /// by name Z to A
    ZA,
    /// only the layers on metal planes (with their vias), in Magic's order
    Metal,
    /// only the layers the open layout uses, with its subcells, in Magic's order
    Used,
}

impl ListSort {
    fn label(self) -> &'static str {
        match self {
            ListSort::Tech => "All layers (tech order)",
            ListSort::AZ => "A–Z",
            ListSort::ZA => "Z–A",
            ListSort::Metal => "Metal only",
            ListSort::Used => "Used in this layout",
        }
    }
}

/// Keep the layers whose plane is a metal plane (`metal1`, `metal2`, ...), grouped by plane
/// (each metal with the vias that live on it), Magic's order within a plane. `plane_of`
/// gives a layer's plane (number, name).
pub fn metal_only(names: &[String], plane_of: &dyn Fn(&str) -> (i32, String)) -> Vec<String> {
    let mut v: Vec<(i32, &String)> = names
        .iter()
        .map(|n| (plane_of(n), n))
        .filter(|((_, p), _)| p.to_lowercase().starts_with("metal"))
        .map(|((i, _), n)| (i, n))
        .collect();
    v.sort_by_key(|(i, _)| *i); // stable: Magic's order within a plane
    v.into_iter().map(|(_, n)| n.clone()).collect()
}

/// errors, labels and subcell: shown and hidden like layers, but not lockable or paintable.
fn special(name: &str) -> bool {
    matches!(name, "errors" | "labels" | "subcell")
}

/// The command that shows or hides `name` in the layout window (`see`).
pub fn see_command(name: &str, visible: bool) -> String {
    format!("see {}{}", if visible { "" } else { "no " }, q(name))
}

/// The command that makes `name` editable or not (`tech unlock` / `tech lock`).
pub fn edit_command(name: &str, editable: bool) -> String {
    format!(
        "tech {} {}",
        if editable { "unlock" } else { "lock" },
        q(name)
    )
}

/// Every row of the table, in Magic's order.
const ALL_LAYERS: &str = "concat {errors labels subcell} [tech layer *]";

/// All / none visible (AV / NV) and editable (AE / NE).
pub const ALL_VISIBLE: &str = "see *; see labels; see subcell; see errors";
/// See [`ALL_VISIBLE`].
pub const NONE_VISIBLE: &str = "see no *; see no labels; see no subcell; see no errors";
/// See [`ALL_VISIBLE`].
pub const ALL_EDITABLE: &str = "tech unlock *";
/// See [`ALL_VISIBLE`].
pub const NONE_EDITABLE: &str = "tech lock *";

impl LayerMgr {
    /// Open with the palette's current order.
    pub fn open(&mut self, magic: &Magic, order: Vec<String>, wid: i32) {
        self.order = order;
        self.show = true;
        self.selected = None;
        self.used = None;
        // reorderToolbar_getToolbarPresets: the variables the presets file defines
        self.presets = tcl_list(
            magic,
            "set rmg_f ./[tech name]_toolbars.tcl; if {[file exists $rmg_f]} { \
             set rmg_old [info vars]; source $rmg_f; \
             lmap rmg_v [info vars] {if {$rmg_v in $rmg_old || $rmg_v eq {rmg_old}} continue; set rmg_v} \
             } else { list default_toolbar }",
        );
        if self.preset.is_empty() {
            self.preset = self.presets.first().cloned().unwrap_or_default();
        }
        self.refresh(magic, wid);
    }

    /// Read each layer's plane, visibility in window `wid` and lock state from Magic.
    /// With Sort: used, look up the layers in use too.
    pub fn refresh(&mut self, magic: &Magic, wid: i32) {
        self.used_next = None;
        self.reread(magic, wid);
    }

    /// Sort: used: look up the layers in use, and change the list if they changed (the
    /// rows the user moved or removed stay so until then).
    fn find_used(&mut self, magic: &Magic, wid: i32) {
        let start = Instant::now();
        if self.used_next.is_some_and(|t| start < t) {
            return;
        }
        let all = tcl_list(magic, ALL_LAYERS);
        let names = all.clone();
        let found = magic
            .run(move || rmg_driver::layers_used(wid, &names))
            .ok()
            .flatten();
        // a big layout takes longer: spend at most 2 % of the time on it
        self.used_next = Some(Instant::now() + start.elapsed() * 50);
        let Some(found) = found else { return };
        let used: Vec<String> = all
            .into_iter()
            .zip(found)
            .filter_map(|(n, u)| u.then_some(n))
            .collect();
        if self.used.as_ref() != Some(&used) {
            let row = self.selected.and_then(|i| self.order.get(i)).cloned();
            self.selected = row.and_then(|r| used.iter().position(|n| *n == r));
            self.order.clone_from(&used);
            self.used = Some(used);
        }
    }

    fn reread(&mut self, magic: &Magic, wid: i32) {
        if self.sort == ListSort::Used {
            self.find_used(magic, wid);
        }
        let names = self.order.clone();
        let planes_vis = magic
            .run(move || {
                let vis = rmg_driver::layers_visible(wid, &names);
                let planes: Vec<String> = names
                    .iter()
                    .map(|n| {
                        rmg_driver::layer_plane(n)
                            .map(|(_, p, _)| p)
                            .unwrap_or_default()
                    })
                    .collect();
                (names, planes, vis)
            })
            .ok();
        let locked = tcl_list(magic, "tech locked");
        self.info.clear();
        if let Some((names, planes, vis)) = planes_vis {
            for ((n, p), v) in names.into_iter().zip(planes).zip(vis) {
                let l = locked.contains(&n);
                self.info.insert(n, (p, v, l));
            }
        }
        self.refresh_in = 20;
    }

    /// Move the selected layer by `d` places.
    pub fn shift(&mut self, d: i64) {
        if let Some(i) = self.selected {
            let j = (i as i64 + d).clamp(0, self.order.len() as i64 - 1) as usize;
            self.order.swap(i, j);
            self.selected = Some(j);
        }
    }

    /// Set the list to `sort`: all layers in Magic's order, A–Z, Z–A, metal only,
    /// or the ones in use.
    pub fn apply_sort(&mut self, magic: &Magic, wid: i32, sort: ListSort) {
        self.sort = sort;
        self.used = None;
        let all = tcl_list(magic, ALL_LAYERS);
        self.order = match sort {
            ListSort::Used => Vec::new(), // refresh fills it
            ListSort::Tech => all,
            ListSort::AZ | ListSort::ZA => {
                let names: Vec<&str> = all.iter().map(String::as_str).collect();
                let ps = if sort == ListSort::AZ {
                    crate::palette::Sort::AZ
                } else {
                    crate::palette::Sort::ZA
                };
                crate::palette::sorted_names(&names, ps)
            }
            ListSort::Metal => {
                let names = all.clone();
                let planes: Vec<(i32, String)> = magic
                    .run(move || {
                        names
                            .iter()
                            .map(|n| {
                                rmg_driver::layer_plane(n)
                                    .map(|(i, p, _)| (i, p))
                                    .unwrap_or((-1, String::new()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let map: HashMap<&str, (i32, String)> =
                    all.iter().map(String::as_str).zip(planes).collect();
                metal_only(&all, &|n| {
                    map.get(n).cloned().unwrap_or((-1, String::new()))
                })
            }
        };
        self.selected = None;
        self.refresh(magic, wid);
    }

    /// A layer's state as last read: (plane, visible, locked).
    pub fn state(&self, name: &str) -> Option<(String, Option<bool>, bool)> {
        self.info.get(name).cloned()
    }

    /// Draw the window contents; returns the commands to run in the layout window and an
    /// order to apply to the palette. `icon` gives a layer's palette icon.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        magic: &Magic,
        wid: i32,
        icon: &dyn Fn(&str) -> Option<egui::TextureId>,
    ) -> (Vec<String>, Option<Vec<String>>) {
        let mut cmds = Vec::new();
        let mut apply = None;
        if self.refresh_in == 0 {
            self.reread(magic, wid);
        } else {
            self.refresh_in -= 1;
            ui.ctx().request_repaint();
        }
        // active layer: locate it, paint / erase it in the box
        ui.horizontal(|ui| {
            ui.label("Active:");
            let shown = self.active.clone().unwrap_or_else(|| "(none)".into());
            egui::ComboBox::from_id_salt("layer-active")
                .selected_text(shown)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for (i, l) in self.order.iter().enumerate() {
                        if ui
                            .selectable_label(self.active.as_deref() == Some(l.as_str()), l)
                            .clicked()
                        {
                            self.active = Some(l.clone());
                            self.selected = Some(i);
                            self.scroll_to = Some(i);
                        }
                    }
                });
            let paintable = self.active.as_deref().is_some_and(|a| !special(a));
            let a = self.active.clone().unwrap_or_default();
            if ui
                .add_enabled(paintable, egui::Button::new("Paint"))
                .on_hover_text("paint the active layer into the box")
                .clicked()
            {
                cmds.push(format!("paint {}", q(&a)));
            }
            if ui
                .add_enabled(paintable, egui::Button::new("Erase"))
                .on_hover_text("erase the active layer in the box")
                .clicked()
            {
                cmds.push(format!("erase {}", q(&a)));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(140.0));
            ui.separator();
            for (label, c, tip) in [
                ("AV", ALL_VISIBLE, "all layers visible"),
                ("NV", NONE_VISIBLE, "no layer visible"),
                ("AE", ALL_EDITABLE, "all layers editable (tech unlock *)"),
                ("NE", NONE_EDITABLE, "no layer editable (tech lock *)"),
            ] {
                if ui.small_button(label).on_hover_text(tip).clicked() {
                    cmds.push(c.to_string());
                }
            }
        });
        // order (the former reorder dialog): one Sort: drop-down
        let mut pick: Option<Result<ListSort, i64>> = None; // a sort, or a move (-1 up, 1 down, 0 remove)
        ui.horizontal(|ui| {
            ui.label("Sort:");
            egui::ComboBox::from_id_salt("layer-sort")
                .selected_text(self.sort.label())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for s in [
                        ListSort::Tech,
                        ListSort::AZ,
                        ListSort::ZA,
                        ListSort::Metal,
                        ListSort::Used,
                    ] {
                        if ui.selectable_label(self.sort == s, s.label()).clicked() {
                            pick = Some(Ok(s));
                        }
                    }
                    ui.separator();
                    let has_sel = self.selected.is_some();
                    for (label, d) in [("Move up", -1), ("Move down", 1), ("Remove", 0)] {
                        if ui
                            .add_enabled(has_sel, egui::Button::new(label).frame(false))
                            .on_disabled_hover_text("select a row first")
                            .clicked()
                        {
                            pick = Some(Err(d));
                        }
                    }
                });
        });
        match pick {
            Some(Ok(sort)) => self.apply_sort(magic, wid, sort),
            Some(Err(0)) => {
                if let Some(i) = self.selected.take() {
                    if i < self.order.len() {
                        self.order.remove(i);
                    }
                }
            }
            Some(Err(d)) => self.shift(d),
            None => {}
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("reorder-preset")
                .selected_text(self.preset.clone())
                .show_ui(ui, |ui| {
                    for p in &self.presets {
                        ui.selectable_value(&mut self.preset, p.clone(), p);
                    }
                });
            if ui.button("Load preset").clicked() {
                let list = tcl_list(
                    magic,
                    &format!(
                        "set rmg_f ./[tech name]_toolbars.tcl; if {{[file exists $rmg_f]}} {{source $rmg_f; set {} }} else {{concat {{errors labels subcell}} [tech layer *]}}",
                        q(&self.preset)
                    ),
                );
                if !list.is_empty() {
                    self.sort = ListSort::Tech;
                    self.order = list.join(" ").split_whitespace().map(String::from).collect();
                    self.refresh(magic, wid);
                }
            }
            if ui
                .button("Apply order")
                .on_hover_text("use this order in the Layers panel")
                .clicked()
            {
                apply = Some(self.order.clone());
            }
        });
        ui.separator();
        if self.sort == ListSort::Used && self.order.is_empty() {
            ui.weak("This layout uses no layers yet.");
        }
        let filter = self.filter.to_lowercase();
        let scroll_to = self.scroll_to.take();
        egui::ScrollArea::vertical()
            .auto_shrink(ui.is_sizing_pass())
            .show(ui, |ui| {
                egui::Grid::new("layer-table")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        ui.label("");
                        ui.strong("Layer");
                        ui.strong("Plane");
                        ui.strong("V").on_hover_text("visible in the layout window");
                        ui.strong("E").on_hover_text("editable (unlocked)");
                        ui.end_row();
                        for (i, l) in self.order.iter().enumerate() {
                            if !filter.is_empty() && !l.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let (plane, vis, locked) =
                                self.info.get(l).cloned().unwrap_or_default();
                            match icon(l) {
                                Some(t) => {
                                    ui.add(egui::Image::new((t, egui::vec2(16.0, 16.0))));
                                }
                                None => {
                                    ui.label("");
                                }
                            }
                            let is_active = self.active.as_deref() == Some(l.as_str());
                            let mut text = egui::RichText::new(l);
                            if is_active {
                                text = text.strong();
                            }
                            let r =
                                ui.selectable_label(self.selected == Some(i) || is_active, text);
                            if r.clicked() {
                                self.selected = Some(i);
                            }
                            if r.double_clicked() {
                                self.active = Some(l.clone());
                            }
                            if scroll_to == Some(i) {
                                r.scroll_to_me(Some(egui::Align::Center));
                            }
                            let r = r.on_hover_text("click: select · double-click: make active");
                            let _ = r;
                            ui.weak(if special(l) { "—" } else { plane.as_str() });
                            let mut v = vis.unwrap_or(false);
                            if ui
                                .add_enabled(vis.is_some(), egui::Checkbox::without_text(&mut v))
                                .changed()
                            {
                                cmds.push(see_command(l, v));
                            }
                            let mut e = !locked;
                            if ui
                                .add_enabled(!special(l), egui::Checkbox::without_text(&mut e))
                                .changed()
                            {
                                cmds.push(edit_command(l, e));
                            }
                            ui.end_row();
                        }
                    });
            });
        if !cmds.is_empty() {
            // read the new state after the commands ran (next frame)
            self.refresh_in = 0;
        }
        (cmds, apply)
    }
}

// ---------------------------------------------------------------- all managers

/// The procs of `drcmgr.tcl` that need no Tk (`drc_save_report`, `drc_load_report`):
/// Magic's own code, defined from the file at start-up (wrapper.tcl is not loaded).
pub fn install_procs(magic: &Magic) {
    // they call wrapper.tcl's suspendall/resumeall (pause redisplay of all wrapper
    // windows): no-ops when the Tk wrapper is not loaded
    let _ = magic.ask(
        "if {[info commands magic::suspendall] eq {}} { \
         proc magic::suspendall {} {}; proc magic::resumeall {} {} }",
    );
    let _ = magic.ask(
        "set rmg_f [file join $CAD_ROOT magic tcl drcmgr.tcl]; \
         if {[file exists $rmg_f]} { set rmg_c [open $rmg_f]; set rmg_t [read $rmg_c]; close $rmg_c; \
         set rmg_i [string first \"(if Tk version 8.5)\" $rmg_t]; \
         if {$rmg_i > 0} { set rmg_i [string first \\n $rmg_t $rmg_i]; namespace eval :: [string range $rmg_t $rmg_i end] } }",
    );
}

/// The managers, and which refresh a command triggers (Magic's `tag` hooks set by the Tk
/// scripts: load/getcell → cell manager; addpath/path/save/writeall → library manager;
/// select → text helper and cell manager).
#[derive(Default)]
pub struct Managers {
    /// cell manager
    pub cell: CellMgr,
    /// DRC manager
    pub drc: DrcMgr,
    /// library manager
    pub lib: LibMgr,
    /// technology manager
    pub tech: TechMgr,
    /// text helper
    pub text: TextHelper,
    /// layer manager (formerly the reorder dialog)
    pub layers: LayerMgr,
}

impl Managers {
    /// After `cmd` ran: refresh what Magic's tag hooks would refresh.
    pub fn after_command(&mut self, magic: &Magic, cmd: &str) {
        let words: Vec<&str> = cmd
            .split(';')
            .filter_map(|c| c.split_whitespace().next())
            .map(|w| w.trim_start_matches("magic::"))
            .collect();
        let any = |list: &[&str]| words.iter().any(|w| list.contains(w));
        if self.cell.show && any(&["load", "getcell", "edit", "delete", "undo", "redo"]) {
            self.cell.refresh(magic);
        }
        if self.lib.show && any(&["addpath", "path", "save", "writeall"]) {
            self.lib.refresh(magic);
        }
        if self.tech.show && any(&["tech", "cif", "extract", "drc", "scalegrid", "source"]) {
            self.tech.refresh(magic);
        }
        if self.text.show {
            self.text.refresh(magic);
        }
        if self.cell.show {
            self.cell.follow_selection(magic);
        }
    }

    /// After input in a layout window (macros may select, load, edit...).
    pub fn after_input(&mut self, magic: &Magic) {
        if self.text.show {
            self.text.refresh(magic);
        }
        if self.cell.show {
            self.cell.follow_selection(magic);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_label_commands_match_texthelper_tcl() {
        let mut f = LabelForm {
            text: "VDD".into(),
            ..Default::default()
        };
        assert_eq!(
            f.make_new_label(),
            ["label VDD FreeSans 1um 0 0 0 center", "port remove"]
        );
        f.font = "default".into();
        f.just = "N".into();
        assert_eq!(f.make_new_label(), ["label VDD N"]);
        f.font = "FreeSerif".into();
        f.dflt = false;
        f.layer = "metal1".into();
        f.sticky = true;
        f.port = true;
        f.port_index = "3".into();
        assert_eq!(
            f.make_new_label(),
            ["label VDD FreeSerif 1um 0 0 0 N -metal1", "port make 3"]
        );
        f.text.clear();
        assert!(f.make_new_label().is_empty());
    }

    #[test]
    fn change_label_commands() {
        let f = LabelForm {
            text: "a b".into(),
            font: "default".into(),
            just: "default".into(),
            ..Default::default()
        };
        let c = f.change_label();
        assert!(c.contains(&"setlabel text {a b}".to_string()));
        assert!(c.contains(&"setlabel font -1".to_string()));
        assert!(c.contains(&"setlabel justify -1".to_string()));
        assert_eq!(c.last().map(String::as_str), Some("units {*}$rmg_u"));
    }

    #[test]
    fn metal_only_keeps_metals_and_vias() {
        let names: Vec<String> = [
            "errors",
            "ndiffusion",
            "pcontact",
            "metal1",
            "m2contact",
            "metal2",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let plane = |n: &str| {
            let (i, p) = match n {
                "ndiffusion" | "pcontact" => (2, "active"),
                "metal1" | "m2contact" => (3, "metal1"),
                "metal2" => (4, "metal2"),
                _ => (-1, ""),
            };
            (i, p.to_string())
        };
        // grouped by plane even when the tech file lists all metals first
        let n2: Vec<String> = ["metal1", "metal2", "m2contact"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(metal_only(&n2, &plane), ["metal1", "m2contact", "metal2"]);
        assert_eq!(
            metal_only(&names, &plane),
            ["metal1", "m2contact", "metal2"]
        );
    }

    #[test]
    fn drc_steps_through_every_rule() {
        let list = |rules: &[(&str, &[Area])]| -> Vec<(String, Vec<Area>)> {
            rules
                .iter()
                .map(|(w, a)| (w.to_string(), a.to_vec()))
                .collect()
        };
        let (a, b, c) = ([0, 0, 1, 1], [5, 0, 6, 1], [9, 9, 12, 10]);
        let mut d = DrcMgr::default();
        assert_eq!(d.step(true), None, "no errors");
        d.set_rules(list(&[("space", &[a, b]), ("width", &[c])]));
        let mut seen = Vec::new();
        for _ in 0..4 {
            assert!(d.step(true).is_some());
            seen.push(d.state());
        }
        assert_eq!(seen, ["1 of 3", "2 of 3", "3 of 3", "1 of 3"]);
        let cmd = d.step(false).expect("the last one");
        assert!(cmd.contains("box values 9 9 12 10"), "{cmd}");
        // the error shown stays the same one when others are fixed
        d.set_rules(list(&[("width", &[c])]));
        assert_eq!(d.state(), "1 of 1");
        // the error shown is fixed: Next shows the one that took its place
        d.set_rules(list(&[("space", &[a, b]), ("width", &[c])]));
        assert!(d.step(false).is_some());
        assert_eq!(d.state(), "2 of 3");
        d.set_rules(list(&[("space", &[a]), ("width", &[c])]));
        assert_eq!(d.state(), "0 of 2");
        d.step(true);
        assert_eq!(d.state(), "2 of 2");
        assert_eq!(area_text(&c, 0.05), "at 0.45, 0.45   size 0.15 x 0.05");
    }

    #[test]
    fn drc_errors_can_be_ignored() {
        let (a, b, c) = ([0, 0, 1, 1], [5, 0, 6, 1], [9, 9, 12, 10]);
        let all = vec![("space".to_string(), vec![a, b]), ("width".into(), vec![c])];
        let mut d = DrcMgr {
            show: true,
            ..Default::default()
        };
        d.follow(1, "top", "1", false);
        d.set_all(all.clone());
        d.step(true);
        d.ignore_current();
        assert_eq!(d.state(), "0 of 2, 1 ignored");
        // Next goes on with the one that took its place
        d.step(true);
        assert_eq!(d.shown(), Some(("space".into(), b)));
        // read again: still ignored, and a whole rule with it
        d.ignore("width".into(), None, true);
        d.set_all(all.clone());
        assert_eq!((d.total(), d.ignored_count()), (1, 2));
        // shown on request, and taken back
        d.show_ignored = true;
        d.filter();
        assert_eq!(d.rules, all);
        d.show_ignored = false;
        d.ignore("width".into(), None, false);
        d.ignore("space".into(), Some(a), false);
        assert_eq!(d.state(), "2 of 3");
        // another cell has its own
        d.ignore("width".into(), None, true);
        d.follow(1, "other", "1", false);
        d.set_all(all);
        assert_eq!(d.ignored_count(), 0);
    }

    #[test]
    fn layer_manager_commands() {
        assert_eq!(see_command("metal1", false), "see no metal1");
        assert_eq!(see_command("labels", true), "see labels");
        assert_eq!(edit_command("metal1", false), "tech lock metal1");
        assert_eq!(edit_command("metal1", true), "tech unlock metal1");
        assert!(special("errors") && !special("metal1"));
    }

    #[test]
    fn quoting() {
        assert_eq!(q("tut11a"), "tut11a");
        assert_eq!(q("a b"), "{a b}");
        assert_eq!(q(""), "{}");
    }

    #[test]
    fn lib_cells_reads_tech_line() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
        let all = lib_cells(&dir, None);
        let scmos = lib_cells(&dir, Some("scmos"));
        let none = lib_cells(&dir, Some("nosuchtech"));
        assert!(
            all.iter().any(|c| c.1 == "tut11a" && c.2 == "scmos"),
            "{all:?}"
        );
        assert!(!scmos.is_empty() && scmos.len() <= all.len());
        assert!(none.is_empty());
    }
}
