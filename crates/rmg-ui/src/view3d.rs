// SPDX-License-Identifier: MIT
//! The 3D view (Options ▸ 3D Display) as a native window: rMagic's replacement for Magic's
//! OpenGL `wind3d` client, which this build cannot have (no OpenGL / Tk togl).
//!
//! The geometry is the one Magic's 3D window draws: the cell flattened and turned into the
//! CIF layers of the current CIF output style (`rmg_sys::cif3d`, as `W3DCIFredisplay`);
//! each CIF layer is extruded by its tech file `render <layer> <style> <height> <thickness>`
//! line (microns) and drawn in that display style's colour. Layers without a `render`
//! line are hidden by default (in Magic they stay at height 0, thickness 0).
//!
//! Drawing is CPU projection into egui meshes: boxes, back faces dropped, faces sorted
//! far to near (painter's algorithm), simple lighting. Drag to orbit, right-drag or
//! Shift-drag to pan, wheel to zoom.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui;
use rmg_core::Magic;

/// A tech file `render` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Render {
    /// CIF layer name
    pub layer: String,
    /// display style (number or long name)
    pub style: String,
    /// top of the layer, microns
    pub height: f32,
    /// thickness, microns
    pub thick: f32,
}

/// The `render` lines of CIF output style `style` in a tech file's text.
pub fn render_lines(tech: &str, style: &str) -> Vec<Render> {
    let mut out = Vec::new();
    let (mut in_cif, mut in_style) = (false, false);
    for raw in tech.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["cifoutput"] => in_cif = true,
            ["end"] if in_cif => {
                in_cif = false;
                in_style = false;
            }
            ["style", name, ..] if in_cif => in_style = *name == style,
            ["render", layer, st, h, t] if in_cif && in_style => {
                if let (Ok(h), Ok(t)) = (h.parse(), t.parse()) {
                    out.push(Render {
                        layer: layer.to_string(),
                        style: st.to_string(),
                        height: h,
                        thick: t,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// One extruded layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// CIF layer name
    pub name: String,
    /// bottom and top, microns
    pub z: (f32, f32),
    /// colour
    pub rgb: [u8; 3],
    /// drawn
    pub visible: bool,
    /// has a `render` line
    pub rendered: bool,
    /// rectangles (x0, y0, x1, y1), microns
    pub rects: Vec<[f32; 4]>,
}

/// What the scene is built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// the whole edit cell
    Cell,
    /// the box
    Box,
}

/// The viewer.
pub struct View3d {
    /// window open
    pub open: bool,
    layers: Vec<Layer>,
    style: String,
    cell: String,
    area: Area,
    message: String,
    /// camera: yaw, pitch (radians), zoom (pixels per micron), pan (microns)
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: [f32; 3],
    /// this drag started with the stack upside down on the screen
    upside_down: bool,
    /// height exaggeration
    zscale: f32,
    /// centre of the scene (microns)
    centre: [f32; 3],
    fit: bool,
}

impl Default for View3d {
    fn default() -> Self {
        View3d {
            open: false,
            layers: Vec::new(),
            style: String::new(),
            cell: String::new(),
            area: Area::Cell,
            message: String::new(),
            yaw: -0.6,
            pitch: 0.9,
            zoom: 1.0,
            pan: [0.0; 3],
            upside_down: false,
            zscale: 1.0,
            centre: [0.0; 3],
            fit: true,
        }
    }
}

/// The most faces drawn (the rest are left out, with a note).
const MAX_FACES: usize = 300_000;

impl View3d {
    /// Open and load the scene.
    pub fn open(&mut self, magic: &Magic) {
        self.open = true;
        self.load(magic);
    }

    /// Read the geometry and the render lines from Magic.
    pub fn load(&mut self, magic: &Magic) {
        let use_box = self.area == Area::Box;
        let got = magic.run(move || {
            let style = rmg_sys::cif3d::style();
            let tiles = rmg_sys::cif3d::tiles(use_box);
            (style, tiles)
        });
        let Ok((Some(style), Some(tiles))) = got else {
            self.message = "no cell or no CIF output style".into();
            self.layers.clear();
            return;
        };
        let tech_file = magic
            .eval("tech filename")
            .map(|r| r.result.trim().to_string())
            .unwrap_or_default();
        let tech = std::fs::read_to_string(&tech_file).unwrap_or_default();
        let renders = render_lines(&tech, &style.name);
        let specs: Vec<String> = renders.iter().map(|r| r.style.clone()).collect();
        let colours: Vec<Option<[u8; 3]>> = magic
            .run(move || {
                specs
                    .iter()
                    .map(|s| rmg_sys::cif3d::render_style_rgb(s))
                    .collect()
            })
            .unwrap_or_default();
        let per_micron = 100.0 * style.expander as f32;
        let old: std::collections::HashMap<String, bool> = self
            .layers
            .iter()
            .map(|l| (l.name.clone(), l.visible))
            .collect();
        let mut layers: Vec<Layer> = style
            .layers
            .iter()
            .map(|name| {
                let r = renders.iter().position(|r| &r.layer == name);
                let (z, rgb, rendered) = match r {
                    Some(i) => {
                        let r = &renders[i];
                        (
                            (r.height - r.thick, r.height),
                            colours.get(i).copied().flatten().unwrap_or([160, 160, 160]),
                            true,
                        )
                    }
                    None => ((0.0, 0.0), [190, 190, 190], false),
                };
                Layer {
                    name: name.clone(),
                    z,
                    rgb,
                    visible: old.get(name).copied().unwrap_or(rendered),
                    rendered,
                    rects: Vec::new(),
                }
            })
            .collect();
        for (li, a, b, c, d) in tiles {
            if let Some(l) = layers.get_mut(li) {
                l.rects.push([
                    a as f32 / per_micron,
                    b as f32 / per_micron,
                    c as f32 / per_micron,
                    d as f32 / per_micron,
                ]);
            }
        }
        layers.retain(|l| !l.rects.is_empty());
        let n: usize = layers.iter().map(|l| l.rects.len()).sum();
        self.cell = magic
            .eval("cellname list self")
            .map(|r| r.result.trim().to_string())
            .unwrap_or_default();
        self.style = style.name;
        self.message = format!("{n} rectangles in {} layers", layers.len());
        self.layers = layers;
        self.fit = true;
    }

    /// Scene bounds (microns): x0, y0, x1, y1, z0, z1 of the visible layers.
    fn bounds(&self) -> Option<[f32; 6]> {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MAX, f32::MIN];
        let mut any = false;
        for l in self.layers.iter().filter(|l| l.visible) {
            for r in &l.rects {
                b[0] = b[0].min(r[0]);
                b[1] = b[1].min(r[1]);
                b[2] = b[2].max(r[2]);
                b[3] = b[3].max(r[3]);
                any = true;
            }
            b[4] = b[4].min(l.z.0);
            b[5] = b[5].max(l.z.1);
        }
        any.then_some(b)
    }

    /// Fit the scene into a `size` view: centre, zoom, and a height scale that makes the
    /// stack about a tenth of the width (layers are microns thin, cells microns wide).
    fn fit_to(&mut self, size: egui::Vec2) {
        let Some(b) = self.bounds() else { return };
        let (w, h) = ((b[2] - b[0]).max(1e-3), (b[3] - b[1]).max(1e-3));
        let stack = (b[5] - b[4]).max(1e-3);
        self.zscale = (0.1 * w.max(h) / stack).clamp(1.0, 1000.0);
        self.centre = [
            (b[0] + b[2]) / 2.0,
            (b[1] + b[3]) / 2.0,
            (b[4] + b[5]) / 2.0 * self.zscale,
        ];
        self.zoom = 0.8 * size.x.min(size.y) / w.max(h);
        self.pan = [0.0; 3];
    }

    /// Project a scene point (microns, z already scaled) to screen (and depth: larger =
    /// nearer).
    fn project(&self, p: [f32; 3], rect: egui::Rect) -> (egui::Pos2, f32) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (x, y, z) = (
            p[0] - self.centre[0] - self.pan[0],
            p[1] - self.centre[1] - self.pan[1],
            p[2] - self.centre[2] - self.pan[2],
        );
        // rotate about z (yaw), then tilt about x (pitch). At pitch 0 the camera looks down
        // from +z; at a quarter turn it looks from the side, with +z up on the screen; at half
        // a turn it looks up from below.
        let (x1, y1) = (x * cy - y * sy, x * sy + y * cy);
        let (y2, z2) = (y1 * cp + z * sp, z * cp - y1 * sp);
        let c = rect.center();
        (egui::pos2(c.x + x1 * self.zoom, c.y - y2 * self.zoom), z2)
    }

    /// Turn with the mouse, all the way round in both directions: the near side follows it.
    fn orbit_by(&mut self, d: egui::Vec2) {
        let x = if self.upside_down { -d.x } else { d.x };
        self.yaw = (self.yaw + x * 0.01).rem_euclid(TAU);
        self.pitch = (self.pitch - d.y * 0.01).rem_euclid(TAU);
    }

    /// Move the scene with the mouse, whatever the camera's direction.
    fn pan_by(&mut self, d: egui::Vec2) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // the inverse of `project`
        let (x1, y2) = (d.x / self.zoom, -d.y / self.zoom);
        let (y1, z) = (y2 * cp, y2 * sp);
        self.pan[0] -= x1 * cy + y1 * sy;
        self.pan[1] -= y1 * cy - x1 * sy;
        self.pan[2] -= z;
    }

    /// The window's contents; returns true when the scene should be reloaded.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.label(format!("{}  ({})", self.cell, self.style));
            ui.separator();
            egui::ComboBox::from_id_salt("v3d-area")
                .selected_text(match self.area {
                    Area::Cell => "Whole cell",
                    Area::Box => "Box area",
                })
                .show_ui(ui, |ui| {
                    reload |= ui
                        .selectable_value(&mut self.area, Area::Cell, "Whole cell")
                        .changed();
                    reload |= ui
                        .selectable_value(&mut self.area, Area::Box, "Box area")
                        .changed();
                });
            if ui
                .button("Refresh")
                .on_hover_text("read the layout again")
                .clicked()
            {
                reload = true;
            }
            if ui.button("Reset view").clicked() {
                self.yaw = -0.6;
                self.pitch = 0.9;
                self.fit = true;
            }
            for (name, pitch, tip) in [
                ("Top", 0.0, "look straight down"),
                ("Side", FRAC_PI_2, "look from the side"),
                ("Bottom", PI, "look up from below"),
            ] {
                if ui.button(name).on_hover_text(tip).clicked() {
                    self.yaw = 0.0;
                    self.pitch = pitch;
                }
            }
            ui.add(
                egui::Slider::new(&mut self.zscale, 1.0..=1000.0)
                    .logarithmic(true)
                    .text("height ×"),
            );
        });
        ui.horizontal_top(|ui| {
            // layers
            ui.vertical(|ui| {
                ui.set_width(170.0);
                ui.strong("Layers");
                egui::ScrollArea::vertical()
                    .id_salt("v3d-layers")
                    .show(ui, |ui| {
                        for l in &mut self.layers {
                            ui.horizontal(|ui| {
                                let (r, p) = ui
                                    .allocate_painter(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                p.rect_filled(
                                    r.rect,
                                    2.0,
                                    egui::Color32::from_rgb(l.rgb[0], l.rgb[1], l.rgb[2]),
                                );
                                ui.checkbox(&mut l.visible, &l.name)
                                    .on_hover_text(if l.rendered {
                                        format!(
                                            "{:.3} to {:.3} µm, {} rectangles",
                                            l.z.0,
                                            l.z.1,
                                            l.rects.len()
                                        )
                                    } else {
                                        format!(
                                            "no render line (height 0), {} rectangles",
                                            l.rects.len()
                                        )
                                    });
                            });
                        }
                    });
                ui.small(&self.message);
                ui.small("drag: orbit · right/Shift-drag: pan · wheel: zoom");
            });
            // the scene
            let size = ui.available_size().max(egui::vec2(200.0, 200.0));
            let (resp, painter) = ui.allocate_painter(size, egui::Sense::click_and_drag());
            let rect = resp.rect;
            if self.fit {
                self.fit_to(rect.size());
                self.fit = false;
            }
            let shift = ui.input(|i| i.modifiers.shift);
            if resp.dragged_by(egui::PointerButton::Secondary) || (shift && resp.dragged()) {
                self.pan_by(resp.drag_delta());
            } else if resp.dragged() {
                if resp.drag_started() {
                    self.upside_down = self.pitch.sin() < -1e-3;
                }
                self.orbit_by(resp.drag_delta());
            }
            if resp.hovered() {
                let s = ui.input(|i| i.smooth_scroll_delta.y);
                if s != 0.0 {
                    self.zoom *= (1.0 + s * 0.002).clamp(0.5, 2.0);
                }
            }
            // mid-dark grey: black contact styles (style 19) stay visible
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(92, 96, 104));
            let mesh = self.mesh(rect);
            painter.add(egui::Shape::mesh(mesh));
        });
        reload
    }

    /// The scene as one mesh, faces sorted far to near.
    fn mesh(&self, rect: egui::Rect) -> egui::Mesh {
        struct Face {
            depth: f32,
            pts: [egui::Pos2; 4],
            color: egui::Color32,
        }
        let mut faces: Vec<Face> = Vec::new();
        let light = |rgb: [u8; 3], f: f32| {
            egui::Color32::from_rgb(
                (f32::from(rgb[0]) * f) as u8,
                (f32::from(rgb[1]) * f) as u8,
                (f32::from(rgb[2]) * f) as u8,
            )
        };
        'outer: for l in self.layers.iter().filter(|l| l.visible) {
            let (z0, z1) = (l.z.0 * self.zscale, l.z.1 * self.zscale);
            for r in &l.rects {
                let c = [
                    [r[0], r[1], z0],
                    [r[2], r[1], z0],
                    [r[2], r[3], z0],
                    [r[0], r[3], z0],
                    [r[0], r[1], z1],
                    [r[2], r[1], z1],
                    [r[2], r[3], z1],
                    [r[0], r[3], z1],
                ];
                let p: Vec<(egui::Pos2, f32)> = c.iter().map(|&v| self.project(v, rect)).collect();
                // top, bottom and the four sides (shade by side)
                let quads: [([usize; 4], f32); 6] = [
                    ([4, 5, 6, 7], 1.0),
                    ([3, 2, 1, 0], 0.85),
                    ([0, 1, 5, 4], 0.62),
                    ([1, 2, 6, 5], 0.78),
                    ([2, 3, 7, 6], 0.55),
                    ([3, 0, 4, 7], 0.70),
                ];
                for (q, shade) in quads {
                    let pts = q.map(|i| p[i].0);
                    // back faces (clockwise on screen) are dropped
                    let area: f32 = (0..4)
                        .map(|i| {
                            let (a, b) = (pts[i], pts[(i + 1) % 4]);
                            a.x * b.y - b.x * a.y
                        })
                        .sum();
                    if area >= 0.0 {
                        continue;
                    }
                    let depth = q.iter().map(|&i| p[i].1).sum::<f32>() / 4.0;
                    faces.push(Face {
                        depth,
                        pts,
                        color: light(l.rgb, shade),
                    });
                    if faces.len() >= MAX_FACES {
                        break 'outer;
                    }
                }
            }
        }
        faces.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        let mut mesh = egui::Mesh::default();
        for f in faces {
            let base = mesh.vertices.len() as u32;
            for p in f.pts {
                mesh.colored_vertex(p, f.color);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        mesh
    }

    /// Visible layer names (replay checks).
    pub fn visible_layers(&self) -> Vec<String> {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .map(|l| l.name.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_render_lines_of_one_style() {
        let tech = "cifoutput\nstyle a\n layer CMF metal1\n render CMF 20 0.2 0.05\nstyle b\n render CMF 9 1 1\nend\nextract\n render X 1 1 1\nend\n";
        let r = render_lines(tech, "a");
        assert_eq!(
            r,
            [Render {
                layer: "CMF".into(),
                style: "20".into(),
                height: 0.2,
                thick: 0.05
            }]
        );
        assert_eq!(render_lines(tech, "b")[0].height, 1.0);
        assert!(render_lines(tech, "c").is_empty());
    }

    #[test]
    fn projects_the_top_view_onto_the_plane() {
        let mut v = View3d::default();
        v.yaw = 0.0;
        v.pitch = 0.0;
        v.zoom = 2.0;
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let (p, _) = v.project([10.0, 5.0, 0.0], rect);
        assert_eq!(p, egui::pos2(70.0, 40.0)); // +x right, +y up, 2 px per micron
    }

    #[test]
    fn turns_all_the_way_round_and_height_is_up() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let mut v = View3d::default();
        // tilted, a higher point is higher on the screen and nearer
        let (low, high) = (v.project([0.0; 3], rect), v.project([0.0, 0.0, 5.0], rect));
        assert!(high.0.y < low.0.y && high.1 > low.1);
        // half a turn is the view from below: the higher point is farther
        v.pitch = PI;
        assert!(v.project([0.0, 0.0, 5.0], rect).1 < v.project([0.0; 3], rect).1);
        // dragging never stops at an angle, and a full turn comes back
        let start = v.project([3.0, 4.0, 5.0], rect).0;
        let mut seen = 0.0f32;
        for _ in 0..100 {
            v.orbit_by(egui::vec2(TAU, TAU));
            seen = seen.max(v.pitch);
        }
        assert!(seen > 6.0);
        assert!((v.project([3.0, 4.0, 5.0], rect).0 - start).length() < 0.05);
        // panning follows the mouse from any side
        for (yaw, pitch) in [(0.0, 0.0), (1.0, 1.5), (4.0, 3.0), (2.0, 5.0)] {
            (v.yaw, v.pitch) = (yaw, pitch);
            let a = v.project([1.0, 2.0, 3.0], rect).0;
            v.pan_by(egui::vec2(7.0, -9.0));
            let b = v.project([1.0, 2.0, 3.0], rect).0;
            assert!((b - a - egui::vec2(7.0, -9.0)).length() < 1e-3);
        }
    }

    #[test]
    fn a_box_gives_its_visible_faces() {
        let mut v = View3d::default();
        v.layers.push(Layer {
            name: "CMF".into(),
            z: (0.15, 0.2),
            rgb: [100, 150, 230],
            visible: true,
            rendered: true,
            rects: vec![[0.0, 0.0, 10.0, 10.0]],
        });
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        v.fit_to(rect.size());
        let m = v.mesh(rect);
        // seen from above at an angle: the top and two or three sides
        let faces = m.indices.len() / 6;
        assert!((2..=4).contains(&faces), "{faces}");
        // straight from below: the bottom only
        (v.yaw, v.pitch) = (0.0, PI);
        assert_eq!(v.mesh(rect).indices.len() / 6, 1);
    }
}
