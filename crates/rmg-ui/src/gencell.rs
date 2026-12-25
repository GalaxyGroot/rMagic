// SPDX-License-Identifier: MIT
//! The device parameter dialog of Magic's toolkit (`tcltk/toolkit.tcl`, `.params`) as a
//! native window (P6-2). `tkreplace.tcl` records the form toolkit builds (fields, values in
//! `::magic::<param>_val`, the button commands); this window shows it and sends changes
//! back (`::rmg::gc_set`: sets the value and runs the field's dependencies, as Tk's
//! Return / FocusOut / menu bindings do) and button presses (`::rmg::gc_button`).

use std::collections::HashMap;

use eframe::egui;
use rmg_core::Magic;

/// A field of the form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// entry, check, select (value from a list), index (index into a list), message
    pub kind: String,
    /// parameter name
    pub pname: String,
    /// label
    pub ptext: String,
    /// current value
    pub value: String,
    /// select / index: the choices; message: the colour
    pub extra: Vec<String>,
}

/// The dialog's state as last read from Magic.
#[derive(Default)]
pub struct Gencell {
    /// open (toolkit's `.params` window exists)
    pub open: bool,
    gen: String,
    title: String,
    gtype: String,
    library: String,
    gname: String,
    inst: String,
    apply_label: String,
    okay_label: String,
    /// the fields
    pub fields: Vec<Field>,
    /// entry text being edited (applied on Enter / leaving the field)
    edits: HashMap<String, String>,
    /// frames until Magic is asked again whether the dialog opened
    poll_in: u32,
}

/// Parse `::rmg::gc_state` (one item per line, tab-separated).
pub fn parse_state(s: &str) -> (HashMap<String, String>, Vec<Field>) {
    let mut kv = HashMap::new();
    let mut fields = Vec::new();
    for line in s.lines() {
        let c: Vec<&str> = line.split('\t').collect();
        match c.first().copied() {
            Some("field") => fields.push(Field {
                kind: c.get(1).unwrap_or(&"").to_string(),
                pname: c.get(2).unwrap_or(&"").to_string(),
                ptext: c.get(3).unwrap_or(&"").to_string(),
                value: c.get(4).unwrap_or(&"").to_string(),
                extra: c
                    .get(5)
                    .filter(|e| !e.is_empty())
                    .map(|e| e.split('\u{1f}').map(String::from).collect())
                    .unwrap_or_default(),
            }),
            Some(k) => {
                kv.insert(k.to_string(), c.get(1).unwrap_or(&"").to_string());
            }
            None => {}
        }
    }
    (kv, fields)
}

/// Brace-quote a value for Tcl.
fn q(s: &str) -> String {
    format!("{{{}}}", s.replace(['{', '}'], ""))
}

impl Gencell {
    /// The dialog's title ("New device" / "Edit device").
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Read the form from Magic when it changed (cheap check of the change counter).
    pub fn poll(&mut self, magic: &Magic) {
        if !self.open {
            if self.poll_in > 0 {
                self.poll_in -= 1;
                return;
            }
            self.poll_in = 10;
        }
        let gen = magic
            .eval("if {[info exists ::rmg::gc(gen)]} {set ::rmg::gc(gen)}")
            .map(|r| r.result)
            .unwrap_or_default();
        if gen == self.gen || gen.is_empty() {
            return;
        }
        self.gen = gen;
        let state = magic
            .eval("::rmg::gc_state")
            .map(|r| r.result)
            .unwrap_or_default();
        let (kv, fields) = parse_state(&state);
        let get = |k: &str| kv.get(k).cloned().unwrap_or_default();
        self.open = get("open") == "1";
        self.title = get("title");
        self.gtype = get("type");
        self.library = get("library");
        self.gname = get("gname");
        self.inst = get("inst");
        self.apply_label = get("applylabel");
        self.okay_label = get("okaylabel");
        self.fields = fields;
        self.edits.clear();
    }

