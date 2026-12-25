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
    /// File ▸ Read GDS: `gds read <file>`
    OpenGds,
    /// Cell ▸ Place Instance: `getcell <cell>`
    GetCell,
    /// File ▸ Save: `save <cell>`
    SaveMag,
    /// File ▸ Write GDS: `gds write <file>`
    SaveGds,
    /// Maze Router ▸ Load: `loadnetlist <file>`
    Netlist,
    /// File ▸ Export Window: SVG / PDF / EPS of the window (the app runs it: [`EXPORT`])
    Export,
    /// A script's `tk_getOpenFile` (e.g. IHP's File ▸ Import SPICE): the script runs
    /// again with the chosen file (`::rmg::file_answer`, tkreplace.tcl)
    TkOpen,
    /// A script's `tk_getSaveFile`, likewise
    TkSave,
}

/// The command an Export dialog returns: the app writes the file in Rust (rmg_mcp::export).
pub const EXPORT: &str = "::rmg::export_window ";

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
        }
    }
    pub(crate) fn ext(self) -> &'static [&'static str] {
        match self {
            FileKind::OpenMag | FileKind::GetCell | FileKind::SaveMag => &["mag"],
            FileKind::OpenGds | FileKind::SaveGds => &["gds", "gds2", "strm", "gz"],
            FileKind::Netlist => &["net", "txt"],
            FileKind::Export => &["svg", "pdf", "eps", "ps"],
            FileKind::TkOpen | FileKind::TkSave => &[],
        }
    }
    pub(crate) fn saving(self) -> bool {
        matches!(
            self,
            FileKind::SaveMag | FileKind::SaveGds | FileKind::Export | FileKind::TkSave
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
    /// Quit with modified cells: their names.
    ConfirmQuit { modified: String },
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
    /// A file dialog starting in the working directory.
    pub fn file(kind: FileKind) -> Dialog {
        Dialog::File(FileDialog::new(
            kind,
            std::env::current_dir().unwrap_or_default(),
        ))
    }

    /// The text typed in the dialog (file name / prompt text).
    pub fn text(&self) -> &str {
        match self {
            Dialog::File(f) => &f.name,
            Dialog::Prompt { text, .. } => text,
            Dialog::ConfirmQuit { .. } => "",
        }
    }

    /// Title of the dialog's window.
    pub fn title(&self) -> &str {
        match self {
            Dialog::File(f) => f.title(),
            Dialog::Prompt { title, .. } => title,
            Dialog::ConfirmQuit { .. } => "Quit",
        }
    }

    /// Draw the dialog's contents (the app puts them in a native window of their own);
    /// returns what happened.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Outcome {
        let mut out = Outcome::Open;
        match self {
            Dialog::File(f) => out = f.show(ui),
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
