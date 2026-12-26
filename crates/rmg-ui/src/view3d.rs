// SPDX-License-Identifier: MIT
//! The 3D view (Options ▸ 3D Display) as a native window: rMagic's replacement for Magic's
//! OpenGL `wind3d` client, which this build cannot have (no OpenGL / Tk togl).
//!
//! The geometry is the one Magic's 3D window draws: the cell flattened and turned into the
//! CIF layers of the current CIF output style (`rmg_sys::cif3d`, as `W3DCIFredisplay`);
//! each CIF layer is extruded by its tech file `render <layer> <style> <height> <thickness>`
//! line (microns, height of the bottom as in Magic) and drawn in that display style's
//! colour. Layers without a `render` line get their place from [`crate::stack`] (in Magic
//! they stay at height 0, thickness 0).
//!
//! Drawing is on the CPU: boxes, back faces dropped, simple lighting, and the nearest
//! face chosen for each pixel (a depth buffer), into a texture. Drag to orbit, right-drag or
//! Shift-drag to pan, wheel to zoom.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui;
use rmg_core::Magic;

use crate::stack::{self, Kind};

/// A tech file `render` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Render {
    /// CIF layer name
    pub layer: String,
    /// display style (number or long name)
    pub style: String,
    /// bottom of the layer, microns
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
    /// where the height comes from, for the tooltip
    pub source: &'static str,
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
    /// changes with the layers' rectangles
    generation: u64,
    /// the picture of the scene, and what it shows
    picture: Option<(Shown, egui::TextureHandle)>,
}

/// All a picture depends on.
#[derive(Clone, PartialEq)]
struct Shown {
    generation: u64,
    visible: Vec<bool>,
    camera: [f32; 10],
    size: [usize; 2],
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
            generation: 0,
            picture: None,
        }
    }
}

/// The projection as a linear map to [x, y, nearness].
struct Axes {
    origin: [f32; 3],
    centre: [f32; 3],
    x: [f32; 3],
    y: [f32; 3],
    z: [f32; 3],
}

impl Axes {
    /// The corners of a box: the bottom four, then the top four above them.
    fn box_corners(&self, r: [f32; 4], z: (f32, f32)) -> [[f32; 3]; 8] {
        let at = |x: f32, y: f32, z: f32| {
            let (x, y, z) = (x - self.centre[0], y - self.centre[1], z - self.centre[2]);
            std::array::from_fn(|i| self.origin[i] + x * self.x[i] + y * self.y[i] + z * self.z[i])
        };
        [
            at(r[0], r[1], z.0),
            at(r[2], r[1], z.0),
            at(r[2], r[3], z.0),
            at(r[0], r[3], z.0),
            at(r[0], r[1], z.1),
            at(r[2], r[1], z.1),
            at(r[2], r[3], z.1),
            at(r[0], r[3], z.1),
        ]
    }
}

/// The first and last of the pixels `from..to` whose centre is in `lo..hi`; something
/// thinner than a pixel still gets one, so that thin wires don't vanish.
fn span(lo: f32, hi: f32, from: usize, to: usize) -> Option<(usize, usize)> {
    let (mut i, mut j) = ((lo - 0.5).ceil(), (hi - 0.5).floor());
    if j < i {
        i = ((lo + hi) / 2.0).floor();
        j = i;
    }
    (j >= from as f32 && i < to as f32)
        .then(|| (i.max(from as f32) as usize, (j as usize).min(to - 1)))
}

/// Some rows of the picture, with the nearness of what is drawn in each pixel.
struct Band<'a> {
    width: usize,
    /// first row
    first: usize,
    pixels: &'a mut [egui::Color32],
    depth: Vec<f32>,
    /// a difference in nearness that counts as none
    tie: f32,
}

