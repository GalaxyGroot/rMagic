// SPDX-License-Identifier: MIT
//! The file window of the menus (promptload / promptsave in wrapper.tcl): a path that can
//! be typed, the folder's contents in columns, the file name, and the system's own file
//! window behind "Browse...".

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::dialogs::{FileKind, Outcome};

/// How often the shown folder is read again.
const REFRESH: Duration = Duration::from_secs(2);
/// Widths of a list column.
const COLUMN_MIN: f32 = 150.0;
const COLUMN_MAX: f32 = 280.0;

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    is_dir: bool,
}

/// What a typed path is.
#[derive(Debug, PartialEq, Eq)]
enum Typed {
    Folder(PathBuf),
    File { dir: PathBuf, name: String },
    Missing,
}

/// The state of the window.
pub struct FileDialog {
    kind: FileKind,
    dir: PathBuf,
    /// the path field; follows `dir` until the user types
    path: String,
    /// the file name field
    pub name: String,
    entries: Vec<Entry>,
    /// when `entries` was read (None: read it now)
    read_at: Option<Instant>,
    /// why the folder or the typed path can't be used
    error: String,
    /// focus the name field on the next frame (set when the dialog opens)
    focus: bool,
}

impl FileDialog {
    /// A dialog for `kind`, showing `dir`.
    pub fn new(kind: FileKind, dir: PathBuf) -> FileDialog {
        FileDialog {
            kind,
            path: dir.to_string_lossy().into_owned(),
            dir,
            name: String::new(),
            entries: Vec::new(),
            read_at: None,
            error: String::new(),
            focus: true,
        }
    }

