// SPDX-License-Identifier: MIT
//! rMagic's graphics driver (docs/spec/05-graphics-driver.md).
//!
//! Magic draws through 45 hooks; `rmg-sys` registers display type `RMG` whose C
//! trampolines count every call and forward to the callbacks installed here. Each Magic
//! window gets a [`surface::Surface`]; drawing reproduces Magic's Cairo driver
//! (`graphics/grTCairo*.c`): same projection (Magic y up, half-pixel offset), colours from
//! the colour map (partial write masks become translucent, brightened colours), 8×8
//! stipples, and batching (rectangles and lines collected until the colour or stipple
//! changes or the window is unlocked, then drawn as one union).
//!
//! No panic may cross into C: each callback runs inside [`guard`]. The only `unsafe` is in
//! [`ffi`] (reading pointers Magic passes to the hooks).
#![deny(unsafe_code)]

pub mod export;
pub mod surface;
pub mod text;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use rmg_sys::driver::{self, Point, Rect, Vtable, Win};
use surface::{Paint, Surface};

pub use rmg_sys::driver::{hook_counts, reset_counts, Input};

static LOG: AtomicBool = AtomicBool::new(false);
static SCREEN_W: AtomicI32 = AtomicI32::new(1024);
static SCREEN_H: AtomicI32 = AtomicI32::new(768);

/// Reading what Magic passes to the hooks (the driver's FFI layer, spec §8).
#[allow(unsafe_code)]
mod ffi {
    use super::{Point, Rect, Win};
    use std::ffi::{c_char, c_int};

    /// A `Rect` Magic passed to a hook (NULL → None).
    pub fn rect_of_point(p: *const Point) -> Option<Point> {
        // SAFETY: Magic passes a valid Point pointer (or NULL) that lives for the call.
        (!p.is_null()).then(|| unsafe { *p })
    }
    /// A `Rect` Magic passed to a hook (NULL → None).
    pub fn rect(p: *const Rect) -> Option<Rect> {
        // SAFETY: Magic passes a valid Rect pointer (or NULL) that lives for the call.
        (!p.is_null()).then(|| unsafe { *p })
    }
    /// Points of a polygon (`n` entries).
    pub fn points(p: *const Point, n: c_int) -> Vec<Point> {
        let Ok(n) = usize::try_from(n) else {
            return Vec::new();
        };
        if p.is_null() {
            return Vec::new();
        }
        // SAFETY: Magic passes an array of `n` Points that lives for the call.
        unsafe { std::slice::from_raw_parts(p, n) }.to_vec()
    }
    /// The stipple table: `n` pointers to 8 ints each (grDStyle.c).
    pub fn stipples(t: *mut *mut c_int, n: c_int) -> Vec<[u8; 8]> {
        let Ok(n) = usize::try_from(n) else {
            return Vec::new();
        };
        if t.is_null() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(n);
        for k in 0..n {
            // SAFETY: `t` has `n` entries, each NULL or pointing to 8 ints (Magic's stipple
            // table, kept alive by Magic for the duration of the call).
            let row = unsafe { *t.add(k) };
            let mut s = [0u8; 8];
            if !row.is_null() {
                for (i, v) in s.iter_mut().enumerate() {
                    // SAFETY: each stipple row has 8 ints.
                    *v = (unsafe { *row.add(i) } & 0xff) as u8;
                }
            }
            out.push(s);
        }
        out
    }
    /// A C string Magic passed to a hook (NULL → empty).
    pub fn cstr(p: *const std::ffi::c_char) -> Vec<u8> {
        if p.is_null() {
            return Vec::new();
        }
        // SAFETY: Magic passes a NUL-terminated string that lives for the call.
        unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes().to_vec()
    }
    /// Write a Rect through an out-pointer Magic passed (NULL → ignored).
    pub fn set_rect(p: *mut Rect, r: Rect) {
        if !p.is_null() {
            // SAFETY: Magic passes a valid Rect out-pointer for the call.
            unsafe { *p = r };
        }
    }
    /// `w_screenArea` of a window.
    pub fn screen_area(w: Win) -> Rect {
        // SAFETY: as all_area.
        unsafe { rmg_sys::driver::window_screen_area(w) }
    }
    /// (layout window?, obscured?)
    pub fn window_kind(w: Win) -> (bool, bool) {
        // SAFETY: `w` is the MagWindow Magic passed to the current hook, on the Magic thread.
        unsafe { rmg_sys::driver::window_kind(w) }
    }
    /// Reframe a window (pointer recorded by a hook) to (0,0)-(w,h).
    pub fn reframe(ptr: usize, w: i32, h: i32) {
        // SAFETY: `ptr` was recorded from a live MagWindow by lock/create_window and is
        // removed in delete_window; the call runs on the Magic thread (Magic::run).
        unsafe {
            rmg_sys::driver::window_reframe(
                ptr as Win,
                Rect {
                    xbot: 0,
                    ybot: 0,
                    xtop: w,
                    ytop: h,
                },
            )
        }
    }
    /// Draw part of a window off screen (pointer recorded by a hook).
    pub fn export_draw(
        ptr: usize,
        area: i32,
        show: (bool, bool),
        size: (i32, i32),
        wid: i32,
    ) -> Result<Rect, i32> {
        // SAFETY: as `reframe`: a live recorded MagWindow, on the Magic thread.
        unsafe { rmg_sys::driver::export_draw(ptr as Win, area, show, size, wid) }
    }
    /// The box in a window's pixels (pointer recorded by a hook).
    pub fn window_box(ptr: usize) -> Option<Rect> {
        // SAFETY: as `reframe`: a live recorded MagWindow, on the Magic thread.
        unsafe { rmg_sys::driver::window_box(ptr as Win) }
    }
    /// Deliver an input event to a window (pointer recorded by a hook).
    pub fn input(ptr: usize, keywstate: i32, x: i32, y: i32) -> rmg_sys::driver::Input {
        // SAFETY: as `reframe`: a live recorded MagWindow, on the Magic thread.
        unsafe { rmg_sys::driver::input(ptr as Win, keywstate, x, y) }
    }
    /// Store (x, y) in the Point Magic passed to GrGetCursorPos.
    pub fn write_point(p: *mut Point, x: i32, y: i32) {
        if !p.is_null() {
            // SAFETY: `p` is the non-null Point Magic passed to the hook, valid for the
            // duration of the call, on the Magic thread.
            unsafe {
                (*p).x = x;
                (*p).y = y;
            }
        }
    }
    /// The vector-font outlines grFontText draws (screen coordinates, per character).
    pub fn font_outlines(
        t: *const c_char,
        f: c_int,
        sz: c_int,
        r: c_int,
        p: *const Point,
    ) -> Vec<(i32, Vec<(f64, f64)>)> {
        if t.is_null() || p.is_null() {
            return Vec::new();
        }
        // SAFETY: `t` and `p` are the non-null text and position Magic passed to grFontText.
        unsafe { rmg_sys::driver::font_outlines(t, f, sz, r, p) }
    }
    /// Tests: GrReadPixel through Magic's hook pointer.
    pub fn read_pixel_hook(ptr: usize, x: i32, y: i32) -> i32 {
        // SAFETY: a recorded live MagWindow, on the Magic thread.
        unsafe { rmg_sys::driver::hook_calls::read_pixel(ptr as Win, x, y) }
    }
    /// Tests: GrGetCursorRootPos through Magic's hook pointer.
    pub fn cursor_root_pos_hook(ptr: usize) -> Option<(i32, i32)> {
        // SAFETY: as read_pixel_hook.
        unsafe { rmg_sys::driver::hook_calls::cursor_root_pos(ptr as Win) }
    }
    /// Which layers the layout in a window uses.
    pub fn layers_used(ptr: usize, names: &[String]) -> Option<Vec<bool>> {
        // SAFETY: as `reframe`.
        unsafe { rmg_sys::driver::layers_used(ptr as Win, names) }
    }
    /// Whether a layer is visible in a window.
    pub fn layer_visible(ptr: usize, name: &str) -> Option<bool> {
        // SAFETY: as `reframe`.
        unsafe { rmg_sys::driver::layer_visible(ptr as Win, name) }
    }
    /// Whether a macro is bound to a key in a window's client.
    pub fn has_macro(ptr: usize, keywstate: i32) -> bool {
        // SAFETY: as `reframe`.
        unsafe { rmg_sys::driver::has_macro(ptr as Win, keywstate) }
    }
    /// A window's client name.
    pub fn window_client(ptr: usize) -> String {
        // SAFETY: as `reframe`: a live recorded MagWindow, on the Magic thread.
        unsafe { rmg_sys::driver::window_client(ptr as Win) }
    }
    /// Set Magic's pointer in a window.
    pub fn set_point(ptr: usize, x: i32, y: i32) -> bool {
        // SAFETY: as `reframe`.
        unsafe { rmg_sys::driver::set_point(ptr as Win, x, y) }
    }
    /// Glyph size and pixels.
    pub fn glyph(g: *mut std::ffi::c_void) -> (i32, i32, Vec<i32>) {
        // SAFETY: `g` is the GrGlyph Magic passed to the current GrDrawGlyph call.
        unsafe { rmg_sys::driver::glyph(g) }
    }
    /// `w_allArea` of a window.
    pub fn all_area(w: Win) -> Rect {
        // SAFETY: `w` is the MagWindow Magic passed to the current hook, on the Magic
        // thread.
        unsafe { rmg_sys::driver::window_all_area(w) }
    }
}

