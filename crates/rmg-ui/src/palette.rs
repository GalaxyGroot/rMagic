// SPDX-License-Identifier: MIT
//! The layer palette (Magic's toolbar, `tcltk/toolbar.tcl`; P5-4).
//!
//! Entries: `errors labels subcell` + `tech layer *` (or only unlocked layers with
//! "Toolbar Hide Locked"). Icons are drawn by Magic's display styles through rMagic's
//! driver exactly as Magic's Tk layer images (`rmg_driver::layer_icon`); locked layers use
//! the pale styles. Bindings as in toolbar.tcl: Button-1 `see <layer>`, Button-3
//! `see no <layer>`, Button-2 `paint`, Shift-Button-2 `erase`; keys over an entry:
//! p paint, e erase, s/S select more/less area, l lock, u unlock.

use eframe::egui;
use rmg_core::Magic;

/// A user action on a palette entry (toolbar.tcl's bindings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Button-1
    Click,
    /// Button-3
    RightClick,
    /// Button-2 (with Shift: erase)
    MiddleClick { shift: bool },
    /// a key pressed over the entry (with Shift for `S`)
    Key { key: char, shift: bool },
}

/// The Magic command for `act` on layer `n` (as toolbar.tcl binds it), if any.
pub fn command(n: &str, locked: bool, act: Act) -> Option<String> {
    Some(match (act, locked) {
        (Act::Click, _) => format!("see {n}"),
        (Act::RightClick, _) => format!("see no {n}"),
        (Act::MiddleClick { shift: false }, false) => format!("paint {n}"),
        (Act::MiddleClick { shift: true }, false) => format!("erase {n}"),
        (Act::Key { key: 'u', .. }, true) => format!("tech unlock {n}"),
        (Act::Key { key: 'p', .. }, false) => format!("paint {n}"),
        (Act::Key { key: 'e', .. }, false) => format!("erase {n}"),
        (
            Act::Key {
                key: 's',
                shift: false,
            },
            false,
        ) => format!("select more area {n}"),
        (
            Act::Key {
                key: 's',
                shift: true,
            },
            false,
        ) => format!("select less area {n}"),
        (Act::Key { key: 'l', .. }, false) => format!("tech lock {n}"),
        _ => return None,
    })
}

/// One palette entry.
pub struct Entry {
    /// layer name (as Magic's `tech layer *`)
    pub name: String,
    /// locked (`tech locked`)
    pub locked: bool,
    /// home plane (number, name, is a contact / via); None for errors / labels / subcell
    pub plane: Option<(i32, String, bool)>,
    icon: Option<egui::TextureHandle>,
}

/// How the palette shows the layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// one column: square and name (explanation in the tooltip)
    #[default]
    List,
    /// squares in 2 or 3 columns; name and explanation as a tooltip
    Grid,
}

/// The order of the layers in the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// Magic's order: the tech file's, `./<tech>_toolbars.tcl` or the Reorder dialog's
    #[default]
    Tech,
    /// by name, A to Z
    AZ,
    /// by name, Z to A
    ZA,
}

/// errors, labels and subcell are not layers: they stay first in every order.
const SPECIAL: [&str; 3] = ["errors", "labels", "subcell"];

/// The entries' names in `sort` order (the special entries first, in Magic's order).
pub fn sorted_names(names: &[&str], sort: Sort) -> Vec<String> {
    let (mut special, mut layers): (Vec<&str>, Vec<&str>) =
        names.iter().copied().partition(|n| SPECIAL.contains(n));
    special.sort_by_key(|n| SPECIAL.iter().position(|s| s == n));
    match sort {
        Sort::Tech => {}
        Sort::AZ => layers.sort_by_key(|n| n.to_lowercase()),
        Sort::ZA => {
            layers.sort_by_key(|n| n.to_lowercase());
            layers.reverse();
        }
    }
    special
        .into_iter()
        .chain(layers)
        .map(String::from)
        .collect()
}

