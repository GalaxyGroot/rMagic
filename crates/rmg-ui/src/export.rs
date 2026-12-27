// SPDX-License-Identifier: MIT
//! File ▸ Export Window: the format, the part of the layout, the page and the background,
//! with a preview of the file. The layout is drawn off screen (`rmg_driver::draw_layout`), so
//! the window behind keeps its view.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use rmg_core::Handle;
use rmg_driver::export::Sheet;
use rmg_driver::{Area, Draw, Drawing};
use rmg_mcp::export as write;

/// A file format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Pdf,
    Svg,
    Eps,
    Ps,
    Png,
}

impl Format {
    /// Each with its extension, name and use.
    const ALL: [(Format, &'static str, &'static str, &'static str); 5] = [
        (Format::Pdf, "pdf", "PDF", "for papers and slides"),
        (
            Format::Svg,
            "svg",
            "SVG",
            "for the web and drawing programs",
        ),
        (
            Format::Eps,
            "eps",
            "EPS",
            "a picture for LaTeX; layers are not transparent",
        ),
        (
            Format::Ps,
            "ps",
            "PS",
            "a page to print; layers are not transparent",
        ),
        (Format::Png, "png", "PNG", "pixels, for slides and chat"),
    ];

    fn row(self) -> (&'static str, &'static str) {
        let r = Format::ALL.iter().find(|f| f.0 == self);
        r.map_or(("pdf", "PDF"), |f| (f.1, f.2))
    }

    fn of_path(p: &Path) -> Option<Format> {
        let e = p.extension()?.to_str()?;
        let known = Format::ALL.iter().find(|f| f.1.eq_ignore_ascii_case(e));
        known.map(|f| f.0)
    }

    /// Whether the file can be a sheet of paper.
    fn has_page(self) -> bool {
        matches!(self, Format::Pdf | Format::Ps)
    }
}

/// The Page line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Paper {
    #[default]
    Fit,
    A4,
    Letter,
}

fn sheet(format: Format, paper: Paper, landscape: bool) -> Sheet {
    match paper {
        Paper::A4 if format.has_page() => Sheet::A4 { landscape },
        Paper::Letter if format.has_page() => Sheet::Letter { landscape },
        _ => Sheet::Fit,
    }
}

/// The file to write for the path chosen, and its format: a known extension decides,
/// anything else gets the extension of `format`.
fn target(path: &Path, format: Format) -> (PathBuf, Format) {
    match Format::of_path(path) {
        Some(f) => (path.to_path_buf(), f),
        None => {
            let mut p = path.as_os_str().to_owned();
            p.push(".");
            p.push(format.row().0);
            (p.into(), format)
        }
    }
}

/// A drawing as a file.
fn encode(d: &Drawing, format: Format, sheet: Sheet) -> Result<Vec<u8>, String> {
    let vector = match format {
        Format::Pdf => write::Format::Pdf,
        Format::Svg => write::Format::Svg,
        Format::Eps => write::Format::Eps,
        Format::Ps => write::Format::Ps,
        Format::Png => return png(d).map_err(|e| e.to_string()),
    };
    Ok(write::encode(&d.rec, vector, sheet))
}

fn png(d: &Drawing) -> Result<Vec<u8>, png::EncodingError> {
    let side = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, side(d.rec.w), side(d.rec.h));
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header()?;
    w.write_image_data(&d.rgb)?;
    w.finish()?;
    Ok(out)
}

/// The size of a page of `size` in `room`, with its shape kept.
fn fitted(size: egui::Vec2, room: egui::Vec2) -> egui::Vec2 {
    let room = room.max(egui::vec2(100.0, 80.0));
    size * (room.x / size.x.max(1.0)).min(room.y / size.y.max(1.0))
}

struct Preview {
    wid: i32,
    draw: Draw,
    /// the picture, and whether the grid is in it
    picture: Result<(egui::TextureHandle, bool), String>,
    /// how long Magic took
    took: Duration,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Export,
    Close,
}

/// The Export window; its choices are kept while rMagic runs.
pub struct ExportWindow {
    pub open: bool,
    pub format: Format,
    paper: Paper,
    landscape: bool,
    /// Portrait or Landscape was chosen by the user; until then the drawing's shape decides
    turned: bool,
    area: Area,
    as_on_screen: bool,
    labels: bool,
    grid: bool,
    show_box: bool,
    preview: Option<Preview>,
    /// the pointer was in the window
    entered: bool,
    msg: Result<String, String>,
}

impl Default for ExportWindow {
    fn default() -> Self {
        ExportWindow {
            open: false,
            format: Format::default(),
            paper: Paper::default(),
            landscape: false,
            turned: false,
            area: Area::default(),
            as_on_screen: false,
            labels: true,
            grid: false,
            show_box: false,
            preview: None,
            entered: false,
            msg: Ok(String::new()),
        }
    }
}

impl ExportWindow {
    pub fn show(&mut self) {
        self.open = true;
        self.preview = None;
        self.turned = false;
        self.msg = Ok(String::new());
    }

