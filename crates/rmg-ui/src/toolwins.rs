// SPDX-License-Identifier: MIT
//! Native windows for two Tk tools (P6-3):
//!
//! - **Maze Router** (`tcltk/mazeroute.tcl`, `genmazehelper`): the netlist's unrouted and
//!   routed nets with route / rip-up, Load, Fence, Sort, Params. mazeroute.tcl's procedures
//!   run unchanged on listbox / label stand-ins (`tkreplace.tcl`); this window shows them.
//!   Params shows the router's layer and contact parameters (`iroute layers / contact
//!   -list`; the Tk version of that window is unfinished upstream).
//! - **Technology Builder** (`tcltk/techbuilder.tcl`): an unfinished prototype upstream
//!   (needs the BLT extension, loaded by nothing): its tabs, the technology and plane names
//!   (editable labels, without effect on Magic, as there), the "Add layer" row, Last / Next,
//!   and its two Magic windows (layer styles, DRC rules) opened with the same commands.

use eframe::egui;
use rmg_core::Magic;

/// Run a Tcl script and return its result (empty on error).
fn tcl(magic: &Magic, s: &str) -> String {
    magic
        .eval(s)
        .ok()
        .filter(|r| r.ok())
        .map(|r| r.result)
        .unwrap_or_default()
}

/// One net in a maze list: index, selected, text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Net {
    /// index in its list
    pub index: usize,
    /// selected
    pub selected: bool,
    /// the net (its terminals)
    pub text: String,
}

/// The maze router helper.
#[derive(Default)]
pub struct Maze {
    /// helper window open (`genmazehelper`)
    pub open: bool,
    /// parameter window open (`genmazeparams`)
    pub params: bool,
    netlist: String,
    unrouted: Vec<Net>,
    routed: Vec<Net>,
    gen: String,
    poll_in: u32,
    layers: Vec<Vec<String>>,
    contacts: Vec<Vec<String>>,
    /// `::rmg::techbuilder` asked for the technology builder
    pub techbuilder: bool,
}

/// Parse `::rmg::maze_state`: (open, params, netlist, unrouted, routed).
pub fn parse_maze(s: &str) -> (bool, bool, String, Vec<Net>, Vec<Net>) {
    let (mut open, mut params, mut netlist) = (false, false, String::new());
    let (mut un, mut ro) = (Vec::new(), Vec::new());
    for line in s.lines() {
        let c: Vec<&str> = line.splitn(4, '\t').collect();
        match c.first().copied() {
            Some("open") => open = c.get(1) == Some(&"1"),
            Some("params") => params = c.get(1) == Some(&"1"),
            Some("netlist") => netlist = c.get(1).unwrap_or(&"").to_string(),
            Some(col @ ("unrouted" | "routed")) => {
                let n = Net {
                    index: c.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
                    selected: c.get(2) == Some(&"1"),
                    text: c.get(3).unwrap_or(&"").to_string(),
                };
                if col == "unrouted" {
                    un.push(n);
                } else {
                    ro.push(n);
                }
            }
            _ => {}
        }
    }
    (open, params, netlist, un, ro)
}

/// Width and height of each net list.
const LIST_W: f32 = 280.0;
const LIST_H: f32 = 320.0;

/// What the maze window asks the app for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MazeOut {
    /// Tcl commands to run
    pub cmds: Vec<String>,
    /// open the file dialog for a netlist
    pub load: bool,
}

impl Maze {
    /// Follow mazeroute.tcl's state (its windows and lists).
    pub fn poll(&mut self, magic: &Magic) {
        if !self.open && !self.params && !self.techbuilder {
            if self.poll_in > 0 {
                self.poll_in -= 1;
                return;
            }
            self.poll_in = 10;
        }
        let gen = tcl(
            magic,
            "if {[info exists ::rmg::wingen]} {set ::rmg::wingen}",
        );
        if gen == self.gen || gen.is_empty() {
            return;
        }
        self.gen = gen;
        self.techbuilder = tcl(magic, "::rmg::win_open .techbuilder") == "1";
        let s = tcl(magic, "::rmg::maze_state");
        let (open, params, netlist, un, ro) = parse_maze(&s);
        if params && !self.params {
            self.layers = tcl_lists(magic, "iroute layers -list");
            self.contacts = tcl_lists(magic, "iroute contact -list");
        }
        (self.open, self.params, self.netlist) = (open, params, netlist);
        (self.unrouted, self.routed) = (un, ro);
    }

