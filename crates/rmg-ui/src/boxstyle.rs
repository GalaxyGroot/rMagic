// SPDX-License-Identifier: MIT
//! How rMagic outlines Magic's box: its colour and thickness (Options ▸ Box Style), kept in
//! `~/.rmagic/boxstyle`.

use eframe::egui::{self, Color32};

/// The colours offered by name.
const COLORS: [(&str, [u8; 3]); 6] = [
    ("Yellow", [255, 214, 0]),
    ("Red", [230, 30, 30]),
    ("Green", [0, 170, 60]),
    ("Blue", [0, 90, 255]),
    ("Magenta", [230, 0, 200]),
    ("White", [255, 255, 255]),
];

/// The line's width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Thickness {
    Thin,
    #[default]
    Medium,
    Thick,
}

impl Thickness {
    const ALL: [(Thickness, &'static str); 3] = [
        (Thickness::Thin, "Thin"),
        (Thickness::Medium, "Medium"),
        (Thickness::Thick, "Thick"),
    ];
    /// Width in points of the coloured line and of each edge.
    fn points(self) -> (f32, f32) {
        match self {
            Thickness::Thin => (0.7, 0.7),
            Thickness::Medium => (1.4, 0.7),
            Thickness::Thick => (3.0, 1.0),
        }
    }
}

/// The outline of the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxStyle {
    pub color: [u8; 3],
    pub thickness: Thickness,
}

impl Default for BoxStyle {
    fn default() -> BoxStyle {
        BoxStyle {
            color: COLORS[0].1,
            thickness: Thickness::default(),
        }
    }
}

