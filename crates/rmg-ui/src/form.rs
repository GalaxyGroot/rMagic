// SPDX-License-Identifier: MIT
//! The settings window of a layout tool (`runtime/magic/scripts/lib/form.tcl`). A tool
//! describes its fields in Tcl; this window shows them, and its buttons run the tool there
//! (`layout::form_apply`). The values typed are kept by the Tcl side for the next time.

use eframe::egui;
use rmg_core::Magic;

/// A field of the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Field {
    option: String,
    label: String,
    /// layer, number, text, file, folder, choice, yesno
    kind: String,
    value: String,
    hint: String,
    choices: Vec<String>,
}

/// What the window shows, as last read from Magic.
#[derive(Default)]
pub struct Form {
    /// the tool, or "" when closed
    name: String,
    gen: String,
    title: String,
    help: String,
    units: String,
    says: String,
    bad: bool,
    show_help: bool,
    fields: Vec<Field>,
    layers: Vec<String>,
    /// frames until Magic is asked again whether a window opened
    poll_in: u32,
    /// the field whose Browse button was pressed
    browse: Option<usize>,
}

/// One word of a Tcl command, whatever it contains.
fn word(s: &str) -> String {
    if s.is_empty() {
        return "{}".into();
    }
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() {
            out.push_str("\\ ");
            continue;
        }
        if c.is_ascii() && !c.is_ascii_alphanumeric() && !"_-./:".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn is_yes(v: &str) -> bool {
    matches!(v, "1" | "yes" | "true" | "on")
}

impl Form {
    /// Is there a window?
    pub fn open(&self) -> bool {
        !self.name.is_empty()
    }

    /// The id of its native window: one for each tool, because their sizes differ.
    pub fn id(&self) -> String {
        format!("tool-{}", self.name)
    }

    /// The tool as the menu names it.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// For checks: the title, and what the tool said last.
    pub fn state(&self) -> String {
        if self.open() {
            format!("{} | {} {}", self.title, self.bad, self.says)
        } else {
            String::new()
        }
    }

    /// Read `layout::form_state`.
    fn read(&mut self, state: &str) {
        let before = std::mem::take(&mut self.name);
        self.fields.clear();
        for line in state.lines() {
            let c: Vec<&str> = line.split('\t').collect();
            let at = |i: usize| c.get(i).unwrap_or(&"").to_string();
            let text = |i: usize| at(i).replace('\u{1e}', "\n");
            match c[0] {
                "name" => self.name = at(1),
                "title" => self.title = at(1),
                "help" => self.help = text(1),
                "units" => self.units = at(1),
                "says" => self.says = text(1),
                "bad" => self.bad = at(1) == "1",
                "field" => self.fields.push(Field {
                    option: at(1),
                    label: at(2),
                    kind: at(3),
                    value: at(4),
                    hint: at(5),
                    choices: at(6)
                        .split('\u{1f}')
                        .filter(|x| !x.is_empty())
                        .map(String::from)
                        .collect(),
                }),
                _ => {}
            }
        }
        if self.name != before || !self.says.is_empty() {
            self.show_help = false;
        }
    }

    /// Read the window from Magic when it changed.
    pub fn poll(&mut self, magic: &Magic) {
        if !self.open() {
            if self.poll_in > 0 {
                self.poll_in -= 1;
                return;
            }
            self.poll_in = 10;
        }
        let ask = |tcl: &str| magic.ask(tcl).map(|r| r.result).unwrap_or_default();
        let gen = ask("if {[info exists ::layout::form_gen]} {set ::layout::form_gen}");
        if gen == self.gen || gen.is_empty() {
            return;
        }
        self.gen = gen;
        let was_open = self.open();
        self.read(&ask("layout::form_state"));
        if self.open() && !was_open && self.fields.iter().any(|f| f.kind == "layer") {
            self.layers = ask("layout::form_layers")
                .lines()
                .map(String::from)
                .collect();
        }
    }

    /// The command of the Apply and OK buttons.
    fn apply(&self, close: bool) -> String {
        let values: Vec<String> = self
            .fields
            .iter()
            .flat_map(|f| [word(&f.option), word(&f.value)])
            .collect();
        format!(
            "layout::form_apply {} [list {}] {}",
            word(&self.name),
            values.join(" "),
            i32::from(close)
        )
    }

    /// For checks: `OPTION=VALUE` fills in a field; `apply`, `ok`, `undo` and `close` are
    /// the buttons. The command to run, if any.
    pub fn choose(&mut self, what: &str) -> Option<String> {
        match what.trim() {
            "apply" => return Some(self.apply(false)),
            "ok" => return Some(self.apply(true)),
            "undo" => return Some("layout::form_undo".into()),
            "close" => return Some("layout::form_close".into()),
            _ => {}
        }
        let (option, value) = what.split_once('=')?;
        let f = self.fields.iter_mut().find(|f| f.option == option.trim())?;
        f.value = value.trim().to_string();
        None
    }

    /// Ask for the file or folder of a Browse button. Not to be called while drawing.
    pub fn pick_path(&mut self) {
        let Some(i) = self.browse.take() else { return };
        let Some(f) = self.fields.get_mut(i) else {
            return;
        };
        let mut d = rfd::FileDialog::new().set_title(&f.label);
        let now = std::path::Path::new(&f.value);
        if let Some(dir) = now.ancestors().find(|p| p.is_dir()) {
            d = d.set_directory(dir);
        }
        let picked = if f.kind == "file" {
            d.pick_file()
        } else {
            d.pick_folder()
        };
        if let Some(p) = picked {
            // (Tcl reads / on every system)
            f.value = p.display().to_string();
            if cfg!(windows) {
                f.value = f.value.replace('\\', "/");
            }
        }
    }

    /// Draw the window; the commands to run.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut cmds = Vec::new();
        let layers = &self.layers;
        let mut browse = None;
        egui::Grid::new("tool-fields")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for (i, f) in self.fields.iter_mut().enumerate() {
                    if f.kind == "yesno" {
                        ui.label("");
                        let mut on = is_yes(&f.value);
                        if ui.checkbox(&mut on, &f.label).changed() {
                            f.value = if on { "yes" } else { "no" }.into();
                        }
                        ui.end_row();
                        continue;
                    }
                    ui.label(&f.label);
                    ui.horizontal(|ui| {
                        if f.kind == "choice" {
                            egui::ComboBox::from_id_salt(("tool-choice", i))
                                .selected_text(f.value.clone())
                                .show_ui(ui, |ui| {
                                    for c in std::iter::once(&String::new()).chain(&f.choices) {
                                        let name = if c.is_empty() { "(none)" } else { c };
                                        if ui.selectable_label(*c == f.value, name).clicked() {
                                            f.value = c.clone();
                                        }
                                    }
                                });
                            return;
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut f.value)
                                .hint_text(&f.hint)
                                .desired_width(230.0),
                        );
                        if matches!(f.kind.as_str(), "file" | "folder")
                            && ui.button("Browse…").clicked()
                        {
                            browse = Some(i);
                        }
                        if f.kind == "layer" {
                            // the layers that contain what was typed, or all after a choice
                            let typed = f.value.trim().to_ascii_lowercase();
                            let all = typed.is_empty() || layers.contains(&typed);
                            egui::ComboBox::from_id_salt(("tool-layer", i))
                                .selected_text("")
                                .width(24.0)
                                .show_ui(ui, |ui| {
                                    ui.set_min_width(180.0);
                                    for l in layers.iter().filter(|l| all || l.contains(&typed)) {
                                        if ui.selectable_label(*l == f.value, l).clicked() {
                                            f.value = l.clone();
                                        }
                                    }
                                });
                        }
                    });
                    ui.end_row();
                }
            });
        if self.fields.iter().any(|f| f.kind == "number") && !self.units.is_empty() {
            ui.weak(format!("Numbers: {}", self.units));
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Apply").clicked() {
                cmds.push(self.apply(false));
            }
            if ui.button("OK").clicked() {
                cmds.push(self.apply(true));
            }
            if ui.button("Undo Last Tool").clicked() {
                cmds.push("layout::form_undo".into());
            }
            ui.toggle_value(&mut self.show_help, "Help");
            if ui.button("Close").clicked() {
                cmds.push("layout::form_close".into());
            }
        });
        ui.separator();
        // always the same height, so that the window doesn't jump
        egui::ScrollArea::vertical()
            .max_height(96.0)
            .min_scrolled_height(96.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.show_help {
                    ui.monospace(&self.help);
                } else if self.bad {
                    ui.colored_label(ui.visuals().error_fg_color, &self.says);
                } else {
                    ui.label(&self.says);
                }
            });
        if browse.is_some() {
            self.browse = browse;
        }
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_window_and_writes_the_command() {
        let mut f = Form::default();
        f.read(
            "name\tlayout::x\ntitle\tX\nhelp\ta\u{1e}b\nbad\t1\nsays\tno\n\
             field\t-layer\tLayer\tlayer\t\thint\t\nfield\t-align\tAlign\tchoice\tleft\t\tleft\u{1f}right",
        );
        assert!(f.open() && f.bad && f.help == "a\nb");
        assert_eq!(f.fields[1].choices, ["left", "right"]);
        assert_eq!(f.choose("-layer=a $b [c]"), None);
        assert_eq!(
            f.choose("ok").as_deref(),
            Some(r"layout::form_apply layout::x [list -layer a\ \$b\ \[c\] -align left] 1")
        );
        f.read("");
        assert!(!f.open());
    }

    #[test]
    fn any_text_is_one_word() {
        assert_eq!(word(""), "{}");
        assert_eq!(word("D:/a b"), r"D:/a\ b");
        assert_eq!(word("{\"\\;#"), r#"\{\"\\\;\#"#);
    }
}