    /// The helper window's contents.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> MazeOut {
        let mut out = MazeOut::default();
        ui.horizontal(|ui| {
            if ui.button("Load").clicked() {
                out.load = true;
            }
            ui.label(&self.netlist);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Params").clicked() {
                    out.cmds.push("genmazeparams".into());
                }
                if ui.button("Sort").clicked() {
                    out.cmds.push("sortnets".into());
                }
                if ui.button("Fence").clicked() {
                    out.cmds.push("buildfence".into());
                }
            });
        });
        ui.separator();
        let list =
            |ui: &mut egui::Ui, title: &str, list: &[Net], col: &str, cmds: &mut Vec<String>| {
                ui.vertical(|ui| {
                    ui.set_width(LIST_W);
                    ui.label(title);
                    egui::ScrollArea::vertical()
                        .id_salt(col)
                        .min_scrolled_height(LIST_H)
                        .max_height(LIST_H)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for n in list {
                                if ui.selectable_label(n.selected, &n.text).clicked() {
                                    let op = if n.selected { "clear" } else { "set" };
                                    cmds.push(format!(
                                        ".mazehelper.{col}.contents selection {op} {}",
                                        n.index
                                    ));
                                }
                            }
                        });
                });
            };
        ui.horizontal_top(|ui| {
            list(ui, "Unrouted:", &self.unrouted, "unrouted", &mut out.cmds);
            ui.vertical(|ui| {
                ui.add_space(LIST_H / 2.0);
                if ui
                    .button("-->")
                    .on_hover_text("route the selected unrouted nets")
                    .clicked()
                {
                    out.cmds.push("routenet".into());
                }
                if ui
                    .button("<--")
                    .on_hover_text("rip up the selected routed nets")
                    .clicked()
                {
                    out.cmds.push("ripupnet".into());
                }
            });
            list(ui, "Routed:", &self.routed, "routed", &mut out.cmds);
        });
        out
    }

    /// The parameter window's contents (the router's layers and contacts).
    pub fn params_ui(&self, ui: &mut egui::Ui) {
        egui::Grid::new("maze-layers").striped(true).show(ui, |ui| {
            for h in [
                "Layer",
                "Active",
                "Width",
                "Horizontal Cost",
                "Vertical Cost",
                "Jog Cost",
                "Hint Cost",
                "Overroute Cost",
            ] {
                ui.strong(h);
            }
            ui.end_row();
            for l in &self.layers {
                for v in l.iter().take(8) {
                    ui.label(v);
                }
                ui.end_row();
            }
        });
        ui.separator();
        egui::Grid::new("maze-contacts")
            .striped(true)
            .show(ui, |ui| {
                for h in ["Contact", "Active", "Size", "Cost"] {
                    ui.strong(h);
                }
                ui.end_row();
                for c in &self.contacts {
                    for v in c.iter().take(4) {
                        ui.label(v);
                    }
                    ui.end_row();
                }
            });
        ui.label(
            egui::RichText::new("change with the console: iroute layers / iroute contact")
                .small()
                .weak(),
        );
    }
}

/// A Tcl list of lists as rows of strings.
fn tcl_lists(magic: &Magic, script: &str) -> Vec<Vec<String>> {
    tcl(
        magic,
        &format!("join [lmap rmg_r [{script}] {{join $rmg_r \\t}}] \\n"),
    )
    .lines()
    .map(|l| l.split('\t').map(String::from).collect())
    .collect()
}

/// The Technology Builder (techbuilder.tcl's prototype).
#[derive(Default)]
pub struct TechBuilder {
    /// window open
    pub open: bool,
    tab: usize,
    tech: String,
    tech_edit: Option<String>,
    planes: Vec<(String, Option<String>)>,
    add_name: String,
    add_plane: String,
}

/// The prototype's tabs, in its order.
const TABS: [&str; 13] = [
    "tech",
    "planes",
    "layers",
    "connect",
    "compose",
    "cifinput",
    "cifoutput",
    "extract",
    "drc",
    "wiring",
    "router",
    "plowing",
    "plot",
];

/// Magic commands of techbuilder.tcl's layer window: a window on cell tech_layers with a
/// grid of display styles 50..127 (`element add rect style<k> <k> ...`) and a title.
pub fn layer_window_commands() -> Vec<String> {
    let mut c = vec![
        "windowcaption off".to_string(),
        "windowscrollbars off".into(),
        "openwindow tech_layers".into(),
    ];
    let mut els = Vec::new();
    let (mut i, mut j) = (0, 0);
    for k in 50..=127 {
        els.push(format!(
            "element add rect style{k} {k} {i} {j} {} {}",
            i + 8,
            j + 8
        ));
        i += 10;
        if i >= 80 {
            i = 0;
            j += 10;
        }
    }
    els.push("element add text ltitle black 40 85 {Layer Styles}".into());
    els.push(
        "catch {box -100 -10 90 90}; catch {findbox zoom}; catch {box -100 -10 -10 90}".into(),
    );
    c.push(els.join("; "));
    c
}