    /// Draw the form; returns Tcl commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut cmds = Vec::new();
        let blue = egui::Color32::from_rgb(0, 70, 200);
        egui::Grid::new("gc-title").num_columns(4).show(ui, |ui| {
            ui.label(format!("{}:", self.title));
            ui.colored_label(blue, &self.gtype);
            ui.label("Library:");
            ui.colored_label(blue, &self.library);
            ui.end_row();
            ui.label("Cellname:");
            ui.colored_label(blue, &self.gname);
            ui.label("Instance:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.inst).desired_width(120.0));
            if r.lost_focus() {
                cmds.push(format!("set ::rmg::gc(inst) {}", q(&self.inst)));
            }
            ui.end_row();
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(480.0)
            .auto_shrink([true, true])
            .show(ui, |ui| {
                egui::Grid::new("gc-fields")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for f in &self.fields {
                            ui.label(&f.ptext);
                            let set = |v: &str| format!("::rmg::gc_set {} {}", f.pname, q(v));
                            match f.kind.as_str() {
                                "entry" => {
                                    let text = self
                                        .edits
                                        .entry(f.pname.clone())
                                        .or_insert_with(|| f.value.clone());
                                    let r = ui
                                        .add(egui::TextEdit::singleline(text).desired_width(140.0));
                                    // Tk: Return and FocusOut run the field's dependencies
                                    if r.lost_focus() && *text != f.value {
                                        cmds.push(set(text));
                                    }
                                }
                                "check" => {
                                    let mut on = !matches!(f.value.as_str(), "" | "0" | "false");
                                    if ui.checkbox(&mut on, "").changed() {
                                        cmds.push(set(if on { "1" } else { "0" }));
                                    }
                                }
                                "select" => {
                                    egui::ComboBox::from_id_salt(("gc-sel", &f.pname))
                                        .selected_text(f.value.clone())
                                        .show_ui(ui, |ui| {
                                            for c in &f.extra {
                                                if ui.selectable_label(*c == f.value, c).clicked() {
                                                    cmds.push(set(c));
                                                }
                                            }
                                        });
                                }
                                "index" => {
                                    let cur: usize = f.value.parse().unwrap_or(0);
                                    egui::ComboBox::from_id_salt(("gc-idx", &f.pname))
                                        .selected_text(
                                            f.extra.get(cur).cloned().unwrap_or_default(),
                                        )
                                        .show_ui(ui, |ui| {
                                            for (i, c) in f.extra.iter().enumerate() {
                                                if ui.selectable_label(i == cur, c).clicked() {
                                                    cmds.push(set(&i.to_string()));
                                                }
                                            }
                                        });
                                }
                                _ => {
                                    // message: coloured text (Tk colour names: blue by default)
                                    let color = match f.extra.first().map(String::as_str) {
                                        Some("red") => egui::Color32::from_rgb(200, 30, 30),
                                        Some("black") => ui.visuals().text_color(),
                                        _ => blue,
                                    };
                                    ui.colored_label(color, &f.value);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(&self.apply_label).clicked() {
                cmds.push("::rmg::gc_button apply".into());
            }
            if ui.button(&self.okay_label).clicked() {
                cmds.push("::rmg::gc_button okay".into());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    cmds.push("::rmg::gc_button close".into());
                }
                if ui.button("Reset").clicked() {
                    cmds.push("::rmg::gc_button reset".into());
                }
            });
        });
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_form() {
        let s = "open\t1\ngen\t3\ntitle\tNew device\ntype\tres\nfield\tentry\tw\tWidth\t2\t\nfield\tselect\tmodel\tModel\tpoly\tpoly\u{1f}diff\nfield\tmessage\tnote\tArea\t8\tblue";
        let (kv, f) = parse_state(s);
        assert_eq!(kv.get("title").map(String::as_str), Some("New device"));
        assert_eq!(f.len(), 3);
        assert_eq!(f[0].value, "2");
        assert_eq!(f[1].extra, ["poly", "diff"]);
        assert_eq!(f[2].extra, ["blue"]);
    }
}