/// A shape queued in a batch, in device coordinates.
#[derive(Clone, Copy)]
enum Shape {
    Rect(f64, f64, f64, f64),
    Quad([(f64, f64); 4]),
}

struct WinState {
    surface: Surface,
    /// Magic's backing store for layout windows (an off-screen copy of the layout)
    backing: Option<Surface>,
    /// screen area height in pixels (`w_screenArea.r_ytop - r_ybot`)
    sheight: i64,
    /// projection height (`w_allArea.r_ytop - r_ybot`, as tcairoSetProjection)
    ph: f64,
}

#[derive(Default)]
struct State {
    wins: HashMap<i32, WinState>,
    /// last pointer position the UI reported (window id, x, y up), for GrGetCursorPos
    pointer: Option<(i32, i32, i32)>,
    cur: Option<i32>,
    paint: Option<Paint>,
    color_key: Option<(i32, i32)>,
    stipple: i32,
    stipples: Vec<[u8; 8]>,
    rects: Vec<Shape>,
    lines: Vec<Shape>,
    diagonals: Vec<Shape>,
    fonts: Option<text::Fonts>,
    char_size: i32,
    /// device-space boxes of text drawn per window (masked in raster comparisons): only
    /// after [`record_text_boxes`], as nothing else empties the lists
    text_boxes: Option<HashMap<i32, Vec<TextBox>>>,
    /// the MagWindow pointer of each window id (for reframing from the UI)
    ptrs: HashMap<i32, usize>,
    /// vector export: the window being recorded and its drawing so far
    rec: Option<(i32, export::Recording)>,
    /// drawing window [`EXPORT_WID`]: the colour-map index to draw white (the background)
    white: Option<i32>,
    /// ... and whether labels are being drawn: black then, as Magic's yellow and white can't
    /// be read on white
    ink: bool,
    /// ... and its background, for the edge pixels Magic never draws (window_interior)
    export_bg: [u8; 3],
    /// the grid was drawn since this was cleared (not when its lines would be too close)
    grid_drawn: bool,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State { stipple: -1, ..State::default() });
}

impl State {
    /// Record a primitive when the current window is being recorded (vector export).
    fn record(&mut self, kind: export::Kind, paint: Paint, stipple: Option<[u8; 8]>) {
        let (Some(cur), Some((wid, _))) = (self.cur, self.rec.as_ref()) else {
            return;
        };
        if cur != *wid {
            return;
        }
        let h = self.wins.get(&cur).map_or(0, |w| w.surface.h);
        let tile = stipple.map(|_| {
            let mut t = [0u8; 8];
            for (y, row) in t.iter_mut().enumerate() {
                for x in 0..8 {
                    if State::stipple_bit(stipple, h, x, y) {
                        *row |= 1 << x;
                    }
                }
            }
            t
        });
        if let Some((_, rec)) = self.rec.as_mut() {
            rec.prims.push(export::Prim {
                kind,
                rgb: paint.rgb,
                alpha: paint.alpha,
                tile,
            });
        }
    }
    fn fonts(&mut self) -> &text::Fonts {
        self.fonts.get_or_insert_with(text::Fonts::load)
    }
    fn win(&mut self) -> Option<&mut WinState> {
        let id = self.cur?;
        self.wins.get_mut(&id)
    }
    fn ph(&mut self) -> f64 {
        self.win().map_or(0.0, |w| w.ph)
    }
    /// Magic user (screen) coordinates to device pixels (Cairo: translate(0.5,-0.5),
    /// translate(0,h), scale(1,-1)).
    /// As `dev`, for fractional screen coordinates (vector-font outlines).
    fn devf(&mut self, x: f64, y: f64) -> (f64, f64) {
        let h = self.ph();
        let (dx, dy, dh) = proj_tweak();
        (x + dx, h + dh - y - dy)
    }
    fn dev(&mut self, x: i32, y: i32) -> (f64, f64) {
        let h = self.ph();
        let (dx, dy, dh) = proj_tweak();
        (f64::from(x) + dx, h + dh - f64::from(y) - dy)
    }
    fn paint(&self) -> Paint {
        if let (Some(bg), Some((_, c)), Some(EXPORT_WID)) = (self.white, self.color_key, self.cur) {
            if bg == c {
                return WHITE;
            }
            if self.ink {
                return BLACK;
            }
        }
        self.paint.unwrap_or(Paint {
            rgb: [0, 0, 0],
            alpha: 255,
        })
    }
    /// The paint of text: any text is black in an export on white.
    fn text_paint(&self) -> Paint {
        match (self.white, self.cur) {
            (Some(_), Some(EXPORT_WID)) => BLACK,
            _ => self.paint(),
        }
    }
    /// Stipple bit at a device pixel (A1 pattern, LSB first, flipped, repeated).
    fn stipple_bit(stip: Option<[u8; 8]>, h: usize, px: usize, py: usize) -> bool {
        let Some(s) = stip else { return true };
        let (ro, co, msb) = stip_tweak();
        let row = (py as i64 + 1 - h as i64 + ro).rem_euclid(8) as usize;
        let col = (px as i64 + co).rem_euclid(8) as u32;
        if msb {
            (s[row] >> (7 - col)) & 1 == 1
        } else {
            (s[row] >> col) & 1 == 1
        }
    }
    fn current_stipple(&self) -> Option<[u8; 8]> {
        let n = usize::try_from(self.stipple).ok()?;
        if n == 0 || n >= self.stipples.len() {
            return None;
        }
        Some(self.stipples[n])
    }
    /// Draw shapes as one union (Cairo draws each batch as a single path).
    fn draw_union(&mut self, shapes: &[Shape], stipple: Option<[u8; 8]>) {
        let paint = self.paint();
        self.record(export::Kind::Fill(shapes_to_polys(shapes)), paint, stipple);
        let Some(w) = self.win() else { return };
        let hpx = w.surface.h;
        // a stippled batch of rectangles: Cairo composites the stipple through a clip of
        // boxes (cairo_clip + cairo_mask, grTCairo2.c): exact area coverage
        let rects: Option<Vec<(f64, f64, f64, f64)>> = shapes
            .iter()
            .map(|s| match *s {
                Shape::Rect(x0, y0, x1, y1) => {
                    Some((x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)))
                }
                Shape::Quad(_) => None,
            })
            .collect();
        if let (Some(_), Some(r)) = (stipple, rects) {
            w.surface
                .fill_boxes_exact(&r, paint, &|x, y| State::stipple_bit(stipple, hpx, x, y));
            return;
        }
        w.surface
            .fill_union(&shapes_to_polys(shapes), paint, &|x, y| {
                State::stipple_bit(stipple, hpx, x, y)
            });
    }
    /// GR_TCAIRO_FLUSH_BATCH: lines, diagonals, then rectangles.
    fn flush(&mut self) {
        let lines = std::mem::take(&mut self.lines);
        if !lines.is_empty() {
            self.draw_union(&lines, None);
        }
        let diag = std::mem::take(&mut self.diagonals);
        if !diag.is_empty() {
            self.draw_union(&diag, None);
        }
        let rects = std::mem::take(&mut self.rects);
        if !rects.is_empty() {
            let s = self.current_stipple();
            self.draw_union(&rects, s);
        }
    }
    /// Outline Magic's box `b` (pixels, y up) in window [`EXPORT_WID`] as the UI does: a line
    /// of `color` between dark edges, around the box.
    fn outline(&mut self, b: Rect, color: [u8; 3]) {
        if b.xtop <= b.xbot || b.ytop <= b.ybot {
            return;
        }
        self.cur = Some(EXPORT_WID);
        let h = self.ph();
        let (x0, x1) = (f64::from(b.xbot), f64::from(b.xtop));
        let (y0, y1) = (h - f64::from(b.ytop), h - f64::from(b.ybot));
        for (inner, width, rgb) in [(0.0, 4.0, [20; 3]), (1.0, 2.0, color)] {
            let (i, o) = (inner, inner + width);
            let frame = [
                Shape::Rect(x0 - o, y0 - o, x1 + o, y0 - i),
                Shape::Rect(x0 - o, y1 + i, x1 + o, y1 + o),
                Shape::Rect(x0 - o, y0 - i, x0 - i, y1 + i),
                Shape::Rect(x1 + i, y0 - i, x1 + o, y1 + i),
            ];
            let before = (self.paint, self.color_key);
            self.paint = Some(Paint { rgb, alpha: 255 });
            self.color_key = None;
            self.draw_union(&frame, None);
            (self.paint, self.color_key) = before;
        }
    }
    /// A 1-pixel stroke from user (x1,y1) to (x2,y2), as a device-space shape.
    fn line_shape(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) -> Option<Shape> {
        let (ax, ay) = self.dev(x1, y1);
        let (bx, by) = self.dev(x2, y2);
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            return None; // butt caps: a zero-length stroke draws nothing
        }
        let (nx, ny) = (-dy / len * 0.5, dx / len * 0.5);
        let q = [
            (ax + nx, ay + ny),
            (bx + nx, by + ny),
            (bx - nx, by - ny),
            (ax - nx, ay - ny),
        ];
        if dx == 0.0 || dy == 0.0 {
            let xs = q.map(|p| p.0);
            let ys = q.map(|p| p.1);
            let lo = |v: [f64; 4]| v.iter().cloned().fold(f64::MAX, f64::min);
            let hi = |v: [f64; 4]| v.iter().cloned().fold(f64::MIN, f64::max);
            return Some(Shape::Rect(lo(xs), lo(ys), hi(xs), hi(ys)));
        }
        Some(Shape::Quad(q))
    }
}