/// The title of a plane's group: "Metal 1 + vias", "Active + contacts", "Well".
fn group_title(plane: &str, has_contact: bool) -> String {
    let (word, num) = plane.split_at(plane.trim_end_matches(|c: char| c.is_ascii_digit()).len());
    let mut t = word.to_string();
    if let Some(f) = t.get(..1) {
        t = f.to_uppercase() + &t[1..];
    }
    if !num.is_empty() {
        t = format!("{t} {num}");
    }
    if has_contact {
        t.push_str(if word.eq_ignore_ascii_case("metal") {
            " + vias"
        } else {
            " + contacts"
        });
    }
    t
}

/// A layer name with its home plane (number, name, is a contact / via), for [`groups`].
pub type LayerPlane<'a> = (&'a str, Option<(i32, &'a str, bool)>);

/// The panel's groups: (title, names) in order. Not grouped: one group with no title.
/// Grouped: "General" (errors, labels, subcell) first, then one group per plane in
/// Magic's plane order; `sort` applies within each group.
pub fn groups(entries: &[LayerPlane], sort: Sort, group: bool) -> Vec<(String, Vec<String>)> {
    let names: Vec<&str> = entries.iter().map(|e| e.0).collect();
    let order = sorted_names(&names, sort);
    if !group {
        return vec![(String::new(), order)];
    }
    // Magic's hint planes (mhint, fhint, rhint: magnet, fence, rotate) are not mask layers:
    // their pseudo-layers join errors / labels / subcell in "General"
    let plane_of = |n: &str| {
        entries
            .iter()
            .find(|e| e.0 == n)
            .and_then(|e| e.1)
            .filter(|(_, name, _)| !name.ends_with("hint"))
    };
    let mut planes: Vec<(i32, &str)> = entries
        .iter()
        .filter_map(|e| e.1.map(|(p, name, _)| (p, name)))
        .filter(|(_, name)| !name.ends_with("hint"))
        .collect();
    planes.sort();
    planes.dedup();
    let mut out = Vec::new();
    let general: Vec<String> = order
        .iter()
        .filter(|n| plane_of(n).is_none())
        .cloned()
        .collect();
    if !general.is_empty() {
        out.push(("General".to_string(), general));
    }
    for (p, pname) in planes {
        let members: Vec<String> = order
            .iter()
            .filter(|n| plane_of(n).is_some_and(|(q, _, _)| q == p))
            .cloned()
            .collect();
        let has_contact = members
            .iter()
            .any(|n| plane_of(n).is_some_and(|(_, _, c)| c));
        if !members.is_empty() {
            out.push((group_title(pname, has_contact), members));
        }
    }
    out
}

/// Group box: inner margin (points) and the title's font size factor.
const FRAME_PAD: f32 = 5.0;

/// A group box: a thin rounded frame around `add`'s contents with `title` on its top
/// edge (as a Tk labelframe / HTML fieldset).
fn group_frame(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let color = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(title.to_string(), font, color);
    let th = galley.size().y;
    ui.add_space(th * 0.5 + 1.0); // room for the upper half of the title
    let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let resp = egui::Frame::NONE
        .stroke(egui::Stroke::new(1.0, line))
        .corner_radius(4.0)
        .inner_margin(egui::Margin {
            left: FRAME_PAD as i8,
            right: FRAME_PAD as i8,
            top: (th * 0.5 + 3.0) as i8,
            bottom: FRAME_PAD as i8,
        })
        .show(ui, |ui| {
            // every box spans the panel, so the boxes line up
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .response;
    // the title over the top edge, on the panel's background so the line stops at it
    let pos = resp.rect.left_top() + egui::vec2(8.0, -th * 0.5);
    let bg = egui::Rect::from_min_size(
        pos - egui::vec2(3.0, 0.0),
        galley.size() + egui::vec2(6.0, 0.0),
    );
    ui.painter().rect_filled(bg, 0.0, ui.visuals().panel_fill);
    ui.painter().galley(pos, galley, color);
    ui.add_space(2.0);
}

/// Size of the squares in points (list, grid); icons are rendered for the larger.
const LIST_SQ: f32 = 18.0;
const GRID_SQ: f32 = 24.0;
/// Width of the raised (3-D) edge around a square, as Tk's button relief (points).
const BEVEL: f32 = 2.0;
/// Gap between grid squares (points).
const GRID_GAP: f32 = 2.0;

/// The palette.
#[derive(Default)]
pub struct Palette {
    /// entries in toolbar order
    pub entries: Vec<Entry>,
    /// shown (Options ▸ Toolbar)
    pub show: bool,
    /// Options ▸ Toolbar Hide Locked
    pub hide_locked: bool,
    /// list or grid
    pub mode: Mode,
    /// tech order, A–Z or Z–A
    pub sort: Sort,
    /// grouped by plane (each metal with its vias, ...)
    pub group: bool,
    /// the Layer Manager's active layer (outlined in the panel)
    pub active: Option<String>,
    /// icon size in physical pixels used for the textures
    pub(crate) built_px: i32,
    /// order chosen in the Reorder layers dialog (overrides the default list)
    pub order: Option<Vec<String>>,
}

impl Palette {
    /// Build (or rebuild, e.g. after `tech load`) the entries and icons.
    pub fn build(&mut self, magic: &Magic, ctx: &egui::Context) {
        let px = (GRID_SQ * ctx.pixels_per_point()).round() as i32;
        // toolbar.tcl: `current_toolbar` from ./<tech>_toolbars.tcl if that file exists,
        // else errors/labels/subcell + all layers (+ only unlocked with Hide Locked)
        let names = match &self.order {
            Some(o) => o.join(" "),
            None => magic
                .eval(
                    "set rmg_l [concat {errors labels subcell} [tech layer *]]; \
                     if {[file exists ./[tech name]_toolbars.tcl]} { \
                     source ./[tech name]_toolbars.tcl; set rmg_l $current_toolbar }; set rmg_l",
                )
                .map(|r| r.result)
                .unwrap_or_default(),
        };
        let locked = magic
            .eval("tech locked")
            .map(|r| r.result)
            .unwrap_or_default();
        let locked: Vec<&str> = locked.split_whitespace().collect();
        self.entries.clear();
        for name in names.split_whitespace() {
            let is_locked = locked.contains(&name);
            let n = name.to_string();
            let pixels = magic
                .run(move || rmg_driver::layer_icon(&n, px, is_locked))
                .ok()
                .flatten();
            let size = usize::try_from(px).unwrap_or(1);
            let icon = pixels.map(|p| {
                ctx.load_texture(
                    format!("layer-{name}-{is_locked}"),
                    egui::ColorImage::from_rgb([size, size], &p),
                    egui::TextureOptions::LINEAR,
                )
            });
            let n2 = name.to_string();
            let plane = magic
                .run(move || rmg_driver::layer_plane(&n2))
                .ok()
                .flatten();
            self.entries.push(Entry {
                name: name.to_string(),
                locked: is_locked,
                plane,
                icon,
            });
        }
        self.built_px = px;
    }

    /// Panel width (points) that fits the contents. List: the square and the longest
    /// layer name. Grid: as Magic's Tk toolbar, the fewest columns that let all squares fit
    /// the panel's height `height` (so the squares fill the panel top to bottom).
    pub fn width(&self, ui: &egui::Ui, height: f32) -> f32 {
        let gap = ui.spacing().item_spacing.x;
        let margin = 2.0 * ui.spacing().window_margin.leftf() + 14.0; // + scroll bar
        match self.mode {
            Mode::List => {
                let font = egui::TextStyle::Body.resolve(ui.style());
                let text = self
                    .entries
                    .iter()
                    .map(|e| {
                        let n = if e.locked {
                            format!("{} (locked)", e.name)
                        } else {
                            e.name.clone()
                        };
                        ui.painter()
                            .layout_no_wrap(n, font.clone(), egui::Color32::WHITE)
                            .size()
                            .x
                    })
                    .fold(0.0, f32::max);
                (LIST_SQ + 2.0 * BEVEL + gap + text + margin).ceil()
            }
            Mode::Grid => {
                let n = self
                    .entries
                    .iter()
                    .filter(|e| !(self.hide_locked && e.locked))
                    .count()
                    .max(1);
                let pitch = GRID_SQ + 2.0 * BEVEL + GRID_GAP;
                let text_h = ui.text_style_height(&egui::TextStyle::Body);
                // the title and its separator take ~2 rows of text
                let usable = (height - 2.0 * text_h - 16.0).max(pitch);
                let sizes: Vec<usize> = self
                    .group_lists()
                    .iter()
                    .map(|(_, v)| v.len())
                    .filter(|k| *k > 0)
                    .collect();
                // a group box adds its title, top/bottom padding and spacing
                let small_h = ui.text_style_height(&egui::TextStyle::Small);
                let header = if self.group {
                    small_h + 2.0 * FRAME_PAD + 8.0
                } else {
                    0.0
                };
                // the fewest columns whose rows (and group headers) fit the height
                let fits = |cols: usize| {
                    let h: f32 = sizes
                        .iter()
                        .map(|k| header + k.div_ceil(cols) as f32 * pitch)
                        .sum();
                    h <= usable
                };
                let cols = (1..=n).find(|c| fits(*c)).unwrap_or(n).max(1);
                let frame = if self.group {
                    2.0 * FRAME_PAD + 2.0
                } else {
                    0.0
                };
                (cols as f32 * pitch - GRID_GAP + margin + frame).ceil()
            }
        }
    }

    /// The groups of the visible entries (see [`groups`]).
    fn group_lists(&self) -> Vec<(String, Vec<String>)> {
        let e: Vec<LayerPlane> = self
            .entries
            .iter()
            .filter(|e| !(self.hide_locked && e.locked))
            .map(|e| {
                (
                    e.name.as_str(),
                    e.plane.as_ref().map(|(p, n, c)| (*p, n.as_str(), *c)),
                )
            })
            .collect();
        groups(&e, self.sort, self.group)
    }

    /// Draw the palette; returns a Tcl command to run and the hovered layer (for the status
    /// bar).
    pub fn ui(&mut self, ui: &mut egui::Ui) -> (Option<String>, Option<String>) {
        let mut cmd = None;
        let mut hovered = None;
        // the layout menu: right-click the title or the empty space below the layers
        // (right-click on a layer keeps toolbar.tcl's meaning, `see no <layer>`). These
        // spots do not overlap the layers, so the layers' own tooltips show (egui shows
        // one tooltip per layer and an overlapping area competed for the hover)
        let mut menu_spots = vec![
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new("Layers").strong())
                        .sense(egui::Sense::click()),
                )
            })
            .inner,
        ];
        ui.separator();
        let mods = ui.input(|i| i.modifiers);
        // the groups (one untitled group when not grouped), entries in display order
        let groups: Vec<(String, Vec<&Entry>)> = self
            .group_lists()
            .into_iter()
            .map(|(title, names)| {
                let v = names
                    .iter()
                    .filter_map(|n| self.entries.iter().find(|e| &e.name == n))
                    .collect();
                (title, v)
            })
            .collect();
        let total: usize = groups.iter().map(|g| g.1.len()).sum();
        let self_active = self.active.as_deref();
        let mode = self.mode;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // grid columns: as many as fit the panel width (drag the divider); in egui's
                // sizing pass the width is unbounded: use 4 there, or the panel would grow
                let cell = GRID_SQ + 2.0 * BEVEL;
                let cols = if ui.is_sizing_pass() || !ui.available_width().is_finite() {
                    4
                } else {
                    // inside a group box the width is smaller by its margins
                    let frame = if self.group {
                        2.0 * FRAME_PAD + 2.0
                    } else {
                        0.0
                    };
                    ((ui.available_width() - frame + GRID_GAP) / (cell + GRID_GAP)).floor() as usize
                }
                .clamp(1, total.max(1));
                for (gi, (title, members)) in groups.iter().enumerate() {
                    let draw = |ui: &mut egui::Ui,
                                cmd: &mut Option<String>,
                                hovered: &mut Option<String>| {
                        match mode {
                            Mode::List => {
                                for e in members {
                                    // the square and the name lie on the row and take its
                                    // clicks: the entry is all three
                                    let row = ui.horizontal(|ui| {
                                        let square = e.icon.as_ref().map(|t| {
                                            bevel_button(
                                                ui,
                                                t,
                                                LIST_SQ,
                                                self_active == Some(e.name.as_str()),
                                            )
                                        });
                                        let name = if e.locked {
                                            format!("{} (locked)", e.name)
                                        } else {
                                            e.name.clone()
                                        };
                                        let name = ui.add(
                                            egui::Label::new(name)
                                                .selectable(false)
                                                .sense(egui::Sense::click()),
                                        );
                                        match square {
                                            Some(s) => s | name,
                                            None => name,
                                        }
                                    });
                                    let r = row.response.interact(egui::Sense::click()) | row.inner;
                                    handle(ui, r, e, mods, false, cmd, hovered);
                                }
                            }
                            Mode::Grid => {
                                egui::Grid::new(("palette-grid", gi))
                                    .spacing(egui::vec2(GRID_GAP, GRID_GAP))
                                    // egui's default minimum column width (40) is wider than a
                                    // square: the panel grew every frame
                                    .min_col_width(cell)
                                    .min_row_height(cell)
                                    .show(ui, |ui| {
                                        for (i, e) in members.iter().enumerate() {
                                            let r = match &e.icon {
                                                Some(t) => bevel_button(
                                                    ui,
                                                    t,
                                                    GRID_SQ,
                                                    self_active == Some(e.name.as_str()),
                                                ),
                                                None => ui.add_sized(
                                                    [GRID_SQ, GRID_SQ],
                                                    egui::Button::new(
                                                        e.name.chars().take(3).collect::<String>(),
                                                    ),
                                                ),
                                            };
                                            handle(ui, r, e, mods, true, cmd, hovered);
                                            if (i + 1) % cols == 0 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                            }
                        }
                    };
                    if title.is_empty() {
                        draw(ui, &mut cmd, &mut hovered);
                    } else {
                        group_frame(ui, title, |ui| draw(ui, &mut cmd, &mut hovered));
                    }
                }
                // the empty space below the layers
                let rest = ui.available_size().max(egui::vec2(1.0, 24.0));
                menu_spots.push(ui.allocate_response(rest, egui::Sense::click()));
            });
        for spot in menu_spots {
            spot.context_menu(|ui| {
                if ui.radio(self.mode == Mode::List, "List").clicked() {
                    self.mode = Mode::List;
                    ui.close();
                }
                if ui.radio(self.mode == Mode::Grid, "Grid").clicked() {
                    self.mode = Mode::Grid;
                    ui.close();
                }
                ui.separator();
                if ui.checkbox(&mut self.group, "Group by plane").clicked() {
                    ui.close();
                }
                ui.separator();
                for (sort, label) in [
                    (Sort::Tech, "Tech order"),
                    (Sort::AZ, "A–Z"),
                    (Sort::ZA, "Z–A"),
                ] {
                    if ui.radio(self.sort == sort, label).clicked() {
                        self.sort = sort;
                        ui.close();
                    }
                }
            });
        }
        (cmd, hovered)
    }

    /// The palette icons by layer name (for the Layer Manager's table).
    pub fn icon_ids(&self) -> std::collections::HashMap<String, egui::TextureId> {
        self.entries
            .iter()
            .filter_map(|e| e.icon.as_ref().map(|t| (e.name.clone(), t.id())))
            .collect()
    }

    /// The layer names in palette order.
    pub fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.name.clone()).collect()
    }

    /// True when the icons were built for a different screen scale.
    pub fn stale(&self, ctx: &egui::Context) -> bool {
        (GRID_SQ * ctx.pixels_per_point()).round() as i32 != self.built_px
    }
}

