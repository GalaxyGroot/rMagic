// SPDX-License-Identifier: MIT
//! Native replacements for wrapper.tcl's Tk dialogs used by the menus (P5-3): a file
//! browser (promptload/promptsave; filedialog.rs), a name prompt (prompt_dialog) and the quit
//! confirmation. Each dialog returns the Tcl script to send to Magic when confirmed. Each
//! is shown in a native window of its own (as Magic's Tk dialogs are toplevels).

use std::path::Path;

use eframe::egui;

use crate::filedialog::FileDialog;

/// What a file dialog does with the chosen path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// File ▸ Open: `load <cell>`
    OpenMag,
    /// File ▸ Read GDS, its Browse button (gds.rs)
    OpenGds,
    /// Cell ▸ Place Instance: `getcell <cell>`
    GetCell,
    /// File ▸ Save: `save <cell>`
    SaveMag,
    /// File ▸ Write GDS, its Browse button (gds.rs)
    SaveGds,
    /// Maze Router ▸ Load: `loadnetlist <file>`
    Netlist,
    /// File ▸ Export Window: the file to write (the app runs it: [`EXPORT`])
    Export,
    /// A script's `tk_getOpenFile` (e.g. IHP's File ▸ Import SPICE): the script runs
    /// again with the chosen file (`::rmg::file_answer`, tkreplace.tcl)
    TkOpen,
    /// A script's `tk_getSaveFile`, likewise
    TkSave,
    /// Key Bindings ▸ Load file: `keybindings load <file>`
    LoadKeys,
    /// Key Bindings ▸ Save as: `keybindings save <file>`
    SaveKeys,
    /// Tech Manager ▸ Open technology file: `tech load <file> -noprompt`
    OpenTech,
}

/// The command an Export dialog returns: the app writes the file in Rust (export.rs).
pub const EXPORT: &str = "::rmg::export_window ";

/// How the command of an Open technology file dialog starts: the app asks first when a
/// layout is open.
pub const TECH: &str = "tech load ";

impl FileKind {
    pub(crate) fn title(self) -> &'static str {
        match self {
            FileKind::OpenMag => "Open cell",
            FileKind::OpenGds => "Read GDS",
            FileKind::GetCell => "Place instance",
            FileKind::SaveMag => "Save cell",
            FileKind::SaveGds => "Write GDS",
            FileKind::Netlist => "Load netlist",
            FileKind::Export => "Export window",
            FileKind::TkOpen => "Open file",
            FileKind::TkSave => "Save file",
            FileKind::LoadKeys => "Load key bindings",
            FileKind::SaveKeys => "Save key bindings",
            FileKind::OpenTech => "Open technology file",
        }
    }
    pub(crate) fn ext(self) -> &'static [&'static str] {
        match self {
            FileKind::OpenMag | FileKind::GetCell | FileKind::SaveMag => &["mag"],
            FileKind::OpenGds | FileKind::SaveGds => &["gds", "gds2", "strm", "gz"],
            FileKind::Netlist => &["net", "txt"],
            FileKind::Export => &["pdf", "svg", "eps", "ps", "png"],
            FileKind::LoadKeys | FileKind::SaveKeys => &["tcl"],
            FileKind::OpenTech => &["tech", "tech27"],
            FileKind::TkOpen | FileKind::TkSave => &[],
        }
    }
    pub(crate) fn saving(self) -> bool {
        matches!(
            self,
            FileKind::SaveMag
                | FileKind::SaveGds
                | FileKind::Export
                | FileKind::TkSave
                | FileKind::SaveKeys
        )
    }
    /// The Tcl script for `path` (cells are named without the .mag extension).
    pub(crate) fn tcl(self, path: &Path) -> String {
        // Magic takes only `/` between folders (`\` would become part of a cell's name)
        let quoted = |p: &Path| {
            let p = p.to_string_lossy();
            if cfg!(windows) {
                format!("{{{}}}", p.replace('\\', "/"))
            } else {
                format!("{{{p}}}")
            }
        };
        let cell = |p: &Path| {
            if p.extension().is_some_and(|e| e == "mag") {
                p.with_extension("")
            } else {
                p.to_path_buf()
            }
        };
        match self {
            FileKind::OpenMag => format!("load {}", quoted(&cell(path))),
            FileKind::GetCell => format!("getcell {}", quoted(&cell(path))),
            FileKind::SaveMag => format!("save {}", quoted(&cell(path))),
            FileKind::OpenGds => format!("gds read {}", quoted(path)),
            FileKind::SaveGds => format!("gds write {}", quoted(path)),
            FileKind::Netlist => format!("loadnetlist {}", quoted(path)),
            FileKind::Export => format!("{EXPORT}{}", path.to_string_lossy()),
            FileKind::LoadKeys => format!("keybindings load {}", quoted(path)),
            FileKind::SaveKeys => format!("keybindings save {}", quoted(path)),
            FileKind::OpenTech => format!("{TECH}{} -noprompt", quoted(path)),
            FileKind::TkOpen | FileKind::TkSave => format!("::rmg::file_answer {}", quoted(path)),
        }
    }
}