/// Projection offsets (dx, dy, dh): Cairo's are (0.5, 0.5, 0). Overridable with
/// RMG_PROJ="dx,dy,dh" for calibration against the C raster reference (P4-2).
fn proj_tweak() -> (f64, f64, f64) {
    static P: std::sync::OnceLock<(f64, f64, f64)> = std::sync::OnceLock::new();
    *P.get_or_init(|| {
        std::env::var("RMG_PROJ")
            .ok()
            .and_then(|v| {
                let n: Vec<f64> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                (n.len() == 3).then(|| (n[0], n[1], n[2]))
            })
            .unwrap_or((0.5, 0.5, 0.0))
    })
}

/// Stipple phase (row offset, column offset, MSB-first). Overridable with
/// RMG_STIP="ro,co,msb" for calibration against the C raster reference (P4-2).
fn stip_tweak() -> (i64, i64, bool) {
    static P: std::sync::OnceLock<(i64, i64, bool)> = std::sync::OnceLock::new();
    *P.get_or_init(|| {
        std::env::var("RMG_STIP")
            .ok()
            .and_then(|v| {
                let n: Vec<i64> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                (n.len() == 3).then(|| (n[0], n[1], n[2] != 0))
            })
            .unwrap_or((7, 7, false))
    })
}

fn shapes_to_polys(shapes: &[Shape]) -> Vec<Vec<(f64, f64)>> {
    shapes
        .iter()
        .map(|s| match *s {
            Shape::Rect(x0, y0, x1, y1) => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            Shape::Quad(q) => q.to_vec(),
        })
        .collect()
}

/// Run a callback body on the driver state; a panic is reported and turned into
/// `fallback` so it never unwinds into Magic's C code.
fn guard<T>(hook: &str, fallback: T, f: impl FnOnce(&mut State) -> T) -> T {
    if LOG.load(Ordering::Relaxed) {
        eprintln!("rmg-driver: {hook}");
    }
    match catch_unwind(AssertUnwindSafe(|| ST.with(|s| f(&mut s.borrow_mut())))) {
        Ok(v) => v,
        Err(_) => {
            eprintln!("rmg-driver: panic in {hook} (ignored)");
            fallback
        }
    }
}

extern "C" fn init() -> c_int {
    guard("init", 1, |_| 1)
}
extern "C" fn close() {
    guard("close", (), |s| s.wins.clear())
}
extern "C" fn lock(w: Win, wid: c_int, _flag: c_int) {
    guard("lock", (), |s| {
        if wid < 0 || w.is_null() {
            return;
        }
        s.ptrs.insert(wid, w as usize);
        let a = ffi::all_area(w);
        // surface size as tcairoSetProjection: (xtop - xbot) x (ytop - ybot)
        let (Ok(pw), Ok(phu)) = (
            usize::try_from(a.xtop - a.xbot),
            usize::try_from(a.ytop - a.ybot),
        ) else {
            return;
        };
        let (pw, phu) = (pw.max(1), phu.max(1));
        let bg = if wid == EXPORT_WID {
            s.export_bg
        } else {
            [0, 0, 0]
        };
        let ws = s.wins.entry(wid).or_insert_with(|| WinState {
            surface: Surface::new(pw, phu, bg),
            backing: None,
            sheight: 0,
            ph: 0.0,
        });
        if ws.surface.w != pw || ws.surface.h != phu {
            ws.surface = Surface::new(pw, phu, [0, 0, 0]);
        }
        ws.ph = f64::from(a.ytop - a.ybot);
        let sa = ffi::screen_area(w);
        ws.sheight = i64::from(sa.ytop - sa.ybot);
        s.cur = Some(wid);
    })
}
extern "C" fn unlock(_w: Win, _wid: c_int) {
    guard("unlock", (), |s| s.flush())
}
extern "C" fn draw_glyph(g: *mut c_void, p: *const Point) {
    // GrTCairoDrawGlyph: one unit square per non-zero pixel (through the half-pixel
    // projection), in the colour and mask of that pixel's display style; consecutive pixels
    // of the same style are one fill; pixels outside grCurClip are skipped
    guard("draw_glyph", (), |s| {
        s.flush();
        let Some(org) = ffi::rect_of_point(p) else {
            return;
        };
        let (xs, ys, px) = ffi::glyph(g);
        let clip = driver::cur_clip();
        let mut run: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut run_style = -1;
        let mut last = -1;
        let flush_run = |s: &mut State, run: &mut Vec<Vec<(f64, f64)>>, style: i32| {
            if run.is_empty() || style <= 0 {
                run.clear();
                return;
            }
            let (color, mask) = driver::style(style);
            let (r, g, b) = driver::get_color(color);
            let a = (f64::from(mask << 1) / 127.0).clamp(0.0, 1.0);
            let paint = Paint {
                rgb: [r, g, b],
                alpha: u8::try_from(((a * 65535.0) as u32) >> 8).unwrap_or(255),
            };
            s.record(export::Kind::Fill(run.clone()), paint, None);
            if let Some(w) = s.win() {
                w.surface.fill_union(run, paint, &|_, _| true);
            }
            run.clear();
        };
        for y in 0..ys {
            for x in 0..xs {
                let idx = usize::try_from(y * xs + x).unwrap_or(0);
                let this = px.get(idx).copied().unwrap_or(0);
                if this != 0 && this != last && last != -1 {
                    flush_run(s, &mut run, run_style);
                }
                last = this;
                if this == 0 {
                    continue;
                }
                run_style = this;
                let (ux, uy) = (org.x + x, org.y + y);
                if ux < clip.xbot || ux > clip.xtop || uy < clip.ybot || uy > clip.ytop {
                    continue;
                }
                let (dx0, dy1) = s.dev(ux, uy);
                let (dx1, dy0) = s.dev(ux + 1, uy + 1);
                run.push(vec![(dx0, dy0), (dx1, dy0), (dx1, dy1), (dx0, dy1)]);
            }
        }
        flush_run(s, &mut run, run_style);
    })
}
extern "C" fn bit_blt(_r: *const Rect, _p: *const Point) {
    guard("bit_blt", (), |_| ())
}
extern "C" fn read_pixel(_w: Win, _wid: c_int, _x: c_int, _y: c_int) -> c_int {
    guard("read_pixel", 0, |_| 0)
}
extern "C" fn flush() {
    guard("flush", (), |s| s.flush())
}
/// A closed contour in device coordinates.
type Contour = Vec<(f64, f64)>;

