// SPDX-License-Identifier: MIT
//! Options ▸ Key Bindings: view and change Magic's key and mouse bindings.
//!
//! In Magic a binding is a macro, and each tool (box, wiring, nettool, pick: tools.tcl)
//! has its own set. This window lists a tool's bindings, sets, removes and resets them
//! (`::rmg::kb_*` in tkreplace.tcl), takes a key or mouse button by pressing it (its name
//! from Magic's `MacroName`), and offers the menu commands, so a menu entry can get a key.
//! Changes are saved, as the differences from Magic's start-up bindings, to
//! `~/.rmagic/keybindings.tcl`, which rMagic loads when it starts ([`load_user`]).

use eframe::egui;
use rmg_core::Magic;
use std::path::PathBuf;

use crate::menus::{Entry, Menu};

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

/// The user's bindings file, `~/.rmagic/keybindings.tcl`.
pub fn user_file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".rmagic").join("keybindings.tcl"))
}

/// At start-up (after Magic's own bindings): remember them as the defaults, then apply
/// the user's file. Returns an error message for the console, if any.
pub fn load_user(magic: &Magic) -> Option<String> {
    let _ = magic.eval("::rmg::kb_snapshot");
    let path = user_file()?;
    if !path.is_file() {
        return None;
    }
    let script = format!("source {{{}}}", path.to_string_lossy());
    match magic.eval(&script) {
        Ok(r) if r.ok() => None,
        Ok(r) => Some(format!("{}: {}", path.display(), r.result)),
        Err(e) => Some(format!("{}: {e}", path.display())),
    }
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
    /// the menu commands offered for a binding: "Title ▸ Label" and its Tcl
    menu_cmds: Vec<(String, String)>,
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
        self.tools = tcl(magic, "::rmg::kb_tools")
            .unwrap_or_default()
            .split_whitespace()
            .map(String::from)
            .collect();
        let cur =
            tcl(magic, "if {[info exists ::Opts(tool)]} {set ::Opts(tool)}").unwrap_or_default();
        self.tool = if self.tools.contains(&cur) {
            cur
        } else {
            self.tools.first().cloned().unwrap_or_default()
        };
        self.menu_cmds = menus
            .iter()
            .flat_map(|m| {
                m.entries.iter().filter_map(move |e| match e {
                    Entry::Command { label, tcl, .. } if !tcl.trim().is_empty() => {
                        Some((format!("{} ▸ {label}", m.title), tcl.clone()))
                    }
                    _ => None,
                })
            })
            .collect();
        self.refresh(magic);
    }

    fn refresh(&mut self, magic: &Magic) {
        let t = quote(&self.tool);
        let list = tcl(magic, &format!("::rmg::kb_list {t}")).unwrap_or_default();
        let def = tcl(
            magic,
            &format!(
                "if {{[info exists ::rmg::kb_default({0})]}} {{set ::rmg::kb_default({0})}}",
                self.tool
            ),
        )
        .unwrap_or_default();
        self.list = parse_list(&list, &def);
    }

    /// Save the differences from the defaults to the user's file (`::rmg::kb_save`).
    fn save(&self, magic: &Magic) -> Result<(), String> {
        let Some(path) = user_file() else {
            return Err("no home folder: not saved".into());
        };
        tcl(
            magic,
            &format!("::rmg::kb_save {}", quote(&path.to_string_lossy())),
        )
        .map(|_| ())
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

    /// Draw the window's contents.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) {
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
                    _ => None,
                })
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.capturing = false;
                self.message.clear();
            } else if let Some(code) = ev {
                self.capture(magic, code);
            }
        }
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
            ui.separator();
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(160.0));
        });
        ui.separator();
        let f = self.filter.to_lowercase();
        let mut pick: Option<Binding> = None;
        egui::ScrollArea::vertical()
            .max_height(320.0)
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
                        self.capturing = !self.capturing;
                    }
                });
                ui.end_row();
                ui.label("Command:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.cmd).desired_width(320.0));
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("keybind-menu")
                        .selected_text("Menu command")
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for (label, tcl) in &self.menu_cmds {
                                if ui.selectable_label(false, label).clicked() {
                                    chosen = Some(tcl.clone());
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
            ui.separator();
            if ui.button("Reset tool").clicked() {
                let done = format!("the {} tool's bindings are Magic's again", self.tool);
                self.apply(magic, &format!("::rmg::kb_reset {t}"), &done);
            }
            if ui.button("Reset all").clicked() {
                self.apply(magic, "::rmg::kb_reset", "all bindings are Magic's again");
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if let Some(p) = user_file() {
            ui.label(
                egui::RichText::new(format!("• = changed; saved in {}", p.display()))
                    .small()
                    .weak(),
            );
        }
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
    fn quoting_keeps_tcl_words_whole() {
        assert_eq!(quote("puts $x [y]"), "\"puts \\$x \\[y\\]\"");
        assert_eq!(quote(" "), "\" \"");
    }
}