/// A layer square drawn as a raised button (Tk relief, as Magic's toolbar): light top and
/// left edges, dark bottom and right edges; sunken while pressed.
fn bevel_button(
    ui: &mut egui::Ui,
    tex: &egui::TextureHandle,
    inner: f32,
    active: bool,
) -> egui::Response {
    let size = egui::vec2(inner + 2.0 * BEVEL, inner + 2.0 * BEVEL);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let dark_mode = ui.visuals().dark_mode;
        let (mut light, mut dark) = if dark_mode {
            (egui::Color32::from_gray(150), egui::Color32::from_gray(30))
        } else {
            (egui::Color32::WHITE, egui::Color32::from_gray(105))
        };
        if r.is_pointer_button_down_on() {
            std::mem::swap(&mut light, &mut dark); // sunken
        } else if r.hovered() {
            light = egui::Color32::from_gray(if dark_mode { 190 } else { 255 });
            dark = egui::Color32::from_gray(if dark_mode { 60 } else { 70 });
        }
        let b = BEVEL;
        let (tl, tr) = (rect.left_top(), rect.right_top());
        let (bl, br) = (rect.left_bottom(), rect.right_bottom());
        let d = |p: egui::Pos2, x: f32, y: f32| p + egui::vec2(x, y);
        let p = ui.painter();
        let quad = |pts: Vec<egui::Pos2>, c| {
            p.add(egui::Shape::convex_polygon(pts, c, egui::Stroke::NONE));
        };
        quad(vec![tl, tr, d(tr, -b, b), d(tl, b, b)], light); // top
        quad(vec![tl, d(tl, b, b), d(bl, b, -b), bl], light); // left
        quad(vec![bl, d(bl, b, -b), d(br, -b, -b), br], dark); // bottom
        quad(vec![tr, br, d(br, -b, -b), d(tr, -b, b)], dark); // right
        let inner_rect = rect.shrink(b);
        p.image(
            tex.id(),
            inner_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        if active {
            // the Layer Manager's active layer
            p.rect_stroke(
                rect.expand(1.0),
                2.0,
                egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
                egui::StrokeKind::Outside,
            );
        }
    }
    r
}