/// The cursor Magic chose last (GrSetCursor: `utils/styles.h` STYLE_CURS_*), for the UI.
static CURSOR: AtomicI32 = AtomicI32::new(0);

extern "C" fn set_cursor(n: c_int) {
    guard("set_cursor", (), |_| CURSOR.store(n, Ordering::Relaxed))
}

/// The cursor Magic asked for last (`utils/styles.h`: 0 normal, 2-17 corners / boxes /
/// windows, 18 netlist, 19 wiring arrow, 20 iroute, 21 drag, 22 pick). Any thread.
pub fn cursor() -> i32 {
    CURSOR.load(Ordering::Relaxed)
}
extern "C" fn set_cmap() {
    guard("set_cmap", (), |s| s.color_key = None)
}
extern "C" fn create_window(w: Win, wid: c_int, _name: *const c_char) -> c_int {
    guard("create_window", 1, |s| {
        s.ptrs.insert(wid, w as usize);
        1
    })
}
extern "C" fn delete_window(_w: Win, wid: c_int) {
    guard("delete_window", (), |s| {
        s.wins.remove(&wid);
        s.ptrs.remove(&wid);
        if s.cur == Some(wid) {
            s.cur = None;
        }
    })
}
extern "C" fn configure_window(w: Win, wid: c_int) {
    // GrTCairoConfigure: move/resize the window to Magic's frame (the `grow` command)
    guard("configure_window", (), |_| {
        if w.is_null() || wid < 0 {
            return;
        }
        let a = ffi::screen_area(w);
        request(WindowRequest::Resize(wid, a.xtop - a.xbot, a.ytop - a.ybot));
    })
}
extern "C" fn over_window(_w: Win, wid: c_int) {
    // GrTCairoRaise: the `over` command
    guard("over_window", (), |_| request(WindowRequest::Raise(wid)))
}
extern "C" fn under_window(_w: Win, wid: c_int) {
    // GrTCairoLower: the `underneath` command
    guard("under_window", (), |_| request(WindowRequest::Lower(wid)))
}
extern "C" fn update_icon(_w: Win, _wid: c_int, _text: *const c_char) {
    guard("update_icon", (), |_| ())
}
/// The UI has input waiting for Magic (GrEventPending: lets Magic interrupt a long
/// redisplay, DBWdisplay.c, as Cairo checks the X event queue).
static INPUT_PENDING: AtomicBool = AtomicBool::new(false);

/// Tell Magic whether the UI has input waiting (set when input arrives, cleared when it is
/// delivered). Any thread.
pub fn set_input_pending(on: bool) {
    INPUT_PENDING.store(on, Ordering::Relaxed);
}

extern "C" fn event_pending() -> c_int {
    guard("event_pending", 0, |s| {
        // an export is always drawn completely
        c_int::from(s.cur != Some(EXPORT_WID) && INPUT_PENDING.load(Ordering::Relaxed))
    })
}

/// A request from Magic to the window system for one of its windows (GrConfigureWindow /
/// GrOverWindow / GrUnderWindow: the `grow`, `over` and `underneath` commands); the UI applies
/// it to the native window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRequest {
    /// resize to this frame size in pixels (wid, w, h)
    Resize(i32, i32, i32),
    /// raise above the other windows
    Raise(i32),
    /// lower below the other windows
    Lower(i32),
}

static REQUESTS: std::sync::Mutex<Vec<WindowRequest>> = std::sync::Mutex::new(Vec::new());

fn request(r: WindowRequest) {
    if let Ok(mut q) = REQUESTS.lock() {
        q.push(r);
    }
}

/// The window requests since the last call. Any thread.
pub fn take_window_requests() -> Vec<WindowRequest> {
    REQUESTS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}