impl TechBuilder {
    /// Open, reading the technology and plane names.
    pub fn open(&mut self, magic: &Magic) {
        self.open = true;
        self.tech = tcl(magic, "tech name").trim().to_string();
        self.planes = tcl(magic, "join [tech planes] \\n")
            .lines()
            .map(|p| (p.to_string(), None))
            .collect();
    }

    /// The window's contents; returns Magic commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut cmds = Vec::new();
        ui.horizontal_wrapped(|ui| {
            for (i, t) in TABS.iter().enumerate() {
                if ui.selectable_label(self.tab == i, *t).clicked() {
                    self.tab = i;
                }
            }
        });
        ui.separator();
        match TABS[self.tab] {
            "tech" => {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(139, 71, 38), "Technology name:");
                    match &mut self.tech_edit {
                        Some(t) => {
                            let r = ui.add(egui::TextEdit::singleline(t).desired_width(300.0));
                            if r.lost_focus() {
                                self.tech = t.clone();
                                self.tech_edit = None;
                            }
                        }
                        None => {
                            if ui
                                .button(
                                    egui::RichText::new(&self.tech)
                                        .color(egui::Color32::from_rgb(0, 139, 0)),
                                )
                                .clicked()
                            {
                                self.tech_edit = Some(self.tech.clone());
                            }
                        }
                    }
                });
            }
            "planes" => {
                egui::Grid::new("tb-planes").show(ui, |ui| {
                    for (name, edit) in &mut self.planes {
                        if ui
                            .button(
                                egui::RichText::new(name.as_str())
                                    .color(egui::Color32::from_rgb(0, 139, 0)),
                            )
                            .clicked()
                        {
                            *edit = Some(name.clone());
                        }
                        if let Some(t) = edit {
                            let r = ui.add(egui::TextEdit::singleline(t).desired_width(300.0));
                            if r.lost_focus() {
                                *name = t.clone();
                                *edit = None;
                            }
                        }
                        ui.end_row();
                    }
                });
            }
            "layers" => {
                ui.horizontal(|ui| {
                    ui.label("Add:");
                    ui.add(egui::TextEdit::singleline(&mut self.add_name).desired_width(160.0));
                    ui.label("Plane:");
                    let shown = if self.add_plane.is_empty() {
                        "(choose one)".to_string()
                    } else {
                        self.add_plane.clone()
                    };
                    egui::ComboBox::from_id_salt("tb-plane")
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (p, _) in &self.planes {
                                ui.selectable_value(&mut self.add_plane, p.clone(), p);
                            }
                        });
                });
                if ui.button("Layer styles window").clicked() {
                    cmds.extend(layer_window_commands());
                }
            }
            "drc" => {
                ui.horizontal(|ui| {
                    let _ = ui.button("Last");
                    let _ = ui.button("Next");
                });
                if ui.button("DRC rules window").clicked() {
                    cmds.push(
                        "windowcaption off; windowscrollbars off; openwindow drc_rules".into(),
                    );
                }
            }
            _ => {
                ui.weak("(empty in Magic's prototype too)");
            }
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Magic's Technology Builder is an unfinished prototype: names edited here do not change the technology.")
                .small()
                .weak(),
        );
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_maze_state() {
        let s =
            "open\t1\nparams\t0\nnetlist\ttut7b.net\nunrouted\t0\t1\ta/b c/d\nrouted\t0\t0\te/f";
        let (open, params, nl, un, ro) = parse_maze(s);
        assert!(open && !params);
        assert_eq!(nl, "tut7b.net");
        assert_eq!(
            un,
            [Net {
                index: 0,
                selected: true,
                text: "a/b c/d".into()
            }]
        );
        assert_eq!(ro.len(), 1);
    }

    #[test]
    fn layer_window_as_techbuilder() {
        let c = layer_window_commands();
        assert!(c[2].contains("openwindow tech_layers"));
        assert!(c[3].contains("element add rect style50 50 0 0 8 8"));
        assert!(c[3].contains("style127 127"));
        assert!(c[3].contains("{Layer Styles}"));
    }
}