    /// `outline`: the colour of Magic's box.
    fn draw(&self, outline: [u8; 3]) -> Draw {
        Draw {
            area: self.area,
            white: !self.as_on_screen,
            labels: self.labels,
            grid: self.grid,
            outline: self.show_box.then_some(outline),
        }
    }

    /// Draw the preview again if something changed.
    fn refresh(&mut self, ctx: &egui::Context, magic: &Handle, wid: i32, draw: Draw) {
        let same = |p: &Preview| p.wid == wid && p.draw == draw;
        if self.preview.as_ref().is_some_and(same) {
            return;
        }
        let start = Instant::now();
        let picture = write::draw(magic, wid, draw).map(|d| {
            if !self.turned {
                self.landscape = d.rec.w > d.rec.h;
            }
            let options = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            let image = egui::ColorImage::from_rgb([d.rec.w, d.rec.h], &d.rgb);
            (ctx.load_texture("export-preview", image, options), d.grid)
        });
        self.preview = Some(Preview {
            wid,
            draw,
            picture,
            took: start.elapsed(),
        });
    }

    /// The window's contents, for window `wid` (`layout`: it shows a layout).
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        magic: &Handle,
        (wid, layout): (i32, bool),
        outline: [u8; 3],
    ) -> Option<Press> {
        // coming back from the layout, which may have changed; not if it is slow to draw
        let here = ui.ui_contains_pointer();
        if here && !std::mem::replace(&mut self.entered, here) {
            self.preview
                .take_if(|p| p.took < Duration::from_millis(300));
        }
        self.entered = here;

        egui::Grid::new("export-options")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| self.options(ui, layout));
        self.refresh(ui.ctx(), magic, wid, self.draw(outline));

        ui.add_space(6.0);
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        // the note and the buttons below stay in the window
        let room = if ui.is_sizing_pass() {
            egui::vec2(520.0, 280.0)
        } else {
            ui.available_size() - egui::vec2(0.0, 2.0 * row + 10.0)
        };
        let picture = self.preview.as_ref().map(|p| &p.picture);
        let (area, _) = ui.allocate_exact_size(room, egui::Sense::hover());
        match picture {
            Some(Ok((t, _))) => self.paper(ui, area, t),
            Some(Err(e)) => {
                ui.painter().text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    e,
                    egui::TextStyle::Body.resolve(ui.style()),
                    ui.visuals().warn_fg_color,
                );
            }
            None => {}
        }
        let ready = matches!(picture, Some(Ok(_)));
        let no_grid = self.grid && matches!(picture, Some(Ok((_, false))));
        // always one line, so that the window keeps its size
        let note = match &self.msg {
            Ok(m) if m.is_empty() && no_grid => {
                egui::RichText::new("The grid is too fine to show: set a larger one").weak()
            }
            Ok(m) => egui::RichText::new(m.as_str()).weak(),
            Err(e) => egui::RichText::new(e).color(ui.visuals().error_fg_color),
        };
        ui.add(egui::Label::new(note).truncate());
        let mut press = None;
        ui.horizontal(|ui| {
            let text = format!("Export {}...", self.format.row().1);
            if ui.add_enabled(ready, egui::Button::new(text)).clicked() {
                press = Some(Press::Export);
            }
            if ui.button("Close").clicked() {
                press = Some(Press::Close);
            }
        });
        press
    }

    fn options(&mut self, ui: &mut egui::Ui, layout: bool) {
        ui.strong("Format");
        ui.vertical(|ui| {
            for (f, _, name, hint) in Format::ALL {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.format, f, name);
                    ui.weak(hint);
                });
            }
        });
        ui.end_row();

        ui.strong("Area");
        ui.add_enabled_ui(layout, |ui| {
            ui.horizontal(|ui| {
                for (a, name) in [
                    (Area::Cell, "Whole cell"),
                    (Area::View, "Current view"),
                    (Area::Box, "Inside the box"),
                ] {
                    ui.radio_value(&mut self.area, a, name);
                }
            });
        });
        ui.end_row();

        ui.strong("Page");
        let paged = self.format.has_page();
        ui.add_enabled_ui(paged, |ui| {
            // a format without a page keeps the choice, but shows what it does
            let mut fit = Paper::Fit;
            let paper = if paged { &mut self.paper } else { &mut fit };
            ui.horizontal(|ui| {
                for (p, name) in [
                    (Paper::Fit, "Fit to layout"),
                    (Paper::A4, "A4"),
                    (Paper::Letter, "Letter"),
                ] {
                    ui.radio_value(paper, p, name)
                        .on_disabled_hover_text("For PDF and PS");
                }
                ui.add_space(12.0);
                ui.add_enabled_ui(*paper != Paper::Fit, |ui| {
                    for (v, name) in [(false, "Portrait"), (true, "Landscape")] {
                        let r = ui
                            .radio_value(&mut self.landscape, v, name)
                            .on_disabled_hover_text("For A4 and Letter");
                        self.turned |= r.clicked();
                    }
                });
            });
        });
        ui.end_row();

        ui.strong("Background");
        ui.add_enabled_ui(layout, |ui| {
            ui.horizontal(|ui| {
                for (v, name) in [(false, "White"), (true, "As on screen")] {
                    ui.radio_value(&mut self.as_on_screen, v, name);
                }
            });
        });
        ui.end_row();

        ui.strong("Show");
        ui.add_enabled_ui(layout, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.labels, "Labels");
                ui.checkbox(&mut self.grid, "Grid");
                ui.checkbox(&mut self.show_box, "Box");
            });
        });
        ui.end_row();
    }

    /// The page in `area`, with the drawing where the file has it.
    fn paper(&self, ui: &egui::Ui, area: egui::Rect, t: &egui::TextureHandle) {
        let plot = t.resolution_vec2();
        let on = sheet(self.format, self.paper, self.landscape).place(plot.x.into(), plot.y.into());
        let page = egui::vec2(on.page.0 as f32, on.page.1 as f32);
        let r = egui::Rect::from_center_size(area.center(), fitted(page, area.size()));
        let p = ui.painter();
        p.rect_filled(r, 0.0, egui::Color32::WHITE);
        let k = on.scale as f32 * r.width() / page.x;
        let at = egui::Rect::from_center_size(r.center(), plot * k);
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        p.image(t.id(), at, whole, egui::Color32::WHITE);
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        p.rect_stroke(r, 0.0, line, egui::StrokeKind::Outside);
    }

    /// The name to suggest for cell `cell`.
    pub fn file_name(&self, cell: &str) -> String {
        let cell = cell.rsplit(['/', '\\']).next().unwrap_or(cell);
        let cell = cell.replace([':', '*', '?', '"', '<', '>', '|', '{', '}'], "");
        let cell = if cell.is_empty() { "layout" } else { &cell };
        format!("{cell}.{}", self.format.row().0)
    }

    /// Write the file, drawn anew. The message for the status bar.
    pub fn save(&mut self, magic: &Handle, wid: i32, outline: [u8; 3], path: &Path) -> String {
        let (path, format) = target(path, self.format);
        let sheet = sheet(format, self.paper, self.landscape);
        let r = write::draw(magic, wid, self.draw(outline))
            .and_then(|d| encode(&d, format, sheet))
            .and_then(|data| {
                std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))
            });
        self.msg = match r {
            Ok(()) => Ok(format!("Exported {}", path.display())),
            Err(e) => Err(format!("Not exported: {e}")),
        };
        self.msg.clone().unwrap_or_else(|e| e)
    }

    /// Replay scripts: choose by name, as on the buttons (`a4 landscape box`).
    pub fn choose(&mut self, words: &str) {
        for w in words.split_whitespace() {
            if let Some(f) = Format::ALL.iter().find(|f| f.1 == w) {
                self.format = f.0;
                continue;
            }
            match w {
                "cell" => self.area = Area::Cell,
                "view" => self.area = Area::View,
                "inside" => self.area = Area::Box,
                "fit" => self.paper = Paper::Fit,
                "a4" => self.paper = Paper::A4,
                "letter" => self.paper = Paper::Letter,
                "portrait" | "landscape" => {
                    self.landscape = w == "landscape";
                    self.turned = true;
                }
                "white" | "screen" => self.as_on_screen = w == "screen",
                "labels" => self.labels = !self.labels,
                "grid" => self.grid = !self.grid,
                "box" => self.show_box = !self.show_box,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_typed_name_decides() {
        let t = |p: &str| {
            let (p, f) = target(Path::new(p), Format::Pdf);
            (p.to_string_lossy().into_owned(), f)
        };
        assert_eq!(t("inv"), ("inv.pdf".into(), Format::Pdf));
        assert_eq!(t("inv.PNG"), ("inv.PNG".into(), Format::Png));
        // a dot in the name is not a format
        assert_eq!(t("inv.v2"), ("inv.v2.pdf".into(), Format::Pdf));
    }

    #[test]
    fn suggested_names() {
        let mut w = ExportWindow::default();
        assert_eq!(w.file_name("C:/lib/inv"), "inv.pdf");
        w.choose("svg");
        assert_eq!(w.file_name("(UNNAMED)"), "(UNNAMED).svg");
        assert_eq!(w.file_name(""), "layout.svg");
    }

    #[test]
    fn only_pdf_and_ps_have_paper() {
        let a4 = Sheet::A4 { landscape: true };
        for (f, ..) in Format::ALL {
            let paper = matches!(f, Format::Pdf | Format::Ps);
            let want = if paper { a4 } else { Sheet::Fit };
            assert_eq!(sheet(f, Paper::A4, true), want, "{f:?}");
        }
    }

    #[test]
    fn png_file() {
        let d = Drawing {
            rec: rmg_driver::export::Recording {
                w: 2,
                h: 1,
                ..Default::default()
            },
            rgb: vec![1, 2, 3, 4, 5, 6],
            grid: false,
        };
        let data = png(&d).expect("png");
        let mut r = png::Decoder::new(std::io::Cursor::new(&data))
            .read_info()
            .expect("info");
        let mut px = vec![0; 6];
        r.next_frame(&mut px).expect("pixels");
        assert_eq!((r.info().width, r.info().height), (2, 1));
        assert_eq!(px, d.rgb);
    }
}