extern "C" fn get_cursor_pos(_w: Win, wid: c_int, p: *mut Point) -> c_int {
    // grtkGetCursorPos (XQueryPointer): the pointer in the window's coordinates, y up.
    // Here: the last position the UI reported for this window (press or motion).
    guard("get_cursor_pos", 0, |s| match s.pointer {
        Some((w, x, y)) if w == wid && !p.is_null() => {
            ffi::write_point(p, x, y);
            1
        }
        _ => 0,
    })
}
extern "C" fn get_backing_store(w: Win, wid: c_int, a: *const Rect) -> c_int {
    // grtcairoGetBackingStore: copy area (expanded by 1, clipped to the screen area) from
    // the backing store to the window; identity transform, whole pixels
    guard("get_backing_store", 0, |s| {
        // while recording a vector export, everything is drawn (nothing restored)
        if s.rec.as_ref().is_some_and(|(r, _)| *r == wid) {
            return 0;
        }
        let Some(area) = ffi::rect(a) else { return 0 };
        let sa = ffi::screen_area(w);
        let Some(ws) = s.wins.get_mut(&wid) else {
            return 0;
        };
        let Some(back) = ws.backing.as_ref() else {
            return 0;
        };
        let (x0, y0) = ((area.xbot - 1).max(sa.xbot), (area.ybot - 1).max(sa.ybot));
        let (x1, y1) = ((area.xtop + 1).min(sa.xtop), (area.ytop + 1).min(sa.ytop));
        let (wd, ht) = (i64::from(x1 - x0), i64::from(y1 - y0));
        let y = ws.sheight - ht - i64::from(y0);
        let back = back.clone();
        ws.surface
            .copy_from(&back, i64::from(x0), y, i64::from(x0), y, wd, ht);
        1
    })
}
extern "C" fn scroll_backing_store(w: Win, wid: c_int, sh: *const Point) -> c_int {
    // grtcairoScrollBackingStore: shift the backing store by (x, -y); when moving down,
    // shift the window instead and copy it back
    guard("scroll_backing_store", 0, |s| {
        let Some(shift) = ffi::rect_of_point(sh) else {
            return 0;
        };
        let sa = ffi::screen_area(w);
        let Some(ws) = s.wins.get_mut(&wid) else {
            return 0;
        };
        let Some(back) = ws.backing.clone() else {
            return 0;
        };
        let (wd, ht) = (i64::from(sa.xtop - sa.xbot), i64::from(sa.ytop - sa.ybot));
        let (xs, ys) = (i64::from(shift.x), -i64::from(shift.y));
        // text drawn before moves with the pixels: its boxes too (raster masks, P4)
        if let Some(tb) = s.text_boxes.as_mut().and_then(|t| t.get_mut(&wid)) {
            let (dx, dy) = (shift.x, -shift.y);
            let moved: Vec<_> = tb
                .iter()
                .map(|b| (b.0 + dx, b.1 + dy, b.2 + dx, b.3 + dy))
                .collect();
            tb.extend(moved);
        }
        let Some(ws) = s.wins.get_mut(&wid) else {
            return 0;
        };
        if ys > 0 {
            ws.surface.copy_from(&back, -xs, -ys, 0, 0, wd, ht);
            let y = ws.sheight - ht;
            let win = ws.surface.clone();
            if let Some(b) = ws.backing.as_mut() {
                b.copy_from(&win, 0, y, 0, y, wd, ht);
            }
        } else if let Some(b) = ws.backing.as_mut() {
            b.copy_from(&back, -xs, -ys, 0, 0, wd, ht);
        }
        1
    })
}
extern "C" fn put_backing_store(w: Win, wid: c_int, a: *const Rect) {
    // grtcairoPutBackingStore: copy area from the window into the backing store
    guard("put_backing_store", (), |s| {
        let Some(area) = ffi::rect(a) else { return };
        let (_, obscured) = ffi::window_kind(w);
        let Some(ws) = s.wins.get_mut(&wid) else {
            return;
        };
        if ws.backing.is_none() {
            return;
        }
        if obscured {
            ws.backing = None;
            return;
        }
        let (wd, ht) = (
            i64::from(area.xtop - area.xbot),
            i64::from(area.ytop - area.ybot),
        );
        let y = ws.sheight - ht - i64::from(area.ybot);
        let win = ws.surface.clone();
        if let Some(b) = ws.backing.as_mut() {
            b.copy_from(
                &win,
                i64::from(area.xbot),
                y,
                i64::from(area.xbot),
                y,
                wd,
                ht,
            );
        }
    })
}
extern "C" fn create_backing_store(w: Win, wid: c_int) {
    // grtcairoCreateBackingStore: layout windows only, screen-area sized
    guard("create_backing_store", (), |s| {
        let (layout, _) = ffi::window_kind(w);
        if !layout {
            return;
        }
        let sa = ffi::screen_area(w);
        let (Ok(wd), Ok(ht)) = (
            usize::try_from(sa.xtop - sa.xbot),
            usize::try_from(sa.ytop - sa.ybot),
        ) else {
            return;
        };
        // Magic creates the backing store when it creates the window, before the first
        // lock: create the window's state here if needed
        let a = ffi::all_area(w);
        let (pw, ph) = (
            usize::try_from(a.xtop - a.xbot).unwrap_or(1).max(1),
            usize::try_from(a.ytop - a.ybot).unwrap_or(1).max(1),
        );
        s.ptrs.insert(wid, w as usize);
        let ws = s.wins.entry(wid).or_insert_with(|| WinState {
            surface: Surface::new(pw, ph, [0, 0, 0]),
            backing: None,
            sheight: i64::from(sa.ytop - sa.ybot),
            ph: f64::from(a.ytop - a.ybot),
        });
        ws.sheight = i64::from(sa.ytop - sa.ybot);
        ws.backing = Some(Surface::new(wd.max(1), ht.max(1), [0, 0, 0]));
    })
}
extern "C" fn free_backing_store(_w: Win, wid: c_int) {
    guard("free_backing_store", (), |s| {
        if let Some(ws) = s.wins.get_mut(&wid) {
            ws.backing = None;
        }
    })
}
extern "C" fn text_size(t: *const c_char, size: c_int, r: *mut Rect) -> c_int {
    guard("text_size", -1, |s| {
        let text = ffi::cstr(t);
        let Some(f) = s.fonts().for_size(size) else {
            return -1;
        };
        let (x0, y0, x1, y1) = f.extents(&text);
        ffi::set_rect(
            r,
            Rect {
                xbot: x0,
                ybot: y0,
                xtop: x1,
                ytop: y1,
            },
        );
        0
    })
}
extern "C" fn put_text(t: *const c_char, p: *const Point, c: *const Rect) {
    guard("put_text", (), |s| {
        let text = ffi::cstr(t);
        let (Some(pos), Some(clip)) = (ffi::rect_of_point(p), ffi::rect(c)) else {
            return;
        };
        let size = s.char_size;
        let paint = s.text_paint();
        let (dx, dy) = s.dev(pos.x, pos.y);
        let (cx0, cy1) = s.dev(clip.xbot, clip.ybot);
        let (cx1, cy0) = s.dev(clip.xtop, clip.ytop);
        let Some(font) = s.fonts().for_size(size).cloned() else {
            return;
        };
        let (bx, by) = (dx.floor() as i32, dy.floor() as i32);
        let (e0, e1, e2, e3) = font.extents(&text);
        // Helvetica's capitals are 0.72 of its size high
        let (_, c0, _, c1) = font.extents(b"B");
        s.record(
            export::Kind::Text(
                f64::from(bx),
                f64::from(by),
                f64::from((c1 - c0).max(1)) / 0.72,
                String::from_utf8_lossy(&text).into_owned(),
            ),
            paint,
            None,
        );
        let Some(wid) = s.cur else { return };
        if let Some(t) = &mut s.text_boxes {
            t.entry(wid)
                .or_default()
                .push((bx + e0, by - e3, bx + e2, by - e1));
        }
        let Some(w) = s.win() else { return };
        let (sw, sh) = (w.surface.w as i32, w.surface.h as i32);
        let mut lit = Vec::new();
        font.draw(&text, bx, by, &mut |x, y| {
            let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            if x >= 0
                && y >= 0
                && x < sw
                && y < sh
                && fx >= cx0
                && fx <= cx1
                && fy >= cy0
                && fy <= cy1
            {
                lit.push((x as usize, y as usize));
            }
        });
        for (x, y) in lit {
            w.surface.set(x, y, paint);
        }
    })
}
extern "C" fn font_text(
    t: *const c_char,
    f: c_int,
    sz: c_int,
    r: c_int,
    p: *const Point,
    _c: *const Rect,
) {
    // grtcairoFontText: Magic's vector-font outlines (DBFontList), transformed as Cairo
    // does, each character's contours filled (non-zero winding) with the current paint
    guard("font_text", (), |s| {
        let contours = ffi::font_outlines(t, f, sz, r, p);
        if std::env::var_os("RMG_DEBUG_FONT").is_some() {
            let txt = String::from_utf8_lossy(&ffi::cstr(t)).into_owned();
            let pos = ffi::rect_of_point(p);
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for (_, pts) in &contours {
                for &(x, y) in pts {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
            eprintln!("font_text {txt:?} font {f} size {sz} rot {r} pos {pos:?}: {} contours, bbox ({x0:.0},{y0:.0})-({x1:.0},{y1:.0})", contours.len());
        }
        if contours.is_empty() {
            return;
        }
        let stip = s.current_stipple();
        let paint = s.text_paint();
        let mut by_char: Vec<(i32, Vec<Contour>)> = Vec::new();
        for (ci, pts) in contours {
            let dev: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| s.devf(x, y)).collect();
            match by_char.last_mut() {
                Some((c, v)) if *c == ci => v.push(dev),
                _ => by_char.push((ci, vec![dev])),
            }
        }
        // SOURCE under full coverage = the premultiplied colour, opaque
        let a = u32::from(paint.alpha);
        let src = Paint {
            rgb: paint
                .rgb
                .map(|c| u8::try_from(u32::from(c) * a / 255).unwrap_or(255)),
            alpha: 255,
        };
        for (_, polys) in &by_char {
            s.record(export::Kind::Path(polys.clone()), src, stip);
        }
        let Some(w) = s.win() else { return };
        let hpx = w.surface.h;
        // one path per character (Cairo fills after each character): its contours'
        // windings add up, so the counters stay open
        for (_, polys) in by_char {
            w.surface
                // grtcairoFontText draws with CAIRO_OPERATOR_SOURCE
                .fill_path(&polys, paint, surface::Op::Source, &|x, y| {
                    State::stipple_bit(stip, hpx, x, y)
                });
        }
    })
}
extern "C" fn set_spattern(table: *mut *mut c_int, n: c_int) {
    guard("set_spattern", (), |s| s.stipples = ffi::stipples(table, n))
}
extern "C" fn draw_grid(prect: *const Rect, _outline: c_int, clip: *const Rect) -> c_int {
    guard("draw_grid", 0, |s| {
        let (Some(p), Some(c)) = (ffi::rect(prect), ffi::rect(clip)) else {
            return 0;
        };
        let (xsize, ysize) = (
            i64::from(p.xtop) - i64::from(p.xbot),
            i64::from(p.ytop) - i64::from(p.ybot),
        );
        if xsize == 0 || ysize == 0 || (xsize >> 16) < 4 || (ysize >> 16) < 4 {
            return 0; // GRID_TOO_SMALL
        }
        let mut shapes = Vec::new();
        let mut x = i64::from(p.xbot) % xsize;
        while x < i64::from(c.xbot) << 16 {
            x += xsize;
        }
        while x < (i64::from(c.xtop) + 1) << 16 {
            let sx = i32::try_from(x >> 16).unwrap_or(0);
            if let Some(sh) = s.line_shape(sx, c.ybot, sx, c.ytop) {
                shapes.push(sh);
            }
            x += xsize;
        }
        let mut y = i64::from(p.ybot) % ysize;
        while y < i64::from(c.ybot) << 16 {
            y += ysize;
        }
        while y < (i64::from(c.ytop) + 1) << 16 {
            let sy = i32::try_from(y >> 16).unwrap_or(0);
            if let Some(sh) = s.line_shape(c.xbot, sy, c.xtop, sy) {
                shapes.push(sh);
            }
            y += ysize;
        }
        s.draw_union(&shapes, None); // one cairo_stroke, not batched
        s.grid_drawn = true;
        1
    })
}
extern "C" fn draw_line(x1: c_int, y1: c_int, x2: c_int, y2: c_int) {
    guard("draw_line", (), |s| {
        if let Some(sh) = s.line_shape(x1, y1, x2, y2) {
            if x1 == x2 || y1 == y2 {
                s.lines.push(sh);
            } else {
                s.diagonals.push(sh);
            }
        }
    })
}
extern "C" fn set_wm_and_c(mask: c_int, color: c_int) {
    guard("set_wm_and_c", (), |s| {
        let mask = if mask == -65 { 127 } else { mask };
        let ink = s.white.is_some() && driver::drawing_labels();
        if ink != s.ink {
            s.flush();
            s.ink = ink;
        }
        if s.color_key == Some((mask, color)) {
            return;
        }
        s.flush();
        let (r, g, b) = driver::get_color(color);
        // Cairo doubles -> 16-bit -> 8-bit (pixman a8r8g8b8)
        let q = |f: f64| u8::try_from(((f.clamp(0.0, 1.0) * 65535.0) as u32) >> 8).unwrap_or(255);
        let paint = if mask == 127 {
            Paint {
                rgb: [r, g, b],
                alpha: 255,
            }
        } else {
            let br = |v: u8| f64::from(v) / 255.0 * 2.0 - 0.8;
            Paint {
                rgb: [q(br(r)), q(br(g)), q(br(b))],
                alpha: q(f64::from(mask) / 127.0),
            }
        };
        s.paint = Some(paint);
        s.color_key = Some((mask, color));
    })
}
extern "C" fn fill_rect(r: *const Rect) {
    guard("fill_rect", (), |s| {
        let Some(r) = ffi::rect(r) else { return };
        let (x0, y1) = s.dev(r.xbot, r.ybot);
        let (x1, y0) = s.dev(r.xtop, r.ytop);
        s.rects.push(Shape::Rect(x0, y0, x1, y1));
    })
}
extern "C" fn set_stipple(n: c_int) {
    guard("set_stipple", (), |s| {
        if s.stipple == n {
            return;
        }
        s.flush();
        s.stipple = n;
    })
}
extern "C" fn set_line_style(_s: c_int) {
    guard("set_line_style", (), |_| ()) // unimplemented in the Cairo driver too
}
extern "C" fn set_char_size(size: c_int) {
    guard("set_char_size", (), |s| s.char_size = size)
}
extern "C" fn fill_polygon(p: *const Point, n: c_int) {
    guard("fill_polygon", (), |s| {
        let pts: Vec<(f64, f64)> = ffi::points(p, n)
            .into_iter()
            .map(|q| s.dev(q.x, q.y))
            .collect();
        if pts.len() < 3 {
            return;
        }
        let stip = s.current_stipple();
        let paint = s.paint();
        s.record(export::Kind::Fill(vec![pts.clone()]), paint, stip);
        let Some(w) = s.win() else { return };
        let hpx = w.surface.h;
        w.surface
            .fill_union(&[pts], paint, &|x, y| State::stipple_bit(stip, hpx, x, y));
    })
}

fn vtable() -> &'static Vtable {
    static VT: std::sync::OnceLock<Vtable> = std::sync::OnceLock::new();
    VT.get_or_init(|| Vtable {
        init: Some(init),
        close: Some(close),
        text_size: Some(text_size),
        lock: Some(lock),
        unlock: Some(unlock),
        draw_glyph: Some(draw_glyph),
        bit_blt: Some(bit_blt),
        read_pixel: Some(read_pixel),
        flush: Some(flush),
        set_cursor: Some(set_cursor),
        set_cmap: Some(set_cmap),
        create_window: Some(create_window),
        delete_window: Some(delete_window),
        configure_window: Some(configure_window),
        over_window: Some(over_window),
        under_window: Some(under_window),
        update_icon: Some(update_icon),
        event_pending: Some(event_pending),
        get_cursor_pos: Some(get_cursor_pos),
        get_backing_store: Some(get_backing_store),
        scroll_backing_store: Some(scroll_backing_store),
        put_backing_store: Some(put_backing_store),
        create_backing_store: Some(create_backing_store),
        free_backing_store: Some(free_backing_store),
        put_text: Some(put_text),
        font_text: Some(font_text),
        set_spattern: Some(set_spattern),
        draw_grid: Some(draw_grid),
        draw_line: Some(draw_line),
        set_wm_and_c: Some(set_wm_and_c),
        fill_rect: Some(fill_rect),
        set_stipple: Some(set_stipple),
        set_line_style: Some(set_line_style),
        set_char_size: Some(set_char_size),
        fill_polygon: Some(fill_polygon),
        screen_w: SCREEN_W.load(Ordering::Relaxed),
        screen_h: SCREEN_H.load(Ordering::Relaxed),
    })
}