/// Mouse and keys on one entry (toolbar.tcl's bindings) and its tooltip.
fn handle(
    ui: &egui::Ui,
    r: egui::Response,
    e: &Entry,
    mods: egui::Modifiers,
    grid: bool,
    cmd: &mut Option<String>,
    hovered: &mut Option<String>,
) {
    let n = &e.name;
    let mut act = None;
    if r.hovered() {
        *hovered = Some(if e.locked {
            format!("{n} (locked)")
        } else {
            n.clone()
        });
        // keys over an entry (toolbar.tcl KeyPress bindings)
        for (k, c) in [
            (egui::Key::P, 'p'),
            (egui::Key::E, 'e'),
            (egui::Key::S, 's'),
            (egui::Key::L, 'l'),
            (egui::Key::U, 'u'),
        ] {
            if ui.input(|i| i.key_pressed(k)) {
                act = Some(Act::Key {
                    key: c,
                    shift: mods.shift,
                });
            }
        }
    }
    if r.clicked() {
        act = Some(Act::Click);
    } else if r.secondary_clicked() {
        act = Some(Act::RightClick);
    } else if r.middle_clicked() {
        act = Some(Act::MiddleClick { shift: mods.shift });
    }
    if let Some(c) = act.and_then(|a| command(n, e.locked, a)) {
        *cmd = Some(c);
    }
    let _ = grid;
    // the tooltip: just the layer name (user request)
    let tip = format!("{n}{}", if e.locked { " (locked)" } else { "" });
    r.on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The squares in what was drawn: image shapes of their size.
    fn squares_of(shapes: &[egui::epaint::ClippedShape], size: f32) -> Vec<egui::Rect> {
        fn walk(sh: &egui::epaint::Shape, out: &mut Vec<egui::Rect>) {
            match sh {
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::epaint::Shape::Mesh(m) => out.push(m.calc_bounds()),
                egui::epaint::Shape::Rect(r) => out.push(r.rect),
                _ => {}
            }
        }
        let mut rects = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut rects);
        }
        rects.retain(|r| (r.width() - size).abs() < 0.5 && (r.height() - size).abs() < 0.5);
        rects
    }

    /// Hovering a square in the grid shows its tooltip (the layer name): run egui
    /// headless, point at the first square, wait past the tooltip delay, look for the text.
    #[test]
    fn grid_square_shows_tooltip() {
        let ctx = egui::Context::default();
        let tex = ctx.load_texture(
            "sq",
            egui::ColorImage::new([4, 4], vec![egui::Color32::RED; 16]),
            egui::TextureOptions::NEAREST,
        );
        let mut pal = Palette {
            mode: Mode::Grid,
            entries: ["metal1", "metal2", "poly"]
                .iter()
                .map(|n| Entry {
                    name: n.to_string(),
                    locked: false,
                    plane: None,
                    icon: Some(tex.clone()),
                })
                .collect(),
            ..Default::default()
        };
        let mut squares: Vec<egui::Rect> = Vec::new();
        let mut text = String::new();
        let mut t = 0.0;
        for frame in 0..40 {
            let mut raw = egui::RawInput {
                time: Some(t),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300.0, 400.0),
                )),
                ..Default::default()
            };
            if let Some(r) = squares.first() {
                if frame == 3 {
                    raw.events.push(egui::Event::PointerMoved(r.center()));
                }
            }
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = pal.ui(ui);
            });
            out.textures_delta.clear(); // no GPU here
            if squares.is_empty() {
                squares = squares_of(&out.shapes, GRID_SQ);
            }
            text.clear();
            for cs in &out.shapes {
                if let egui::epaint::Shape::Text(ts) = &cs.shape {
                    text.push_str(ts.galley.text());
                    text.push('|');
                }
            }
            t += 0.1;
        }
        assert_eq!(squares.len(), 3, "grid squares found");
        // the tooltip is just the layer name
        assert!(text.contains("|metal1|"), "no tooltip: {text}");
    }

    /// Every mouse button and the keys work on a layer's square and on its name.
    #[test]
    fn clicks_reach_the_layer_in_list_and_grid() {
        use egui::PointerButton::{Middle, Primary, Secondary};
        // the command of a click (or of P without a button) at `x` in the row of metal2
        let run = |mode: Mode, x: f32, button: Option<egui::PointerButton>, shift: bool| {
            let modifiers = if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            let ctx = egui::Context::default();
            let icon = ctx.load_texture(
                "sq",
                egui::ColorImage::new([4, 4], vec![egui::Color32::RED; 16]),
                egui::TextureOptions::NEAREST,
            );
            let mut pal = Palette {
                mode,
                entries: ["metal1", "metal2"]
                    .iter()
                    .map(|n| Entry {
                        name: n.to_string(),
                        locked: false,
                        plane: None,
                        icon: Some(icon.clone()),
                    })
                    .collect(),
                ..Default::default()
            };
            let (mut cmd, mut hovered, mut at) = (None, None, egui::Pos2::ZERO);
            for frame in 0..8 {
                let mut raw = egui::RawInput {
                    time: Some(f64::from(frame) * 0.05),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300.0, 400.0),
                    )),
                    ..Default::default()
                };
                raw.events.push(egui::Event::ModifiersChanged(modifiers));
                match (frame, button) {
                    (2, _) => raw.events.push(egui::Event::PointerMoved(at)),
                    (4 | 5, Some(button)) => raw.events.push(egui::Event::PointerButton {
                        pos: at,
                        button,
                        pressed: frame == 4,
                        modifiers,
                    }),
                    (4, None) => raw.events.push(egui::Event::Key {
                        key: egui::Key::P,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }),
                    _ => {}
                }
                let mut out = ctx.run_ui(raw, |ui| {
                    let r = pal.ui(ui);
                    cmd = r.0.or(cmd.take());
                    hovered = r.1;
                });
                out.textures_delta.clear(); // no GPU here
                if frame == 1 {
                    let size = if mode == Mode::Grid { GRID_SQ } else { LIST_SQ };
                    let squares = squares_of(&out.shapes, size);
                    assert_eq!(squares.len(), 2, "{mode:?}");
                    at = squares[1].center() + egui::vec2(x, 0.0);
                }
            }
            assert_eq!(hovered.as_deref(), Some("metal2"), "{mode:?} at {x}");
            cmd.unwrap_or_default()
        };
        // on the square, between it and the name, on the name
        for (mode, x) in [
            (Mode::Grid, 0.0),
            (Mode::List, 0.0),
            (Mode::List, LIST_SQ / 2.0 + BEVEL + 4.0),
            (Mode::List, LIST_SQ + 14.0),
        ] {
            for (button, shift, want) in [
                (Some(Middle), false, "paint metal2"),
                (Some(Middle), true, "erase metal2"),
                (Some(Primary), false, "see metal2"),
                (Some(Secondary), false, "see no metal2"),
                (None, false, "paint metal2"),
            ] {
                assert_eq!(run(mode, x, button, shift), want, "{mode:?} {x}");
            }
        }
    }

    #[test]
    fn sorting_keeps_special_entries_first() {
        let n = [
            "errors", "labels", "subcell", "pwell", "metal1", "Ndiff", "capwell",
        ];
        assert_eq!(sorted_names(&n, Sort::Tech), n);
        assert_eq!(
            sorted_names(&n, Sort::AZ),
            ["errors", "labels", "subcell", "capwell", "metal1", "Ndiff", "pwell"]
        );
        assert_eq!(
            sorted_names(&n, Sort::ZA),
            ["errors", "labels", "subcell", "pwell", "Ndiff", "metal1", "capwell"]
        );
    }

    #[test]
    fn groups_by_plane_with_vias() {
        let e = [
            ("errors", None),
            ("labels", None),
            ("magnet", Some((1, "mhint", false))),
            ("ndiffusion", Some((2, "active", false))),
            ("metal1", Some((3, "metal1", false))),
            ("m2contact", Some((3, "metal1", true))),
            ("metal2", Some((4, "metal2", false))),
            ("pwell", Some((0, "well", false))),
            ("pcontact", Some((2, "active", true))),
        ];
        let g = groups(&e, Sort::Tech, true);
        let titles: Vec<&str> = g.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(
            titles,
            [
                "General",
                "Well",
                "Active + contacts",
                "Metal 1 + vias",
                "Metal 2"
            ]
        );
        assert_eq!(
            g[0].1,
            ["errors", "labels", "magnet"],
            "hint layers in General"
        );
        assert_eq!(g[3].1, ["metal1", "m2contact"]);
        // not grouped: one untitled group, sort still applies
        let flat = groups(&e, Sort::AZ, false);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].1[..2], ["errors", "labels"]);
    }

    #[test]
    fn bindings_match_toolbar_tcl() {
        let k = |key, shift| Act::Key { key, shift };
        assert_eq!(command("m1", false, Act::Click).as_deref(), Some("see m1"));
        assert_eq!(
            command("m1", true, Act::RightClick).as_deref(),
            Some("see no m1")
        );
        assert_eq!(
            command("m1", false, Act::MiddleClick { shift: true }).as_deref(),
            Some("erase m1")
        );
        assert_eq!(command("m1", true, Act::MiddleClick { shift: false }), None);
        assert_eq!(
            command("m1", false, k('s', true)).as_deref(),
            Some("select less area m1")
        );
        assert_eq!(
            command("m1", false, k('l', false)).as_deref(),
            Some("tech lock m1")
        );
        assert_eq!(command("m1", true, k('p', false)), None);
        assert_eq!(
            command("m1", true, k('u', false)).as_deref(),
            Some("tech unlock m1")
        );
        assert_eq!(command("m1", false, k('u', false)), None);
    }
}