/// An open dialog.
pub enum Dialog {
    /// File browser.
    File(FileDialog),
    /// Name prompt: title, Tcl template (`%s` = the name), current text.
    Prompt {
        title: String,
        template: String,
        text: String,
        /// focus the text field on the next frame
        focus: bool,
    },
    /// Window ▸ Set grid
    Grid(GridDialog),
    /// A question of Magic's (rmg-core's questions.tcl): one button for each choice
    Question { text: String, choices: Vec<String> },
    /// Quit with modified cells: their names.
    ConfirmQuit { modified: String },
}

/// The grid sizes offered as buttons besides one lambda, in lambdas.
const GRID_LAMBDAS: [f64; 4] = [2.0, 5.0, 10.0, 50.0];

/// Window ▸ Set grid: a spacing in microns.
pub struct GridDialog {
    text: String,
    /// microns per internal unit: the finest grid this technology can show
    step: f64,
    /// microns per lambda, the unit of the technology's design rules: the size to recommend
    lambda: f64,
    focus: bool,
}

impl GridDialog {
    /// `units`: the present spacing in internal units; `step`: microns per internal unit;
    /// `per_lambda`: internal units per lambda.
    pub fn new(units: f64, step: f64, per_lambda: f64) -> Self {
        // Magic gives a float: 0.2, not 0.20000000298023224
        let step = if step.is_finite() && step > 0.0 {
            (step * 1e6).round() / 1e6
        } else {
            1.0
        };
        GridDialog {
            text: microns(units.max(1.0) * step),
            step,
            lambda: step * per_lambda.round().max(1.0),
            focus: true,
        }
    }

    /// The spacing typed, as whole internal units, or why it can't be used. Magic itself
    /// rounds without saying so.
    fn units(&self) -> Result<i64, String> {
        let t = self.text.trim();
        let t = t.strip_suffix("um").unwrap_or(t).trim();
        let v = match t.parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => v,
            _ => return Err("Type a size in um, such as 0.10".into()),
        };
        let n = (v / self.step).round();
        if n < 1.0 {
            Err(format!(
                "Too small: this technology's finest grid is {} um",
                microns(self.step)
            ))
        } else if n > 1e8 {
            Err("Too large".into())
        } else {
            Ok(n as i64)
        }
    }

    /// What OK will set, when that is not the size typed.
    fn note(&self, n: i64) -> Option<String> {
        let t = self.text.trim();
        let v: f64 = t.strip_suffix("um").unwrap_or(t).trim().parse().ok()?;
        let used = n as f64 * self.step;
        ((used - v).abs() > 1e-6).then(|| {
            format!(
                "The grid will be {} um: this technology works in steps of {} um",
                microns(used),
                microns(self.step)
            )
        })
    }

    fn show(&mut self, ui: &mut egui::Ui) -> Outcome {
        let mut out = Outcome::Open;
        let mut enter = false;
        ui.horizontal(|ui| {
            ui.label("Grid size:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(90.0));
            if self.focus && ui.is_visible() && !ui.is_sizing_pass() {
                r.request_focus();
                self.focus = false;
                // typing replaces the present size
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(self.text.chars().count()),
                );
                let mut st = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
                st.cursor.set_char_range(Some(all));
                st.store(ui.ctx(), r.id);
            }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.label("um");
        });
        ui.horizontal(|ui| {
            ui.label("Recommended:");
            let mut size = |ui: &mut egui::Ui, v: f64| {
                let s = microns(v);
                if ui.button(&s).clicked() {
                    self.text = s;
                }
            };
            size(ui, self.lambda);
            ui.weak("(1 lambda)");
            ui.label("Others:");
            for n in GRID_LAMBDAS {
                size(ui, n * self.lambda);
            }
        });
        let units = self.units();
        // always one line, so the window keeps its size
        match &units {
            Err(e) => ui.colored_label(egui::Color32::from_rgb(190, 0, 0), e),
            Ok(n) => ui.weak(self.note(*n).unwrap_or_else(|| {
                format!(
                    "This technology works in steps of {} um",
                    microns(self.step)
                )
            })),
        };
        ui.horizontal(|ui| {
            let ok = ui
                .add_enabled(units.is_ok(), egui::Button::new("OK"))
                .clicked();
            if let (true, Ok(n)) = (ok || enter, &units) {
                out = Outcome::Run(format!("magic::grid {n}i"));
            }
            if ui.button("Cancel").clicked() {
                out = Outcome::Cancel;
            }
        });
        out
    }
}