/// Install the driver's callbacks. Call before Magic starts with `-d RMG`.
pub fn install() {
    LOG.store(
        std::env::var_os("RMG_DRIVER_LOG").is_some(),
        Ordering::Relaxed,
    );
    driver::set_vtable(vtable());
}

/// Install with a given screen size in pixels (e.g. 800×600 to render reference views).
/// Must be called before the first [`install`].
pub fn install_with_screen(w: i32, h: i32) {
    SCREEN_W.store(w, Ordering::Relaxed);
    SCREEN_H.store(h, Ordering::Relaxed);
    install();
}

/// PNG of window `wid`'s pixels. Must run on the Magic thread (the state is per thread).
pub fn window_png(wid: i32) -> Option<Vec<u8>> {
    ST.with(|s| s.borrow().wins.get(&wid).map(|w| w.surface.to_png()))
}

/// Window `wid`'s pixels (row-major RGB). Magic thread only.
pub fn window_pixels(wid: i32) -> Option<Vec<u8>> {
    ST.with(|s| s.borrow().wins.get(&wid).map(|w| w.surface.px.clone()))
}

/// Start recording window `wid`'s drawing for a vector export (Magic thread). Then make
/// Magic redraw it (e.g. `redraw`) and call [`take_recording`]. False: no such window.
pub fn start_recording(wid: i32) -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let Some(w) = s.wins.get(&wid) else {
            return false;
        };
        // the background: the window's most common colour (sampled), not a corner pixel
        // (that is the caption); PostScript blends transparent fills over it
        let mut counts: HashMap<[u8; 3], u32> = HashMap::new();
        for y in (0..w.surface.h).step_by(5) {
            for x in (0..w.surface.w).step_by(5) {
                *counts.entry(w.surface.get(x, y)).or_insert(0) += 1;
            }
        }
        let bg = counts
            .into_iter()
            .max_by_key(|(c, n)| (*n, *c))
            .map_or([200, 200, 200], |(c, _)| c);
        let rec = export::Recording {
            w: w.surface.w,
            h: w.surface.h,
            bg,
            prims: Vec::new(),
        };
        s.rec = Some((wid, rec));
        true
    })
}

/// The recording started by [`start_recording`] (recording stops).
pub fn take_recording(wid: i32) -> Option<export::Recording> {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        match s.rec.take() {
            Some((w, r)) if w == wid => Some(r),
            other => {
                s.rec = other;
                None
            }
        }
    })
}