impl BoxStyle {
    /// Read the lines `color #rrggbb` and `thickness thin|medium|thick`; anything else is
    /// left at its default.
    fn parse(text: &str) -> BoxStyle {
        let mut s = BoxStyle::default();
        for line in text.lines() {
            match line.trim().split_once(' ') {
                Some(("color", v)) => {
                    let hex = v.trim().trim_start_matches('#');
                    if let (6, Ok(n)) = (hex.len(), u32::from_str_radix(hex, 16)) {
                        let [_, r, g, b] = n.to_be_bytes();
                        s.color = [r, g, b];
                    }
                }
                Some(("thickness", v)) => {
                    let known = Thickness::ALL
                        .iter()
                        .find(|t| t.1.eq_ignore_ascii_case(v.trim()));
                    if let Some(t) = known {
                        s.thickness = t.0;
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn text(&self) -> String {
        let [r, g, b] = self.color;
        let name = Thickness::ALL
            .iter()
            .find(|t| t.0 == self.thickness)
            .map_or("", |t| t.1);
        format!(
            "color #{r:02x}{g:02x}{b:02x}\nthickness {}\n",
            name.to_lowercase()
        )
    }

    /// The user's choice, or the default.
    pub fn load() -> BoxStyle {
        crate::help::user_path("boxstyle")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map_or_else(BoxStyle::default, |t| BoxStyle::parse(&t))
    }

    fn save(&self) -> std::io::Result<()> {
        let Some(path) = crate::help::user_path("boxstyle") else {
            return Ok(());
        };
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, self.text())
    }

    /// Outline the box `b` (left, top, right, bottom in pixels from `origin`) so that it is
    /// seen on every colour: Magic's own is a thin light line, and a fainter one outside the
    /// present shapes, where new ones are drawn. The outline lies around the box and covers
    /// nothing in it; its edges are dark, or light around a dark colour.
    pub fn draw(&self, p: &egui::Painter, origin: egui::Pos2, ppp: f32, b: [i32; 4]) {
        let at = |x: i32, y: i32| origin + egui::vec2(x as f32, y as f32) / ppp;
        let r = egui::Rect::from_min_max(at(b[0], b[1]), at(b[2], b[3]));
        // whole pixels, so that the thin lines stay sharp
        let px = |points: f32| (points * ppp).round().max(1.0) / ppp;
        let (line, edge) = self.thickness.points();
        let (line, edge) = (px(line), px(edge));
        let [cr, cg, cb] = self.color;
        for (inner, width, color) in [
            (0.0, line + 2.0 * edge, contrast(self.color, 50)),
            (edge, line, Color32::from_rgb(cr, cg, cb)),
        ] {
            let stroke = egui::Stroke::new(width, color);
            p.rect_stroke(r.expand(inner), 0.0, stroke, egui::StrokeKind::Outside);
        }
    }
}

/// Dark, or light beside a colour darker than `limit` (0 to 255).
fn contrast([r, g, b]: [u8; 3], limit: u32) -> Color32 {
    let luma = (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b)) / 1000;
    if luma < limit {
        Color32::from_gray(240)
    } else {
        Color32::from_gray(20)
    }
}

/// Options ▸ Box Style.
#[derive(Default)]
pub struct BoxStyleWindow {
    pub open: bool,
    /// changed since it was saved
    dirty: bool,
}

impl BoxStyleWindow {
    /// The window's contents: every change shows in the layout at once. True when Close was
    /// pressed.
    pub fn ui(&mut self, ui: &mut egui::Ui, style: &mut BoxStyle) -> bool {
        let before = *style;
        ui.strong("Colour");
        egui::Grid::new("box-colours").show(ui, |ui| {
            for row in COLORS.chunks(3) {
                for &(name, c) in row {
                    let text = egui::RichText::new(name).color(contrast(c, 130));
                    let mut b = egui::Button::new(text)
                        .min_size(egui::vec2(90.0, 24.0))
                        .fill(Color32::from_rgb(c[0], c[1], c[2]));
                    if style.color == c {
                        b = b.stroke(egui::Stroke::new(2.5, ui.visuals().text_color()));
                    }
                    if ui.add(b).clicked() {
                        style.color = c;
                    }
                }
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        ui.label("Or mix any colour:");
        for (v, name) in style.color.iter_mut().zip(["Red", "Green", "Blue"]) {
            ui.add(egui::Slider::new(v, 0..=255).text(name));
        }
        ui.add_space(6.0);
        ui.strong("Thickness");
        ui.horizontal(|ui| {
            for (t, name) in Thickness::ALL {
                ui.radio_value(&mut style.thickness, t, name);
            }
        });
        ui.add_space(6.0);
        // a sample: there may be no box in view
        let size = egui::vec2(300.0, 60.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, 0.0, Color32::from_gray(200));
        let metal = egui::Rect::from_min_size(rect.min + egui::vec2(150.0, 0.0), rect.size());
        p.rect_filled(metal, 0.0, Color32::from_rgb(102, 155, 238));
        let ppp = ui.ctx().pixels_per_point();
        let at = |v: f32| (v * ppp).round() as i32;
        style.draw(&p, rect.min, ppp, [at(60.0), at(15.0), at(240.0), at(45.0)]);
        ui.add_space(6.0);
        let mut close = false;
        ui.horizontal(|ui| {
            if ui.button("Reset").on_hover_text("Yellow, medium").clicked() {
                *style = BoxStyle::default();
            }
            close = ui.button("Close").clicked();
        });
        self.dirty |= *style != before;
        close
    }

    /// Replay scripts: choose the style written as in the file, `;` for a new line.
    pub fn choose(&mut self, style: &mut BoxStyle, text: &str) {
        *style = BoxStyle::parse(&text.replace(';', "\n"));
        self.dirty = true;
    }

    /// Save a changed style once the mouse is released (a colour is dragged). The error, if
    /// the file could not be written.
    pub fn save(&mut self, style: &BoxStyle, dragging: bool) -> Option<String> {
        if dragging || !std::mem::take(&mut self.dirty) {
            return None;
        }
        let e = style.save().err()?;
        Some(format!("the box style could not be saved: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_file() {
        let s = BoxStyle {
            color: [1, 0xab, 255],
            thickness: Thickness::Thick,
        };
        assert_eq!(s.text(), "color #01abff\nthickness thick\n");
        assert_eq!(BoxStyle::parse(&s.text()), s);
        // damaged lines leave the default
        for bad in ["", "color\nthickness wide", "color #12\n", "color #zzzzzz"] {
            assert_eq!(BoxStyle::parse(bad), BoxStyle::default(), "{bad:?}");
        }
    }

    #[test]
    fn edges_differ_from_the_line() {
        assert_eq!(contrast([0, 0, 0], 50), Color32::from_gray(240));
        for (name, c) in COLORS {
            assert_eq!(contrast(c, 50), Color32::from_gray(20), "{name}");
        }
    }
}