/// `v` without needless zeros.
fn microns(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Result of drawing a dialog this frame.
pub enum Outcome {
    /// Still open.
    Open,
    /// Closed without action.
    Cancel,
    /// Run this Tcl script in Magic.
    Run(String),
    /// Show the system's file window (file dialogs: [`FileDialog::browse`]).
    Browse,
    /// Quit the program.
    Quit,
}

impl Dialog {
    /// The dialog for what `::rmg::take_question` returned, if there is a question.
    pub fn question(reply: &str) -> Option<Dialog> {
        let mut f = reply.split('\u{1f}').map(String::from);
        let text = f.next().filter(|t| !t.is_empty())?;
        let _default = f.next();
        let choices: Vec<String> = f.collect();
        Some(if choices.is_empty() {
            Dialog::Prompt {
                title: text.trim_end_matches(':').into(),
                template: "::rmg::answer %s".into(),
                text: String::new(),
                focus: true,
            }
        } else {
            Dialog::Question { text, choices }
        })
    }

    /// A file dialog starting in the working directory.
    pub fn file(kind: FileKind) -> Dialog {
        let mut f = FileDialog::new(kind, std::env::current_dir().unwrap_or_default());
        if kind == FileKind::SaveKeys {
            f.name = "keybindings.tcl".into();
        }
        Dialog::File(f)
    }

    /// The text typed in the dialog (file name / prompt text).
    pub fn text(&self) -> &str {
        match self {
            Dialog::File(f) => &f.name,
            Dialog::Prompt { text, .. } => text,
            Dialog::Grid(g) => &g.text,
            Dialog::Question { text, .. } => text,
            Dialog::ConfirmQuit { .. } => "",
        }
    }

    /// Title of the dialog's window.
    pub fn title(&self) -> &str {
        match self {
            Dialog::File(f) => f.title(),
            Dialog::Prompt { title, .. } => title,
            Dialog::Grid(_) => "Set grid",
            Dialog::Question { .. } => "Magic asks",
            Dialog::ConfirmQuit { .. } => "Quit",
        }
    }

    /// Draw the dialog's contents (the app puts them in a native window of their own);
    /// returns what happened.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Outcome {
        let mut out = Outcome::Open;
        match self {
            Dialog::File(f) => out = f.show(ui),
            Dialog::Grid(g) => out = g.show(ui),
            Dialog::Prompt {
                template,
                text,
                focus,
                ..
            } => {
                let r = ui.text_edit_singleline(text);
                if *focus && ui.is_visible() && !ui.is_sizing_pass() {
                    r.request_focus();
                    *focus = false;
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if (ui
                        .add_enabled(!text.trim().is_empty(), egui::Button::new("OK"))
                        .clicked()
                        || enter)
                        && !text.trim().is_empty()
                    {
                        out = Outcome::Run(template.replace("%s", &format!("{{{}}}", text.trim())));
                    }
                    if ui.button("Cancel").clicked() {
                        out = Outcome::Cancel;
                    }
                });
            }
            Dialog::Question { text, choices } => {
                ui.label(text.as_str());
                ui.horizontal(|ui| {
                    for c in choices {
                        if ui.button(c.as_str()).clicked() {
                            out = Outcome::Run(format!("::rmg::answer {{{c}}}"));
                        }
                    }
                });
            }
            Dialog::ConfirmQuit { modified } => {
                ui.label(format!("These cells have unsaved changes:\n{modified}"));
                ui.horizontal(|ui| {
                    if ui.button("Save all and quit").clicked() {
                        out = Outcome::Run("writeall force".into());
                    }
                    if ui.button("Quit without saving").clicked() {
                        out = Outcome::Quit;
                    }
                    if ui.button("Cancel").clicked() {
                        out = Outcome::Cancel;
                    }
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_sizes_are_whole_steps_of_the_technology() {
        // scn4m_subm: 0.2 um per internal unit, as Magic reports it
        let mut g = GridDialog::new(3.0, 0.20000000298023224, 1.0);
        assert_eq!(g.text, "0.6");
        assert_eq!(microns(g.lambda), "0.2");
        // after `scalegrid 1 4` lambda is the same, the steps are finer
        let fine = GridDialog::new(1.0, 0.05000000074505806, 4.0);
        assert_eq!(
            (microns(fine.step), microns(fine.lambda)),
            ("0.05".into(), "0.2".into())
        );
        for (t, n) in [("0.60", 3), ("1", 5), ("10.0", 50), (" 5 um ", 25)] {
            g.text = t.into();
            assert_eq!(g.units(), Ok(n), "{t}");
            assert_eq!(g.note(n), None, "{t}");
        }
        g.text = "0.5".into();
        let n = g.units().unwrap();
        assert!(g.note(n).unwrap().contains("in steps of 0.2 um"));
        for t in [
            "0.05", "0", "-1", "", "abc", "nan", "inf", "1; quit", "1e300",
        ] {
            g.text = t.into();
            assert!(g.units().is_err(), "{t}");
        }
    }

    #[test]
    fn file_actions_build_magic_commands() {
        let p = Path::new("/tmp/lib/inv.mag");
        assert_eq!(FileKind::OpenMag.tcl(p), "load {/tmp/lib/inv}");
        assert_eq!(FileKind::GetCell.tcl(p), "getcell {/tmp/lib/inv}");
        assert_eq!(
            FileKind::SaveGds.tcl(Path::new("/tmp/a.gds")),
            "gds write {/tmp/a.gds}"
        );
        #[cfg(windows)]
        assert_eq!(
            FileKind::OpenMag.tcl(Path::new(r"D:\lib\inv.mag")),
            "load {D:/lib/inv}"
        );
    }
}