/// The off-screen window an export is drawn in: an id Magic never uses.
const EXPORT_WID: i32 = 1_000_001;
const BLACK: Paint = Paint {
    rgb: [0; 3],
    alpha: 255,
};
const WHITE: Paint = Paint {
    rgb: [255; 3],
    alpha: 255,
};

/// The part of a layout to export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    /// the whole cell, cut to what is drawn
    #[default]
    Cell,
    /// what the window shows
    View,
    /// inside Magic's box
    Box,
}

/// How a layout is drawn for an export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw {
    /// which part
    pub area: Area,
    /// a white background, else as on screen
    pub white: bool,
    /// labels
    pub labels: bool,
    /// the grid
    pub grid: bool,
    /// Magic's box, outlined in this colour
    pub outline: Option<[u8; 3]>,
}

/// A drawing for an export, as shapes and as pixels.
#[derive(Clone, Debug)]
pub struct Drawing {
    /// the shapes
    pub rec: export::Recording,
    /// the same, `rec.w` × `rec.h` RGB8 pixels
    pub rgb: Vec<u8>,
    /// the grid is in it (Magic leaves out one with lines too close together)
    pub grid: bool,
}

/// Longer side of an exported cell or box, in pixels, and the room around a cell for labels
/// that stick out of it.
const EXPORT_SIZE: (i32, i32) = (1200, 160);

/// Draw layout window `wid` for an export. Nothing changes in the window: it is drawn off
/// screen. None: not a layout window. Magic thread only.
pub fn draw_layout(wid: i32, d: Draw) -> Option<Result<Drawing, &'static str>> {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied())?;
    let mut size = EXPORT_SIZE;
    // the grid fills the whole drawing: the cell's extent is found without it
    let extent = if d.area == Area::Cell && d.grid {
        match draw_off_screen(ptr, Draw { grid: false, ..d }, size) {
            Ok((x, _)) => match content(&x) {
                Some(c) => Some(c),
                None => return Some(Err(EMPTY)),
            },
            Err(-1) => return None,
            Err(e) => return Some(Err(why(e))),
        }
    } else {
        None
    };
    if d.area == Area::Box {
        size.1 = 0;
    }
    let mut x = match draw_off_screen(ptr, d, size) {
        Ok((x, _)) => x,
        Err(-1) => return None,
        Err(e) => return Some(Err(why(e))),
    };
    if d.area == Area::Cell {
        match extent.or_else(|| content(&x)) {
            Some(c) => crop(&mut x, c),
            None => return Some(Err(EMPTY)),
        }
    }
    Some(Ok(x))
}

const EMPTY: &str = "This cell is empty";

fn why(code: i32) -> &'static str {
    match code {
        -2 => "Draw a box around the part to export first",
        _ => EMPTY,
    }
}

/// Let Magic draw into the off-screen window, then take what it drew. Also the box.
fn draw_off_screen(ptr: usize, d: Draw, size: (i32, i32)) -> Result<(Drawing, Rect), i32> {
    let bg = driver::erase_color();
    let (r, g, b) = driver::get_color(bg);
    let bg_rgb = if d.white { WHITE.rgb } else { [r, g, b] };
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.white = d.white.then_some(bg);
        s.export_bg = bg_rgb;
        s.grid_drawn = false;
        s.rec = Some((EXPORT_WID, export::Recording::default()));
    });
    let area = match d.area {
        Area::Cell => 0,
        Area::View => 1,
        Area::Box => 2,
    };
    // Magic calls the hooks from here, so the state must not be borrowed
    let r = ffi::export_draw(ptr, area, (d.labels, d.grid), size, EXPORT_WID);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if let (Ok(b), Some(c)) = (r, d.outline) {
            s.outline(b, c);
        }
        s.white = None;
        s.ink = false;
        s.ptrs.remove(&EXPORT_WID); // the C side's own record
        if s.cur == Some(EXPORT_WID) {
            s.cur = None;
        }
        let rec = s.rec.take();
        let win = s.wins.remove(&EXPORT_WID);
        let b = r?;
        let (Some((_, mut rec)), Some(win)) = (rec, win) else {
            return Err(-3);
        };
        (rec.w, rec.h, rec.bg) = (win.surface.w, win.surface.h, bg_rgb);
        let drawing = Drawing {
            rec,
            rgb: win.surface.px,
            grid: s.grid_drawn,
        };
        Ok((drawing, b))
    })
}

/// Where a drawing has anything but its background, with a little room around it: x0, y0,
/// x1, y1 (exclusive), starting at a multiple of the 8-pixel stipples.
fn content(d: &Drawing) -> Option<[usize; 4]> {
    const PAD: usize = 12;
    let (w, h) = (d.rec.w, d.rec.h);
    let mut found: Option<[usize; 4]> = None;
    for (i, _) in (d.rgb.chunks_exact(3).enumerate()).filter(|(_, p)| **p != d.rec.bg) {
        let (x, y) = (i % w, i / w);
        // the outermost pixels are half covered (window_interior)
        if x == 0 || y == 0 || x + 1 >= w || y + 1 >= h {
            continue;
        }
        let f = found.get_or_insert([x, y, x + 1, y + 1]);
        *f = [f[0].min(x), f[1].min(y), f[2].max(x + 1), f[3].max(y + 1)];
    }
    found.map(|[x0, y0, x1, y1]| {
        [
            x0.saturating_sub(PAD) / 8 * 8,
            y0.saturating_sub(PAD) / 8 * 8,
            (x1 + PAD).min(w),
            (y1 + PAD).min(h),
        ]
    })
}

/// Cut a drawing to [`content`]'s area.
fn crop(d: &mut Drawing, [x0, y0, x1, y1]: [usize; 4]) {
    let row = d.rec.w * 3;
    d.rgb = (y0..y1)
        .flat_map(|y| &d.rgb[y * row + x0 * 3..y * row + x1 * 3])
        .copied()
        .collect();
    d.rec.crop(x0, y0, x1 - x0, y1 - y0);
}

/// x0, y0, x1, y1 in device space.
pub type TextBox = (i32, i32, i32, i32);

/// Keep the boxes of the text drawn from now on, for [`take_text_boxes`] (Magic thread).
/// Only for a run that takes them: the lists grow with every redraw and scroll.
pub fn record_text_boxes() {
    ST.with(|s| {
        s.borrow_mut().text_boxes.get_or_insert_default();
    });
}

/// Device-space boxes (x0, y0, x1, y1) of the text drawn in window `wid` since the last
/// call (Magic thread); used to mask text in raster comparisons.
pub fn take_text_boxes(wid: i32) -> Vec<TextBox> {
    ST.with(|s| {
        let boxes = s.borrow_mut().text_boxes.as_mut()?.remove(&wid);
        boxes
    })
    .unwrap_or_default()
}

/// The area of window `wid` changed since the last call (x0, y0, x1, y1 inclusive, device
/// pixels), for uploading only what changed to the screen. Magic thread only.
pub fn take_dirty(wid: i32) -> Option<(usize, usize, usize, usize)> {
    ST.with(|s| {
        s.borrow_mut()
            .wins
            .get_mut(&wid)
            .and_then(|w| w.surface.take_dirty())
    })
}

/// A copy of a window's pixels for the UI thread, with the area changed since the UI last
/// uploaded it.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// width, height in pixels
    pub w: usize,
    /// see `w`
    pub h: usize,
    /// RGB8 pixels, row-major
    pub rgb: Vec<u8>,
    /// changed area (x0, y0, x1, y1 inclusive) not yet uploaded by the UI
    pub dirty: Option<(usize, usize, usize, usize)>,
    /// the window's Magic client ("layout", "netlist", "color", ...)
    pub client: String,
    /// Magic's box in this window: left, top, right, bottom in pixels (y down). Sides out of
    /// view lie just outside the window.
    pub tool_box: Option<[i32; 4]>,
}