impl Band<'_> {
    fn end(&self) -> usize {
        self.first + self.pixels.len() / self.width
    }

    /// Whether anything with these corners may be in this band.
    fn sees(&self, p: &[[f32; 3]]) -> bool {
        let out = |i: usize, lo: f32, hi: f32| {
            p.iter().all(|p| p[i] < lo - 1.0) || p.iter().all(|p| p[i] > hi + 1.0)
        };
        !out(1, self.first as f32, self.end() as f32) && !out(0, 0.0, self.width as f32)
    }

    /// Fill a side of a box (a parallelogram) where it is nearer than what is there.
    fn face(&mut self, p: [[f32; 3]; 4], color: egui::Color32) {
        // nearness is a plane over the screen
        let edge = |i: usize| [p[i][0] - p[0][0], p[i][1] - p[0][1], p[i][2] - p[0][2]];
        let (a, b) = (edge(1), edge(3));
        let det = a[0] * b[1] - a[1] * b[0];
        let (gx, gy) = if det.abs() > 1e-6 {
            (
                (a[2] * b[1] - b[2] * a[1]) / det,
                (b[2] * a[0] - a[2] * b[0]) / det,
            )
        } else {
            (0.0, 0.0)
        };
        let range = |i: usize| {
            p.iter()
                .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[i]), h.max(p[i])))
        };
        let ((top, bottom), (far, near)) = (range(1), range(2));
        let Some((y0, y1)) = span(top, bottom, self.first, self.end()) else {
            return;
        };
        for y in y0..=y1 {
            let cy = (y as f32 + 0.5).clamp(top, bottom);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for i in 0..4 {
                let (s, e) = (p[i], p[(i + 1) % 4]);
                if cy < s[1].min(e[1]) || cy > s[1].max(e[1]) {
                    continue;
                }
                if (e[1] - s[1]).abs() < 1e-6 {
                    lo = lo.min(s[0].min(e[0]));
                    hi = hi.max(s[0].max(e[0]));
                } else {
                    let x = s[0] + (cy - s[1]) * (e[0] - s[0]) / (e[1] - s[1]);
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo > hi {
                continue;
            }
            let Some((x0, x1)) = span(lo, hi, 0, self.width) else {
                continue;
            };
            let row = (y - self.first) * self.width;
            for x in x0..=x1 {
                let d = p[0][2] + (x as f32 + 0.5 - p[0][0]) * gx + (cy - p[0][1]) * gy;
                let d = d.clamp(far, near);
                if d >= self.depth[row + x] - self.tie {
                    self.depth[row + x] = self.depth[row + x].max(d);
                    self.pixels[row + x] = color;
                }
            }
        }
    }
}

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
            let infos = rmg_sys::cif3d::layer_infos();
            (style, tiles, infos, rmg_sys::cif3d::types())
        });
        self.generation += 1;
        let Ok((Some(style), Some(tiles), infos, types)) = got else {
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
        // the file's own heights replace the defaults, layer by layer
        let given = |name: &str| renders.iter().find(|r| r.layer == name);
        let mut known = stack::layer_heights(&infos, &types, |name| {
            given(name).map(|r| (r.height, r.height + r.thick.max(0.0)))
        });
        for (t, z) in stack::extract_heights(&tech, &types) {
            // the two kinds of line may count from different levels: don't mix them
            if renders.is_empty() {
                known.insert(t, z);
            }
        }
        let places = stack::places(&infos, &types, &known);
        let per_micron = 100.0 * style.expander as f32;
        let old: std::collections::HashMap<String, bool> = self
            .layers
            .iter()
            .map(|l| (l.name.clone(), l.visible))
            .collect();
        let mut layers: Vec<Layer> = style
            .layers
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let place = places.get(i);
                let r = renders.iter().position(|r| &r.layer == name);
                let (z, rgb, source, show) = match r {
                    Some(i) => {
                        let r = &renders[i];
                        (
                            (r.height, r.height + r.thick.max(0.0)),
                            colours.get(i).copied().flatten().unwrap_or([160, 160, 160]),
                            "from the technology file",
                            true,
                        )
                    }
                    None => place.map_or(((0.0, 0.0), [190; 3], "", false), |p| {
                        // implants and markers are not material; and a file that draws
                        // some layers leaves the wells out on purpose
                        let show = match p.kind {
                            Kind::Other => false,
                            Kind::Well => renders.is_empty(),
                            _ => true,
                        };
                        let source = if p.given {
                            "from the technology file"
                        } else {
                            "default: the technology file gives no height"
                        };
                        (p.z, p.rgb, source, show)
                    }),
                };
                // often the colour of the diffusion in it, which would then not be seen
                let well = place.is_some_and(|p| p.kind == Kind::Well);
                let rgb = if well { rgb.map(|c| 130 + c / 2) } else { rgb };
                Layer {
                    name: name.clone(),
                    z,
                    rgb,
                    visible: old.get(name).copied().unwrap_or(show),
                    source,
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
        let mut temporary = infos
            .iter()
            .map(|l| l.temporary && given(&l.name).is_none());
        layers.retain(|l| !temporary.next().unwrap_or(false) && !l.rects.is_empty());
        let n: usize = layers.iter().map(|l| l.rects.len()).sum();
        self.cell = magic
            .eval("cellname list self")
            .map(|r| r.result.trim().to_string())
            .unwrap_or_default();
        self.style = style.name;
        self.message = format!("{n} rectangles in {} layers", layers.len());
        if layers
            .iter()
            .any(|l| l.visible && l.source.starts_with("default"))
        {
            self.message += if known.is_empty() {
                "\ndefault heights: this technology gives none"
            } else {
                "\nsome heights are defaults (point at a layer)"
            };
        }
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
                                ui.checkbox(&mut l.visible, &l.name).on_hover_text(format!(
                                    "{:.3} to {:.3} µm ({}), {} rectangles",
                                    l.z.0,
                                    l.z.1,
                                    l.source,
                                    l.rects.len()
                                ));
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
            let ppp = ui.ctx().pixels_per_point();
            let texture = self.texture(ui.ctx(), rect.size(), ppp);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(texture, rect, uv, egui::Color32::WHITE);
        });
        reload
    }

    /// The picture of the scene, drawn again only when something changed.
    fn texture(&mut self, ctx: &egui::Context, size: egui::Vec2, ppp: f32) -> egui::TextureId {
        let shown = Shown {
            generation: self.generation,
            visible: self.layers.iter().map(|l| l.visible).collect(),
            camera: [
                self.yaw,
                self.pitch,
                self.zoom,
                self.zscale,
                self.pan[0],
                self.pan[1],
                self.pan[2],
                self.centre[0],
                self.centre[1],
                self.centre[2],
            ],
            size: [
                (size.x * ppp).round().clamp(1.0, 8192.0) as usize,
                (size.y * ppp).round().clamp(1.0, 8192.0) as usize,
            ],
        };
        if let Some((s, t)) = &self.picture {
            if *s == shown {
                return t.id();
            }
        }
        let image = self.draw(shown.size, ppp);
        let options = egui::TextureOptions::NEAREST;
        let t = match self.picture.take() {
            Some((_, mut t)) => {
                t.set(image, options);
                t
            }
            None => ctx.load_texture("view3d", image, options),
        };
        let id = t.id();
        self.picture = Some((shown, t));
        id
    }

    /// Draw the scene: for each pixel the nearest face.
    fn draw(&self, size: [usize; 2], ppp: f32) -> egui::ColorImage {
        // mid-dark grey: black contact styles (style 19) stay visible
        let mut pixels = vec![egui::Color32::from_rgb(92, 96, 104); size[0] * size[1]];
        let mut axes = self.camera_axes(size);
        for a in [&mut axes.x, &mut axes.y, &mut axes.z] {
            a[0] *= ppp;
            a[1] *= ppp;
        }
        for (o, s) in axes.origin.iter_mut().zip(size) {
            *o = s as f32 / 2.0 + (*o - s as f32 / 2.0) * ppp;
        }
        let sides = self.sides();
        // from the bottom up, and at the same height the upper layer wins: diffusion often
        // ends where its well does
        let mut layers: Vec<&Layer> = self.layers.iter().filter(|l| l.visible).collect();
        layers.sort_by(|a, b| a.z.0.total_cmp(&b.z.0));
        let stack = self.bounds().map_or(1.0, |b| b[5] - b[4]);
        let tie = 1e-3 * stack * self.zscale;
        // each thread draws a band of the picture
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(16));
        let rows = size[1].div_ceil(threads).max(1);
        std::thread::scope(|t| {
            for (n, band) in pixels.chunks_mut(rows * size[0]).enumerate() {
                let (axes, sides, layers) = (&axes, &sides, &layers);
                t.spawn(move || {
                    let mut band = Band {
                        width: size[0],
                        first: n * rows,
                        depth: vec![f32::NEG_INFINITY; band.len()],
                        pixels: band,
                        tie,
                    };
                    for l in layers {
                        let z = (l.z.0 * self.zscale, l.z.1 * self.zscale);
                        let colours: Vec<egui::Color32> = sides
                            .iter()
                            .map(|(_, f)| {
                                let c = l.rgb.map(|c| (f32::from(c) * f) as u8);
                                egui::Color32::from_rgb(c[0], c[1], c[2])
                            })
                            .collect();
                        for r in &l.rects {
                            let p = axes.box_corners(*r, z);
                            if band.sees(&p) {
                                for ((q, _), c) in sides.iter().zip(&colours) {
                                    band.face(q.map(|i| p[i]), *c);
                                }
                            }
                        }
                    }
                });
            }
        });
        egui::ColorImage::new(size, pixels)
    }

    /// The sides of a box that face the camera (the same for all boxes): corners and light.
    fn sides(&self) -> Vec<([usize; 4], f32)> {
        // top, bottom and the four sides (shade by side)
        let quads: [([usize; 4], f32); 6] = [
            ([4, 5, 6, 7], 1.0),
            ([3, 2, 1, 0], 0.85),
            ([0, 1, 5, 4], 0.62),
            ([1, 2, 6, 5], 0.78),
            ([2, 3, 7, 6], 0.55),
            ([3, 0, 4, 7], 0.70),
        ];
        let c = self.camera_axes([1, 1]);
        let p = c.box_corners([0.0, 0.0, 1.0, 1.0], (0.0, 1.0));
        let size = c.x[0].hypot(c.x[1]) + c.y[0].hypot(c.y[1]) + c.z[0].hypot(c.z[1]);
        quads
            .into_iter()
            .filter(|(q, _)| {
                let area: f32 = (0..4)
                    .map(|i| {
                        let (a, b) = (p[q[i]], p[q[(i + 1) % 4]]);
                        a[0] * b[1] - b[0] * a[1]
                    })
                    .sum();
                area < -1e-6 * size * size
            })
            .collect()
    }

    /// The projection to a picture of `size` pixels, as one linear map: [x, y, nearness].
    fn camera_axes(&self, size: [usize; 2]) -> Axes {
        let points = egui::vec2(size[0] as f32, size[1] as f32);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, points);
        let at = |d: [f32; 3]| {
            let c = self.centre;
            let (p, z) = self.project([c[0] + d[0], c[1] + d[1], c[2] + d[2]], rect);
            [p.x, p.y, z]
        };
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let m = self.zoom;
        Axes {
            origin: at([0.0; 3]),
            centre: self.centre,
            x: [cy * m, -sy * cp * m, -sy * sp],
            y: [-sy * m, -cy * cp * m, -cy * sp],
            z: [0.0, -sp * m, cp],
        }
    }

    /// The layers of the scene, in the CIF style's order.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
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
            source: "",
            rects: vec![[0.0, 0.0, 10.0, 10.0]],
        });
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        v.fit_to(rect.size());
        // seen from above at an angle: the top and two or three sides
        let faces = v.sides().len();
        assert!((2..=4).contains(&faces), "{faces}");
        // straight from below: the bottom only
        (v.yaw, v.pitch) = (0.0, PI);
        assert_eq!(v.sides().len(), 1);
    }

    #[test]
    fn the_nearest_layer_is_in_front() {
        // a long wire below and a small one above it near its end: sorting whole faces by
        // their middle gets this wrong from some sides
        let layer = |z, rgb, r: [f32; 4]| Layer {
            name: String::new(),
            z,
            rgb,
            visible: true,
            source: "",
            rects: vec![r],
        };
        let mut v = View3d::default();
        v.layers
            .push(layer((2.0, 3.0), [0, 250, 0], [90.0, -1.0, 92.0, 11.0]));
        v.layers
            .push(layer((0.0, 1.0), [250, 0, 0], [0.0, 0.0, 100.0, 10.0]));
        let size = egui::vec2(400.0, 300.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        v.fit_to(size);
        let look = |v: &View3d, z: f32| {
            let (p, _) = v.project([91.0, 5.0, z * v.zscale], rect);
            v.draw([400, 300], 1.0).pixels()[p.y as usize * 400 + p.x as usize]
        };
        for yaw in 0..12 {
            v.yaw = yaw as f32 * TAU / 12.0;
            for pitch in [0.0, 0.4, 0.9, 1.2] {
                v.pitch = pitch;
                let c = look(&v, 3.0);
                assert!(c.g() > 100 && c.r() == 0, "{yaw} {pitch}: {c:?}");
            }
            v.pitch = PI;
            assert!(look(&v, 0.0).r() > 100, "from below: the lower wire");
        }
        // the well's top is where the diffusion's is: the diffusion is seen, all of it
        let mut v = View3d::default();
        v.layers
            .push(layer((-0.15, 0.0), [250, 0, 0], [20.0, 20.0, 80.0, 60.0]));
        v.layers
            .push(layer((-0.2, 0.0), [0, 250, 0], [0.0, 0.0, 100.0, 80.0]));
        v.fit_to(size);
        for x in 22..78 {
            let (p, _) = v.project([x as f32, 40.0, 0.0], rect);
            let i = p.y as usize * 400 + p.x as usize;
            assert!(v.draw([400, 300], 1.0).pixels()[i].r() > 200, "{x}");
        }
        // off the screen or far too large: no panic
        (v.zoom, v.pan) = (1e6, [1e5, 3.0, 0.0]);
        v.draw([400, 300], 1.0);
    }
}