    /// Title of the window.
    pub fn title(&self) -> &'static str {
        self.kind.title()
    }

    fn go(&mut self, dir: PathBuf) {
        self.path = dir.to_string_lossy().into_owned();
        self.dir = dir;
        self.error.clear();
        self.read_at = None;
    }

    /// Read the folder again if it is another one or was read some time ago.
    fn refresh(&mut self) {
        if self.read_at.is_some_and(|t| t.elapsed() < REFRESH) {
            return;
        }
        let first = self.read_at.is_none();
        self.read_at = Some(Instant::now());
        match list(&self.dir, self.kind.ext()) {
            Ok(e) => self.entries = e,
            Err(e) => {
                self.entries.clear();
                if first {
                    self.error = format!("Can't read this folder: {e}");
                }
            }
        }
    }

    /// Enter in the path field.
    fn typed_path(&mut self) {
        match typed(&self.dir, &self.path) {
            Typed::Folder(d) => self.go(d),
            Typed::File { dir, name } => {
                self.go(dir);
                self.name = name;
                self.focus = true;
            }
            Typed::Missing => self.error = "There is no such folder".into(),
        }
    }

    /// The path field holds something not used yet (typed or pasted without Enter).
    fn path_edited(&self) -> bool {
        !self.path.trim().is_empty() && self.path != self.dir.to_string_lossy()
    }

    /// Whether Open / Save has something to work with.
    fn ready(&self) -> bool {
        !self.name.trim().is_empty() || self.path_edited()
    }

    /// Open / Save, or Enter in the name field: a folder's name opens that folder.
    fn confirm(&mut self) -> Outcome {
        if self.path_edited() {
            self.name.clear();
            self.typed_path(); // fills the name if it is a file
        }
        let name = unquoted(&self.name).to_string();
        if name.is_empty() {
            return Outcome::Open;
        }
        let path = self.dir.join(&name);
        if path.is_dir() {
            self.name.clear();
            self.go(path);
            return Outcome::Open;
        }
        Outcome::Run(self.kind.tcl(&path))
    }

    /// Show the system's file window and wait for it. Not to be called while drawing:
    /// it runs the system's event loop.
    pub fn browse(&self) -> Option<String> {
        self.pick().map(|p| self.kind.tcl(&p))
    }

    /// As [`FileDialog::browse`]: the path chosen.
    pub fn pick(&self) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new()
            .set_title(self.kind.title())
            .set_directory(&self.dir);
        if !self.kind.ext().is_empty() {
            d = d.add_filter(patterns(self.kind.ext()), self.kind.ext());
            if !self.kind.saving() {
                d = d.add_filter("All files", &["*"]);
            }
        }
        if self.kind.saving() {
            d.set_file_name(self.name.trim()).save_file()
        } else {
            d.pick_file()
        }
    }

    /// Draw the window's contents.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Outcome {
        self.refresh();
        let mut out = Outcome::Open;
        let gap = ui.spacing().item_spacing.y;
        let row = ui.spacing().interact_size.y;

        ui.horizontal(|ui| {
            let up = self.dir.parent().map(Path::to_path_buf);
            if ui
                .add_enabled(up.is_some(), egui::Button::new("Up"))
                .on_hover_text("The folder above")
                .clicked()
            {
                if let Some(up) = up {
                    self.go(up);
                }
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .desired_width(f32::INFINITY)
                    .hint_text("Type or paste a folder, then press Enter"),
            );
            if r.changed() {
                self.error.clear();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.typed_path();
            }
        });

        // everything below the list: status, name, buttons
        let below = 3.0 * (row + gap) + 2.0 * gap;
        let height = (ui.available_height() - below).max(80.0);
        let mut picked: Option<(Entry, bool)> = None;
        let frame = egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(3)
            .inner_margin(6);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height - 12.0);
            egui::ScrollArea::vertical()
                .id_salt(&self.dir) // another folder starts at the top
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    picked = grid(ui, &self.entries, &self.name);
                });
        });
        if let Some((e, double)) = picked {
            if e.is_dir {
                self.go(self.dir.join(&e.name));
            } else {
                self.name = e.name;
                self.path = self.dir.to_string_lossy().into_owned(); // not a half-typed one
                if double {
                    out = self.confirm();
                }
            }
        }

        if self.error.is_empty() {
            ui.weak(summary(&self.entries, self.kind.ext()));
        } else {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }

        let mut enter = false;
        ui.horizontal(|ui| {
            ui.label("Name:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
            // the name can be typed right away, and Enter confirms, as in a native file
            // dialog (focus is not asked in the window's first frames: they are an
            // invisible sizing pass, whose widgets are gone in the next)
            if self.focus && ui.is_visible() && !ui.is_sizing_pass() {
                r.request_focus();
                self.focus = false;
            }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        ui.horizontal(|ui| {
            let verb = if self.kind.saving() { "Save" } else { "Open" };
            if ui
                .add_enabled(self.ready(), egui::Button::new(verb))
                .clicked()
                || enter
            {
                out = self.confirm();
            }
            if ui.button("Cancel").clicked() {
                out = Outcome::Cancel;
            }
            if ui
                .button("Browse...")
                .on_hover_text("Choose in the system's file window")
                .clicked()
            {
                out = Outcome::Browse;
            }
        });
        out
    }
}

/// The entries in columns, read downwards; returns the clicked one and whether it was a
/// double click.
fn grid(ui: &mut egui::Ui, entries: &[Entry], selected: &str) -> Option<(Entry, bool)> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let pad = 2.0 * ui.spacing().button_padding.x + 4.0;
    let widest = entries
        .iter()
        .map(|e| {
            ui.painter()
                .layout_no_wrap(label(e), font.clone(), egui::Color32::BLACK)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let want = (widest + pad).clamp(COLUMN_MIN, COLUMN_MAX);
    let (rows, columns) = shape(entries.len(), ui.available_width(), want);
    let gap = ui.spacing().item_spacing.x;
    let width = (ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32;
    let height = ui.spacing().interact_size.y;
    let mut picked = None;
    for r in 0..rows {
        ui.horizontal(|ui| {
            for e in (0..columns).filter_map(|c| entries.get(c * rows + r)) {
                let text = label(e);
                let text = if e.is_dir {
                    egui::RichText::new(text).strong()
                } else {
                    egui::RichText::new(text)
                };
                let on = !e.is_dir && e.name == selected;
                let response = ui
                    .allocate_ui_with_layout(
                        egui::vec2(width, height),
                        egui::Layout::left_to_right(egui::Align::Center)
                            .with_main_justify(true)
                            .with_main_align(egui::Align::Min),
                        |ui| ui.add(egui::Button::selectable(on, text).truncate()),
                    )
                    .inner;
                if response.clicked() {
                    picked = Some((e.clone(), response.double_clicked()));
                }
            }
        });
    }
    picked
}

fn label(e: &Entry) -> String {
    if e.is_dir {
        format!("{}/", e.name)
    } else {
        e.name.clone()
    }
}

/// Rows and columns for `n` entries in columns at least `want` wide.
fn shape(n: usize, width: f32, want: f32) -> (usize, usize) {
    let columns = ((width / want) as usize).clamp(1, 6);
    (n.div_ceil(columns), columns)
}

/// The folders of `dir` and its files with one of the extensions (none: all files);
/// folders first, by name.
fn list(dir: &Path, ext: &[&str]) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let is_dir = path.is_dir();
            let ok = is_dir
                || ext.is_empty()
                || path
                    .extension()
                    .is_some_and(|x| ext.iter().any(|k| x.eq_ignore_ascii_case(k)));
            (ok && !name.starts_with('.')).then_some(Entry { name, is_dir })
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    Ok(entries)
}

/// "*.gds, *.gz"
fn patterns(ext: &[&str]) -> String {
    let all: Vec<String> = ext.iter().map(|e| format!("*.{e}")).collect();
    all.join(", ")
}

fn summary(entries: &[Entry], ext: &[&str]) -> String {
    let folders = entries.iter().filter(|e| e.is_dir).count();
    let files = entries.len() - folders;
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let mut t = format!("{folders} folder{}, {files} file{}", s(folders), s(files));
    if !ext.is_empty() {
        t.push_str(&format!(" ({})", patterns(ext)));
    }
    t
}

/// Without the quotes of a path copied in the Windows Explorer ("Copy as path").
fn unquoted(text: &str) -> &str {
    text.trim().trim_matches('"').trim()
}

/// What the text of the path field means, from the shown folder `dir`: `~`, quotes (as
/// pasted from the Windows Explorer) and `D:` are understood.
fn typed(dir: &Path, text: &str) -> Typed {
    let text = unquoted(text);
    if text.is_empty() {
        return Typed::Missing;
    }
    let home = || std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let path = match (text.strip_prefix('~'), home()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            Path::new(&home).join(rest.trim_start_matches(['/', '\\']))
        }
        // `D:` alone is the current folder of that drive, not the drive
        _ if cfg!(windows) && text.len() == 2 && text.ends_with(':') => {
            PathBuf::from(format!("{text}\\"))
        }
        _ => dir.join(text),
    };
    if path.is_dir() {
        return Typed::Folder(path);
    }
    match (path.is_file(), path.parent(), path.file_name()) {
        (true, Some(dir), Some(name)) => Typed::File {
            dir: dir.to_path_buf(),
            name: name.to_string_lossy().into_owned(),
        },
        _ => Typed::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rmg-filedialog-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Lib")).unwrap();
        std::fs::create_dir_all(d.join("cells")).unwrap();
        for f in ["b.mag", "A.MAG", "notes.txt", ".hidden.mag"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        d
    }

    #[test]
    fn lists_folders_first_and_only_matching_files() {
        let d = folder("list");
        let names =
            |ext: &[&str]| -> Vec<String> { list(&d, ext).unwrap().iter().map(label).collect() };
        assert_eq!(names(&["mag"]), ["cells/", "Lib/", "A.MAG", "b.mag"]);
        assert_eq!(names(&[]).len(), 5);
        assert!(list(&d.join("none"), &[]).is_err());
        assert_eq!(
            summary(&list(&d, &["mag"]).unwrap(), &["mag"]),
            "2 folders, 2 files (*.mag)"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_typed_path_opens_a_folder_or_picks_a_file() {
        let d = folder("typed");
        let full = d.join("cells");
        assert_eq!(typed(&d, "cells"), Typed::Folder(full.clone()));
        assert_eq!(
            typed(Path::new("/"), &format!(" \"{}\" ", full.display())),
            Typed::Folder(full)
        );
        let mut f = FileDialog::new(FileKind::OpenMag, d.join("Lib"));
        f.path = d.join("b.mag").to_string_lossy().into_owned();
        f.typed_path();
        assert_eq!((f.dir.as_path(), f.name.as_str()), (d.as_path(), "b.mag"));
        // a wrong path keeps the folder
        f.path = "no such folder".into();
        f.typed_path();
        assert!(!f.error.is_empty() && f.dir == d);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_folder_as_the_name_is_opened_not_loaded() {
        let d = folder("name");
        let mut f = FileDialog::new(FileKind::OpenMag, d.clone());
        assert!(matches!(f.confirm(), Outcome::Open));
        f.name = "cells".into();
        assert!(matches!(f.confirm(), Outcome::Open));
        assert_eq!(f.dir, d.join("cells"));
        f.name = "new".into();
        assert!(matches!(f.confirm(), Outcome::Run(t) if t.starts_with("load {")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_pasted_path_works_in_both_fields() {
        let d = folder("pasted");
        let file = d.join("b.mag");
        let quoted = format!("\"{}\"", file.display()); // Explorer's "Copy as path"
        let want = FileKind::OpenMag.tcl(&file);
        let run = |o: Outcome| match o {
            Outcome::Run(t) => t,
            _ => String::new(),
        };
        // in the name field
        let mut f = FileDialog::new(FileKind::OpenMag, d.join("Lib"));
        f.name = quoted.clone();
        assert_eq!(run(f.confirm()), want);
        // in the path field, then Open without Enter
        let mut f = FileDialog::new(FileKind::OpenMag, d.join("Lib"));
        assert!(!f.ready());
        f.path = quoted;
        assert!(f.ready());
        assert_eq!(run(f.confirm()), want);
        // a folder is shown first, even if a name was there
        let mut f = FileDialog::new(FileKind::OpenMag, d.join("Lib"));
        f.name = "b.mag".into();
        f.path = d.to_string_lossy().into_owned();
        assert!(matches!(f.confirm(), Outcome::Open));
        assert_eq!(f.dir, d);
        // a wrong path loads nothing
        f.path = "no such folder".into();
        assert!(matches!(f.confirm(), Outcome::Open) && !f.error.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn columns_fit_the_width() {
        assert_eq!(shape(10, 640.0, 200.0), (4, 3));
        assert_eq!(shape(10, 100.0, 200.0), (10, 1));
        assert_eq!(shape(0, 640.0, 200.0), (0, 3));
    }
}