/// Copy what changed in window `wid` into `f` (all of it if the size changed). Returns
/// true if anything was copied. Magic thread only.
pub fn copy_frame(wid: i32, f: &mut Frame) -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if f.client.is_empty() {
            if let Some(&p) = s.ptrs.get(&wid) {
                f.client = ffi::window_client(p);
            }
        }
        let tool_box = s.ptrs.get(&wid).and_then(|&p| ffi::window_box(p));
        let Some(ws) = s.wins.get_mut(&wid) else {
            return false;
        };
        let surf = &mut ws.surface;
        let h = i32::try_from(surf.h).unwrap_or(0);
        f.tool_box = tool_box.map(|r| [r.xbot, h - r.ytop, r.xtop, h - r.ybot]);
        if f.w != surf.w || f.h != surf.h {
            f.w = surf.w;
            f.h = surf.h;
            f.rgb = surf.px.clone();
            surf.take_dirty();
            f.dirty = Some((0, 0, surf.w.saturating_sub(1), surf.h.saturating_sub(1)));
            return true;
        }
        let Some((x0, y0, x1, y1)) = surf.take_dirty() else {
            return false;
        };
        for y in y0..=y1.min(surf.h.saturating_sub(1)) {
            let a = (y * surf.w + x0) * 3;
            let b = (y * surf.w + x1.min(surf.w.saturating_sub(1))) * 3 + 3;
            f.rgb[a..b].copy_from_slice(&surf.px[a..b]);
        }
        f.dirty = Some(match f.dirty {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
        true
    })
}

/// Resize window `wid` to `w`×`h` pixels (frame (0,0)-(w,h), as Tk configures it) and
/// redisplay. Magic thread only.
pub fn reframe(wid: i32, w: i32, h: i32) {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
    if let Some(p) = ptr {
        ffi::reframe(p, w, h);
    }
}

/// Deliver a key or button press to window `wid` as Magic's Tk/Cairo driver does (the
/// macro bound to `keywstate` runs with the pointer at (x, y), window pixels, y up).
/// Interactive macros (`:` in the default .magicrc) return their text for the console's
/// command line. Magic thread only.
pub fn input(wid: i32, keywstate: i32, x: i32, y: i32) -> Input {
    set_input_pending(false); // delivered
    let ptr = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.pointer = Some((wid, x, y));
        s.ptrs.get(&wid).copied()
    });
    ptr.map_or(Input::None, |p| ffi::input(p, keywstate, x, y))
}

/// Tests: Magic's window / input hooks called as Magic calls them (GrWindowId,
/// GrEventPending, GrReadPixel, GrGetCursorRootPos). Magic thread only.
pub mod hook_calls {
    use super::ST;
    /// GrWindowId(name)
    pub fn window_id(name: &str) -> i32 {
        rmg_sys::driver::hook_calls::window_id(name)
    }
    /// GrClose() (as Magic at exit)
    pub fn close() {
        rmg_sys::driver::hook_calls::close()
    }
    /// GrEventPending()
    pub fn event_pending() -> i32 {
        rmg_sys::driver::hook_calls::event_pending()
    }
    /// GrReadPixel in window `wid`
    pub fn read_pixel(wid: i32, x: i32, y: i32) -> i32 {
        let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
        ptr.map_or(-1, |p| super::ffi::read_pixel_hook(p, x, y))
    }
    /// GrGetCursorRootPos in window `wid`
    pub fn cursor_root_pos(wid: i32) -> Option<(i32, i32)> {
        let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
        ptr.and_then(super::ffi::cursor_root_pos_hook)
    }
}

/// Visibility of `names` in layout window `wid` (`see` / `see no`): Some(true / false),
/// None for an unknown name or window. Magic thread only.
pub fn layers_visible(wid: i32, names: &[String]) -> Vec<Option<bool>> {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
    names
        .iter()
        .map(|n| ptr.and_then(|p| ffi::layer_visible(p, n)))
        .collect()
}

/// Which of the layers `names` the layout in window `wid` uses, with its subcells; None
/// without such a window. Magic thread only.
pub fn layers_used(wid: i32, names: &[String]) -> Option<Vec<bool>> {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied())?;
    ffi::layers_used(ptr, names)
}

/// A layer's home plane (number, name, is a contact / via), from Magic's tables; None
/// for an unknown name (and for errors / labels / subcell). Magic thread only.
pub fn layer_plane(name: &str) -> Option<(i32, String, bool)> {
    driver::layer_plane(name)
}

/// True if a macro is bound to `keywstate` in window `wid` (its client's macros, e.g. the
/// current tool's Button4/Button5). Magic thread only.
pub fn has_macro(wid: i32, keywstate: i32) -> bool {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
    ptr.is_some_and(|p| ffi::has_macro(p, keywstate))
}

/// True when Magic marks window `wid` obscured (debugging). Magic thread only.
pub fn window_obscured(wid: i32) -> bool {
    let ptr = ST.with(|s| s.borrow().ptrs.get(&wid).copied());
    ptr.is_some_and(|p| ffi::window_kind(p as Win).1)
}

/// Set Magic's pointer to (x, y) in window `wid` (window pixels, y up), so the next
/// command acts on that window. False for an unknown window. Magic thread only.
pub fn set_point(wid: i32, x: i32, y: i32) -> bool {
    let ptr = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.pointer = Some((wid, x, y));
        s.ptrs.get(&wid).copied()
    });
    ptr.is_some_and(|p| ffi::set_point(p, x, y))
}

/// Icon of a layer for the palette: `size`×`size` RGB pixels drawn by Magic's display
/// styles exactly as its Tk layer images (`errors`, `labels`, `subcell` too); None for an
/// unknown layer. Magic thread only.
pub fn layer_icon(name: &str, size: i32, disabled: bool) -> Option<Vec<u8>> {
    const ICON_WID: i32 = 1_000_000; // a window id Magic never uses
    if !driver::layer_icon(name, size, disabled, ICON_WID) {
        return None;
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.ptrs.remove(&ICON_WID); // the C side's MagWindow was on its stack
        if s.cur == Some(ICON_WID) {
            s.cur = None;
        }
        s.wins.remove(&ICON_WID).map(|w| w.surface.px)
    })
}

/// Run Magic's redisplay now. Magic thread only.
pub fn update() {
    driver::wind_update();
}

/// Window `wid`'s pixels without the 1-pixel border (row-major RGB). The border pixels
/// depend on drawing history (Cairo's half-pixel projection half-covers column 0 and never
/// draws the last row, also in Magic's C driver), so comparisons skip them
/// (docs/audit/04-graphics-hooks.md). Magic thread only.
pub fn window_interior(wid: i32) -> Option<Vec<u8>> {
    ST.with(|s| {
        let s = s.borrow();
        let surf = &s.wins.get(&wid)?.surface;
        let mut out = Vec::new();
        for y in 1..surf.h.saturating_sub(1) {
            out.extend_from_slice(&surf.px[(y * surf.w + 1) * 3..(y * surf.w + surf.w - 1) * 3]);
        }
        Some(out)
    })
}

/// PNG of window `wid`'s backing store, if it has one (debugging). Magic thread only.
pub fn backing_png(wid: i32) -> Option<Vec<u8>> {
    ST.with(|s| {
        s.borrow()
            .wins
            .get(&wid)
            .and_then(|w| w.backing.as_ref().map(Surface::to_png))
    })
}

/// Ids of the windows that have pixels (on the Magic thread).
pub fn window_ids() -> Vec<i32> {
    ST.with(|s| {
        let mut v: Vec<i32> = s.borrow().wins.keys().copied().collect();
        v.sort_unstable();
        v
    })
}

/// True when the command line selects the rMagic driver (`-d RMG`, case-insensitive).
pub fn selected(args: &[String]) -> bool {
    args.windows(2)
        .any(|w| w[0] == "-d" && w[1].eq_ignore_ascii_case("rmg"))
}

#[cfg(test)]
mod tests {
    use super::selected;

    #[test]
    fn selects_rmg() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(selected(&a(&["rmagic", "-d", "RMG"])));
        assert!(selected(&a(&["rmagic", "-d", "rmg", "-noconsole"])));
        assert!(!selected(&a(&["rmagic", "-dnull"])));
        assert!(!selected(&a(&["rmagic", "-d", "XR"])));
    }
}
