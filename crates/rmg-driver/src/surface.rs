// SPDX-License-Identifier: MIT
//! Pixel surface and rasterizer that reproduce Magic's Cairo driver
//! (`graphics/grTCairo*.c` on Cairo's image backend / pixman).
//!
//! Coverage: pixman samples each pixel on a 17 (x) × 15 (y) grid = 255 samples, so the
//! covered-sample count is the 8-bit coverage. Sample positions are pixman's fixed-point
//! ones; a sample exactly on an edge counts for the right/top side, so a half-pixel edge
//! covers 8/17 (left), 9/17 (right), 8/15 (top), 7/15 (bottom), as measured on the C
//! raster reference (docs/plan/P4-driver/README.md, P4-2).
//!
//! Compositing: OVER with an 8-bit mask, pixman's `MUL_UN8` rounding.

/// Samples per pixel in x and y (pixman, 8-bit antialiasing).
pub const SX: usize = 17;
/// see [`SX`]
pub const SY: usize = 15;

/// Sample offsets inside a pixel, in units of 1/65536 (pixman 16.16 fixed point).
fn sample_x(i: usize) -> f64 {
    (1928.0 + 3855.0 * i as f64) / 65536.0
}
fn sample_y(j: usize) -> f64 {
    (2185.0 + 4369.0 * j as f64) / 65536.0
}

/// Cairo keeps coordinates in 24.8 fixed point (`_cairo_fixed_from_double`: round to the
/// nearest 1/256 pixel) before pixman rasterizes them: at fractional zoom this moves edges
/// and so their coverage.
fn fixed_24_8(v: f64) -> f64 {
    (v * 256.0).round_ties_even() / 256.0
}

/// A shape's points in Cairo's 24.8 fixed point.
fn to_fixed(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    pts.iter()
        .map(|&(x, y)| (fixed_24_8(x), fixed_24_8(y)))
        .collect()
}

/// `MUL_UN8`: a*b/255 with pixman's rounding.
fn mul_un8(a: u32, b: u32) -> u32 {
    let t = a * b + 0x80;
    ((t >> 8) + t) >> 8
}

/// An RGB surface (the window's pixels), row-major, top row first.
#[derive(Clone, Debug)]
pub struct Surface {
    /// width in pixels
    pub w: usize,
    /// height in pixels
    pub h: usize,
    /// RGB8, `w * h * 3` bytes
    pub px: Vec<u8>,
    /// Bounding box (x0, y0, x1, y1), inclusive, of pixels changed since
    /// [`Surface::take_dirty`] (for the UI: upload only what changed).
    pub dirty: Option<(usize, usize, usize, usize)>,
}

/// Cairo compositing operator of a fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// OVER: the colour blends with what is there
    Over,
    /// SOURCE: the (premultiplied) colour replaces what is there, mixed only by the edge
    /// coverage (Magic's vector-font text: `grtcairoFontText`)
    Source,
}

/// Source colour (straight RGB) and its alpha (0..=255).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    /// red, green, blue
    pub rgb: [u8; 3],
    /// opacity
    pub alpha: u8,
}

impl Surface {
    /// A `w`×`h` surface filled with `rgb`.
    pub fn new(w: usize, h: usize, rgb: [u8; 3]) -> Surface {
        let mut px = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            px.extend_from_slice(&rgb);
        }
        Surface {
            w,
            h,
            px,
            dirty: Some((0, 0, w.saturating_sub(1), h.saturating_sub(1))),
        }
    }

    fn touch(&mut self, x: usize, y: usize) {
        self.dirty = Some(match self.dirty {
            None => (x, y, x, y),
            Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
        });
    }

    /// The changed area since the last call, and reset it.
    pub fn take_dirty(&mut self) -> Option<(usize, usize, usize, usize)> {
        self.dirty.take()
    }

    /// Copy the `w`×`h` block at (sx, sy) of `src` to (dx, dy) here; pixels whose source
    /// lies outside `src` become black (Cairo OPERATOR_SOURCE from a surface pattern:
    /// transparent, shown black on a 24-bit visual).
    pub fn copy_from(&mut self, src: &Surface, sx: i64, sy: i64, dx: i64, dy: i64, w: i64, h: i64) {
        let same = std::ptr::eq(src, self);
        let (fw, fh) = (src.w as i64, src.h as i64);
        self.copy_spans(same, fw, fh, sx, sy, dx, dy, w, h, |me, rows| {
            // rows: (dst start, src start or None for black, length in pixels)
            for (d, s0, n) in rows {
                match s0 {
                    Some(s0) if same => me.px.copy_within(s0 * 3..(s0 + n) * 3, d * 3),
                    Some(s0) => {
                        me.px[d * 3..(d + n) * 3].copy_from_slice(&src.px[s0 * 3..(s0 + n) * 3])
                    }
                    None => me.px[d * 3..(d + n) * 3].fill(0),
                }
            }
        });
    }

    /// The row spans of a block copy, clipped to this surface: for each destination row (in
    /// an order that is safe when source and destination are the same surface), the parts
    /// whose source lies inside the `fw`×`fh` source (copied) or outside it (black).
    #[allow(clippy::too_many_arguments)]
    fn copy_spans(
        &mut self,
        same: bool,
        fw: i64,
        fh: i64,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        w: i64,
        h: i64,
        mut apply: impl FnMut(&mut Surface, Vec<(usize, Option<usize>, usize)>),
    ) {
        let (tw, th) = (self.w as i64, self.h as i64);
        let (x0, x1) = (dx.max(0), (dx + w.max(0)).min(tw));
        let (y0, y1) = (dy.max(0), (dy + h.max(0)).min(th));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let rows: Vec<i64> = if same && sy < dy {
            (y0..y1).rev().collect() // copying down: bottom rows first
        } else {
            (y0..y1).collect()
        };
        for ty in rows {
            let fy = sy + (ty - dy);
            let mut spans = Vec::new();
            let row = (ty * tw) as usize;
            if fy < 0 || fy >= fh {
                spans.push((row + x0 as usize, None, (x1 - x0) as usize));
            } else {
                // source columns sx + (tx - dx) inside [0, fw)
                let in0 = (dx - sx).max(x0).min(x1);
                let in1 = (dx - sx + fw).max(x0).min(x1);
                if in0 > x0 {
                    spans.push((row + x0 as usize, None, (in0 - x0) as usize));
                }
                if in1 > in0 {
                    let s0 = (fy * fw + sx + (in0 - dx)) as usize;
                    spans.push((row + in0 as usize, Some(s0), (in1 - in0) as usize));
                }
                if x1 > in1.max(in0) {
                    let a = in1.max(in0);
                    spans.push((row + a as usize, None, (x1 - a) as usize));
                }
            }
            apply(self, spans);
        }
        self.touch_rect(
            x0 as usize,
            y0 as usize,
            (x1 - 1) as usize,
            (y1 - 1) as usize,
        );
    }

    fn touch_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        self.dirty = Some(match self.dirty {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
    }

    /// The pixel at (x, y).
    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }

    /// Set pixel (x, y) to `paint` (Cairo OPERATOR_SOURCE, as for interface text).
    pub fn set(&mut self, x: usize, y: usize, paint: Paint) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 3;
            self.px[i..i + 3].copy_from_slice(&paint.rgb);
            self.touch(x, y);
        }
    }

    /// Composite `paint` over pixel (x, y) with full coverage, with the paint's
    /// premultiplied source `src` and inverse alpha `ia` precomputed (same result as
    /// `blend(.., 255)`); opaque paint is a plain write. Does not mark the pixel dirty.
    #[inline]
    fn blend_full(&mut self, x: usize, y: usize, src: [u32; 3], ia: u32, opaque: Option<[u8; 3]>) {
        let i = (y * self.w + x) * 3;
        if let Some(rgb) = opaque {
            self.px[i..i + 3].copy_from_slice(&rgb);
            return;
        }
        for c in 0..3 {
            let d = mul_un8(u32::from(self.px[i + c]), ia);
            self.px[i + c] = u8::try_from((src[c] + d).min(255)).unwrap_or(255);
        }
    }

    /// SOURCE with mask `m` on an RGB surface (pixman: src·m + dst·(1−m), the premultiplied
    /// source; the alpha channel is dropped).
    fn blend_source(&mut self, x: usize, y: usize, paint: Paint, m: u32) {
        if m == 0 {
            return;
        }
        let a = u32::from(paint.alpha);
        let i = (y * self.w + x) * 3;
        for c in 0..3 {
            let s = mul_un8(u32::from(paint.rgb[c]), a);
            let d = u32::from(self.px[i + c]);
            let t = s * m + d * (255 - m) + 0x80;
            self.px[i + c] = u8::try_from((((t >> 8) + t) >> 8).min(255)).unwrap_or(255);
        }
        self.touch(x, y);
    }

    /// Composite `paint` over pixel (x, y) with mask `m` (0..=255).
    fn blend(&mut self, x: usize, y: usize, paint: Paint, m: u32) {
        if m == 0 {
            return;
        }
        let a = mul_un8(u32::from(paint.alpha), m); // effective alpha
        let i = (y * self.w + x) * 3;
        for c in 0..3 {
            let s = mul_un8(u32::from(paint.rgb[c]), a); // premultiplied source
            let d = mul_un8(u32::from(self.px[i + c]), 255 - a);
            self.px[i + c] = u8::try_from((s + d).min(255)).unwrap_or(255);
        }
        self.touch(x, y);
    }

    /// Fill the union of device-space polygons (each non-zero winding, as one Cairo path
    /// per batch) with `paint`; coverage is multiplied by `pattern(x, y)` (stipple bit).
    /// Overlapping shapes count once, as in Cairo. Axis-aligned rectangles take a fast
    /// path (separable sample masks); other polygons are sampled point by point.
    pub fn fill_union(
        &mut self,
        polys: &[Vec<(f64, f64)>],
        paint: Paint,
        pattern: &dyn Fn(usize, usize) -> bool,
    ) {
        if self.w == 0 || self.h == 0 {
            return;
        }
        let fixed: Vec<Vec<(f64, f64)>> = polys.iter().map(|p| to_fixed(p)).collect();
        let polys = &fixed;
        let clampi = |v: f64, hi: usize| -> usize {
            if v <= 0.0 {
                0
            } else {
                (v as usize).min(hi)
            }
        };
        // pixel range of each shape, and of the whole batch: all work stays inside the
        // batch's bounding box (a batch is often a few small rectangles; allocating and
        // scanning the whole window per batch made Retina redraws ~4x slower)
        struct Shape<'a> {
            pts: &'a [(f64, f64)],
            rect: Option<(f64, f64, f64, f64)>,
            px: (usize, usize),
            py: (usize, usize),
        }
        let mut shapes: Vec<Shape> = Vec::with_capacity(polys.len());
        let (mut bx0, mut by0, mut bx1, mut by1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for pts in polys {
            if pts.len() < 3 {
                continue;
            }
            let rect = axis_aligned_rect(pts);
            let (x0, y0, x1, y1) = match rect {
                Some(r) => r,
                None => pts.iter().fold(
                    (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
                    |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)),
                ),
            };
            let px = (clampi(x0.floor(), self.w), clampi(x1.ceil() + 1.0, self.w));
            let py = (clampi(y0.floor(), self.h), clampi(y1.ceil() + 1.0, self.h));
            if px.0 >= px.1 || py.0 >= py.1 {
                continue;
            }
            bx0 = bx0.min(px.0);
            bx1 = bx1.max(px.1);
            by0 = by0.min(py.0);
            by1 = by1.max(py.1);
            shapes.push(Shape { pts, rect, px, py });
        }
        if shapes.is_empty() {
            return;
        }
        // each pixel is blended once, so the order does not matter
        let a = u32::from(paint.alpha);
        let src = paint.rgb.map(|c| mul_un8(u32::from(c), a));
        let opaque = (paint.alpha == 255).then_some(paint.rgb);
        if let [Shape {
            rect: Some((x0, y0, x1, y1)),
            ..
        }] = shapes[..]
        {
            // one rectangle, as most batches are: nothing to unite
            let xm = x_masks(x0, x1, bx0, bx1);
            for y in by0..by1 {
                let ym = y_mask(y0, y1, y);
                if ym == 0 {
                    continue;
                }
                for (x, m) in (bx0..bx1).zip(&xm) {
                    if *m == 0 || !pattern(x, y) {
                        continue;
                    }
                    if *m == FULL_X && ym == FULL_Y {
                        self.blend_full(x, y, src, 255 - a, opaque);
                    } else {
                        self.blend(x, y, paint, m.count_ones() * ym.count_ones());
                    }
                }
            }
            self.touch_rect(bx0, by0, bx1 - 1, by1 - 1);
            return;
        }
        let bw = bx1 - bx0;
        let local = |px: usize, py: usize| (py - by0) * bw + (px - bx0);
        // full coverage per pixel; partial coverage as sample masks, found through `slot`
        // (0 = none, else index + 1 into `masks`; a fully covered pixel drops its mask)
        let mut full = vec![0u8; bw * (by1 - by0)];
        let mut slot = vec![0u32; bw * (by1 - by0)];
        let mut masks: Vec<(usize, [u32; SY])> = Vec::new();
        const DEAD: usize = usize::MAX;
        let mut cuts = Vec::new();
        let mut row: Vec<[u32; SY]> = Vec::new();
        for sh in &shapes {
            if let Some((x0, x1_, y0, y1_)) = sh.rect.map(|(x0, y0, x1, y1)| (x0, x1, y0, y1)) {
                let (y0, y1) = (y0, y1_);
                let x1 = x1_;
                let xm = x_masks(x0, x1, sh.px.0, sh.px.1);
                for py in sh.py.0..sh.py.1 {
                    let ym = y_mask(y0, y1, py);
                    if ym == 0 {
                        continue;
                    }
                    for (k, px) in (sh.px.0..sh.px.1).enumerate() {
                        let xmk = xm[k];
                        if xmk == 0 {
                            continue;
                        }
                        let li = local(px, py);
                        if full[li] != 0 {
                            continue;
                        }
                        if xmk == FULL_X && ym == FULL_Y {
                            full[li] = 1;
                            if slot[li] != 0 {
                                masks[slot[li] as usize - 1].0 = DEAD;
                                slot[li] = 0;
                            }
                            continue;
                        }
                        if slot[li] == 0 {
                            masks.push((li, [0; SY]));
                            slot[li] = u32::try_from(masks.len()).unwrap_or(u32::MAX);
                        }
                        let e = &mut masks[slot[li] as usize - 1].1;
                        for (j, row) in e.iter_mut().enumerate() {
                            if ym >> j & 1 == 1 {
                                *row |= xmk;
                            }
                        }
                    }
                }
            } else {
                // only the samples the polygon covers are visited: the X of a contact seen
                // from close by is two thin lines in a box as large as the window
                let contour = [sh.pts];
                row.clear();
                row.resize(sh.px.1 - sh.px.0, [0; SY]);
                for py in sh.py.0..sh.py.1 {
                    let (mut lo, mut hi) = (usize::MAX, 0);
                    for (j, offset) in (0..SY).map(sample_y).enumerate() {
                        let y = py as f64 + offset;
                        covered(&contour, y, sh.px, &mut cuts, |a, b| {
                            let (pa, pb) = (a / SX, (b - 1) / SX);
                            lo = lo.min(pa);
                            hi = hi.max(pb + 1);
                            for p in pa..=pb {
                                let from = a.max(p * SX) - p * SX;
                                let to = b.min((p + 1) * SX) - p * SX;
                                row[p - sh.px.0][j] |= (FULL_X >> (SX - (to - from))) << from;
                            }
                        });
                    }
                    for px in lo..hi {
                        let rows = std::mem::take(&mut row[px - sh.px.0]);
                        let li = local(px, py);
                        if full[li] != 0 || rows == [0; SY] {
                            continue;
                        }
                        if rows == [FULL_X; SY] {
                            full[li] = 1;
                            if slot[li] != 0 {
                                masks[slot[li] as usize - 1].0 = DEAD;
                                slot[li] = 0;
                            }
                            continue;
                        }
                        if slot[li] == 0 {
                            masks.push((li, [0; SY]));
                            slot[li] = u32::try_from(masks.len()).unwrap_or(u32::MAX);
                        }
                        let e = &mut masks[slot[li] as usize - 1].1;
                        for (a, b) in e.iter_mut().zip(rows) {
                            *a |= b;
                        }
                    }
                }
            }
        }
        let mut drew = false;
        for (y, line) in (by0..).zip(full.chunks(bw)) {
            for (x, part) in (bx0..).step_by(64).zip(line.chunks(64)) {
                // (thin shapes leave most of the box empty)
                if !part.contains(&1) {
                    continue;
                }
                for (x, f) in (x..).zip(part) {
                    if *f != 0 && pattern(x, y) {
                        self.blend_full(x, y, src, 255 - a, opaque);
                        drew = true;
                    }
                }
            }
        }
        if drew {
            self.touch_rect(bx0, by0, bx1 - 1, by1 - 1);
        }
        for (li, rows) in masks {
            if li == DEAD {
                continue;
            }
            let (x, y) = (bx0 + li % bw, by0 + li / bw);
            if !pattern(x, y) {
                continue;
            }
            let n: u32 = rows.iter().map(|r| r.count_ones()).sum();
            self.blend(x, y, paint, n);
        }
    }

    /// Fill axis-aligned rectangles (device space, x0 < x1, y0 < y1) the way Cairo
    /// composites a *clip* made of boxes (Magic draws stippled layers as
    /// `cairo_clip(rects); cairo_mask(stipple)`): coverage is the exact overlap area in
    /// Cairo's 24.8 fixed point (no sample grid), the largest over the boxes; then multiplied by `pattern(x, y)`. Measured on the C raster reference
    /// (P4 debug 2026-12-23-raster-calibration, 2026-12-24 section).
    pub fn fill_boxes_exact(
        &mut self,
        rects: &[(f64, f64, f64, f64)],
        paint: Paint,
        pattern: &dyn Fn(usize, usize) -> bool,
    ) {
        if self.w == 0 || self.h == 0 || rects.is_empty() {
            return;
        }
        // in 1/256 pixel units (24.8 fixed)
        let fx = |v: f64| (v * 256.0).round_ties_even() as i64;
        let wmax = self.w as i64 * 256;
        let hmax = self.h as i64 * 256;
        let boxes: Vec<(i64, i64, i64, i64)> = rects
            .iter()
            .map(|&(x0, y0, x1, y1)| {
                (
                    fx(x0).clamp(0, wmax),
                    fx(y0).clamp(0, hmax),
                    fx(x1).clamp(0, wmax),
                    fx(y1).clamp(0, hmax),
                )
            })
            .filter(|b| b.0 < b.2 && b.1 < b.3)
            .collect();
        if boxes.is_empty() {
            return;
        }
        let bx0 = boxes.iter().map(|b| b.0).min().unwrap_or(0) / 256;
        let by0 = boxes.iter().map(|b| b.1).min().unwrap_or(0) / 256;
        let bx1 = ((boxes.iter().map(|b| b.2).max().unwrap_or(0) + 255) / 256) as usize;
        let by1 = ((boxes.iter().map(|b| b.3).max().unwrap_or(0) + 255) / 256) as usize;
        let (bx0, by0) = (bx0 as usize, by0 as usize);
        let bw = bx1 - bx0;
        // coverage per pixel in 1/65536 of a pixel
        let mut cov = vec![0u32; bw * (by1 - by0)];
        let span =
            |a: i64, b: i64, p: i64| -> i64 { (b.min(p * 256 + 256) - a.max(p * 256)).max(0) };
        for &(x0, y0, x1, y1) in &boxes {
            for py in (y0 / 256)..((y1 + 255) / 256) {
                let yc = span(y0, y1, py);
                if yc == 0 {
                    continue;
                }
                for px in (x0 / 256)..((x1 + 255) / 256) {
                    let xc = span(x0, x1, px);
                    let i = (py as usize - by0) * bw + (px as usize - bx0);
                    // boxes combine by the larger coverage, not the sum: two boxes meeting
                    // on a half pixel leave it half covered, as on the C reference
                    cov[i] = cov[i].max((xc * yc) as u32);
                }
            }
        }
        let mut drew = false;
        for (i, c) in cov.iter().enumerate() {
            if *c == 0 {
                continue;
            }
            let (x, y) = (bx0 + i % bw, by0 + i / bw);
            if !pattern(x, y) {
                continue;
            }
            // 8-bit coverage, as the A8 clip mask holds it
            // (truncated: half coverage gives 127, as the C reference's 105 over 200)
            let m = (*c * 255) >> 16;
            self.blend(x, y, paint, m);
            drew = true;
        }
        if drew {
            self.touch_rect(bx0, by0, bx1 - 1, by1 - 1);
        }
    }

    /// Fill one path made of several closed contours (sub-paths) with the non-zero winding
    /// rule over all of them together, as Cairo fills a path: a contour running the other
    /// way cuts a hole (the counters of a vector-font character). Coverage is sampled as in
    /// [`Surface::fill_union`] and multiplied by `pattern(x, y)`.
    pub fn fill_path(
        &mut self,
        contours: &[Vec<(f64, f64)>],
        paint: Paint,
        op: Op,
        pattern: &dyn Fn(usize, usize) -> bool,
    ) {
        if self.w == 0 || self.h == 0 {
            return;
        }
        let fixed: Vec<Vec<(f64, f64)>> = contours.iter().map(|c| to_fixed(c)).collect();
        let contours = &fixed;
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for c in contours {
            for &(x, y) in c {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x0 > x1 {
            return;
        }
        let clampi = |v: f64, hi: usize| -> usize {
            if v <= 0.0 {
                0
            } else {
                (v as usize).min(hi)
            }
        };
        let (px0, px1) = (clampi(x0.floor(), self.w), clampi(x1.ceil() + 1.0, self.w));
        let (py0, py1) = (clampi(y0.floor(), self.h), clampi(y1.ceil() + 1.0, self.h));
        let live: Vec<&[(f64, f64)]> = (contours.iter())
            .filter(|c| c.len() >= 3)
            .map(Vec::as_slice)
            .collect();
        if px0 >= px1 {
            return;
        }
        let mut cuts = Vec::new();
        let mut row = vec![0u32; px1 - px0];
        for py in py0..py1 {
            let (mut lo, mut hi) = (usize::MAX, 0);
            for j in 0..SY {
                let y = py as f64 + sample_y(j);
                covered(&live, y, (px0, px1), &mut cuts, |a, b| {
                    let (pa, pb) = (a / SX, (b - 1) / SX);
                    lo = lo.min(pa);
                    hi = hi.max(pb + 1);
                    for p in pa..=pb {
                        let n = b.min((p + 1) * SX) - a.max(p * SX);
                        row[p - px0] += u32::try_from(n).unwrap_or(0);
                    }
                });
            }
            for px in lo..hi {
                let n = std::mem::take(&mut row[px - px0]);
                if n > 0 && pattern(px, py) {
                    match op {
                        Op::Over => self.blend(px, py, paint, n),
                        Op::Source => self.blend_source(px, py, paint, n),
                    }
                }
            }
        }
    }

    /// Encode as PNG (RGB8, stored deflate blocks: no compression dependency).
    pub fn to_png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.h * (self.w * 3 + 1));
        for y in 0..self.h {
            raw.push(0);
            raw.extend_from_slice(&self.px[y * self.w * 3..(y + 1) * self.w * 3]);
        }
        let mut z = vec![0x78, 0x01];
        let mut chunks = raw.chunks(65535).peekable();
        if chunks.peek().is_none() {
            z.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
        }
        while let Some(c) = chunks.next() {
            z.push(u8::from(chunks.peek().is_none()));
            let n = u16::try_from(c.len()).unwrap_or(u16::MAX);
            z.extend_from_slice(&n.to_le_bytes());
            z.extend_from_slice(&(!n).to_le_bytes());
            z.extend_from_slice(c);
        }
        z.extend_from_slice(&adler32(&raw).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&u32::try_from(self.w).unwrap_or(0).to_be_bytes());
        ihdr.extend_from_slice(&u32::try_from(self.h).unwrap_or(0).to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}

const FULL_X: u32 = (1 << SX) - 1;
const FULL_Y: u32 = (1 << SY) - 1;

/// Samples of pixel column `px` with x in (x0, x1] (bit i = sample i).
fn x_mask(x0: f64, x1: f64, px: usize) -> u32 {
    (0..SX).fold(0, |m, i| {
        let x = px as f64 + sample_x(i);
        if x > x0 && x <= x1 {
            m | 1 << i
        } else {
            m
        }
    })
}

/// [`x_mask`] of each pixel column from `px0` to `px1`.
fn x_masks(x0: f64, x1: f64, px0: usize, px1: usize) -> Vec<u32> {
    (px0..px1)
        .map(|px| {
            if px as f64 >= x0 && (px + 1) as f64 <= x1 {
                FULL_X
            } else {
                x_mask(x0, x1, px)
            }
        })
        .collect()
}

/// Samples of pixel row `py` with y in [y0, y1) (bit j = sample j).
fn y_mask(y0: f64, y1: f64, py: usize) -> u32 {
    (0..SY).fold(0, |m, j| {
        let y = py as f64 + sample_y(j);
        if y >= y0 && y < y1 {
            m | 1 << j
        } else {
            m
        }
    })
}

/// If `pts` is an axis-aligned rectangle, its (x0, y0, x1, y1).
fn axis_aligned_rect(pts: &[(f64, f64)]) -> Option<(f64, f64, f64, f64)> {
    if pts.len() != 4 {
        return None;
    }
    let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let (x0, x1) = (
        xs.iter().cloned().fold(f64::MAX, f64::min),
        xs.iter().cloned().fold(f64::MIN, f64::max),
    );
    let (y0, y1) = (
        ys.iter().cloned().fold(f64::MAX, f64::min),
        ys.iter().cloned().fold(f64::MIN, f64::max),
    );
    let on_edge = |p: &(f64, f64)| (p.0 == x0 || p.0 == x1) && (p.1 == y0 || p.1 == y1);
    pts.iter().all(on_edge).then_some((x0, y0, x1, y1))
}

/// Covered samples of pixel (px, py) by an axis-aligned rectangle: x in (x0, x1],
/// y in [y0, y1) (the tie rule measured on the C reference).
#[cfg(test)]
fn rect_coverage((x0, y0, x1, y1): (f64, f64, f64, f64), px: usize, py: usize) -> u32 {
    let nx = (0..SX).filter(|&i| {
        let x = px as f64 + sample_x(i);
        x > x0 && x <= x1
    });
    let ny = (0..SY).filter(|&j| {
        let y = py as f64 + sample_y(j);
        y >= y0 && y < y1
    });
    u32::try_from(nx.count() * ny.count()).unwrap_or(0)
}

/// Covered samples of pixel (px, py) by a general polygon (non-zero winding).
#[cfg(test)]
fn poly_coverage(pts: &[(f64, f64)], px: usize, py: usize) -> u32 {
    let mut n = 0u32;
    for j in 0..SY {
        let y = py as f64 + sample_y(j);
        for i in 0..SX {
            let x = px as f64 + sample_x(i);
            if winding(pts, x, y) != 0 {
                n += 1;
            }
        }
    }
    n
}

/// The samples of the sample row at `y`, in the pixels `px.0..px.1`, that lie inside
/// `contours` (non-zero winding over all of them): `found(a, b)` for each run of samples a..b,
/// counted from the left edge of the surface. The same samples as [`winding`] finds one by
/// one. `cuts` is working space.
fn covered(
    contours: &[&[(f64, f64)]],
    y: f64,
    px: (usize, usize),
    cuts: &mut Vec<(usize, i32)>,
    mut found: impl FnMut(usize, usize),
) {
    let (first, end) = (px.0 * SX, px.1 * SX);
    cuts.clear();
    for pts in contours {
        for (k, &(ax, ay)) in pts.iter().enumerate() {
            let (bx, by) = pts[(k + 1) % pts.len()];
            let up = ay <= y;
            if up == (by <= y) {
                continue;
            }
            // the edge counts for every sample left of it; where that ends is worked out,
            // then settled with the comparison of `winding`, so that ties fall the same way
            let left = |s: usize| {
                let x = (s / SX) as f64 + sample_x(s % SX);
                let side = (bx - ax) * (y - ay) - (x - ax) * (by - ay);
                if up {
                    side > 0.0
                } else {
                    side < 0.0
                }
            };
            let x = ax + (bx - ax) * (y - ay) / (by - ay);
            let guess = ((x - sample_x(0)) * SX as f64).clamp(first as f64, end as f64);
            let mut n = (guess as usize).clamp(first, end);
            while n < end && left(n) {
                n += 1;
            }
            while n > first && !left(n - 1) {
                n -= 1;
            }
            if n > first {
                cuts.push((n, if up { 1 } else { -1 }));
            }
        }
    }
    cuts.sort_unstable();
    let mut w: i32 = cuts.iter().map(|c| c.1).sum();
    let mut from = first;
    for &(n, d) in cuts.iter() {
        if w != 0 && n > from {
            found(from, n);
        }
        from = n;
        w -= d;
    }
}

/// How often the contour `pts` goes around (x, y).
#[cfg(test)]
fn winding(pts: &[(f64, f64)], x: f64, y: f64) -> i32 {
    let mut w = 0;
    for k in 0..pts.len() {
        let (ax, ay) = pts[k];
        let (bx, by) = pts[(k + 1) % pts.len()];
        if ay <= y {
            if by > y && (bx - ax) * (y - ay) - (x - ax) * (by - ay) > 0.0 {
                w += 1;
            }
        } else if by <= y && (bx - ax) * (y - ay) - (x - ax) * (by - ay) < 0.0 {
            w -= 1;
        }
    }
    w
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &d in data {
        a = (a + u32::from(d)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &d in data {
        c ^= u32::from(d);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_exact_coverage_and_max() {
        let bg = [200, 200, 200];
        let green = Paint {
            rgb: [11, 221, 11],
            alpha: 255,
        };
        // a vertical edge on a half pixel: exactly half covered (C reference: 105)
        let mut s = Surface::new(8, 4, bg);
        s.fill_boxes_exact(&[(0.0, 0.0, 2.5, 4.0)], green, &|_, _| true);
        assert_eq!(s.get(1, 1), [11, 221, 11]);
        assert_eq!(s.get(2, 1)[0], 105);
        // two boxes meeting at x = 2.5: still half, not full
        let mut t = Surface::new(8, 4, bg);
        t.fill_boxes_exact(
            &[(0.0, 0.0, 2.5, 4.0), (2.5, 0.0, 6.0, 4.0)],
            green,
            &|_, _| true,
        );
        assert_eq!(t.get(2, 1)[0], 105);
        assert_eq!(t.get(4, 1), [11, 221, 11]);
    }

    #[test]
    fn source_operator_ignores_the_background_under_full_coverage() {
        let yellow = Paint {
            rgb: [255, 255, 0],
            alpha: 184,
        };
        let mut a = Surface::new(2, 1, [200, 200, 200]);
        let mut b = Surface::new(2, 1, [103, 154, 235]);
        a.blend_source(0, 0, yellow, 255);
        b.blend_source(0, 0, yellow, 255);
        assert_eq!(a.get(0, 0), b.get(0, 0));
        assert_eq!(a.get(0, 0), [184, 184, 0]);
    }

    #[test]
    fn fill_path_cuts_holes() {
        // a square with a reversed inner square: the middle stays unpainted
        let mut s = Surface::new(20, 20, [255, 255, 255]);
        let outer = vec![(2.0, 2.0), (18.0, 2.0), (18.0, 18.0), (2.0, 18.0)];
        let inner = vec![(6.0, 6.0), (6.0, 14.0), (14.0, 14.0), (14.0, 6.0)];
        let red = Paint {
            rgb: [255, 0, 0],
            alpha: 255,
        };
        s.fill_path(&[outer.clone(), inner.clone()], red, Op::Over, &|_, _| true);
        let at =
            |s: &Surface, x: usize, y: usize| s.px[(y * 20 + x) * 3..(y * 20 + x) * 3 + 3].to_vec();
        assert_eq!(at(&s, 4, 4), [255, 0, 0], "ring painted");
        assert_eq!(at(&s, 10, 10), [255, 255, 255], "hole left open");
        // fill_union of the same contours fills the hole (each shape on its own)
        let mut u = Surface::new(20, 20, [255, 255, 255]);
        u.fill_union(&[outer, inner], red, &|_, _| true);
        assert_eq!(at(&u, 10, 10), [255, 0, 0]);
    }

    /// Shapes of every kind, small, slanted, crossing themselves, partly outside: the same
    /// pixels as testing each sample on its own.
    #[test]
    fn polygons_cover_the_samples_inside_them() {
        let mut seed = 7u64;
        let mut rnd = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let red = Paint {
            rgb: [255, 0, 0],
            alpha: 130,
        };
        for round in 0..100 {
            let contours: Vec<Vec<(f64, f64)>> = (0..1 + rnd(3))
                .map(|_| {
                    (0..3 + rnd(5))
                        .map(|_| {
                            // whole, half and odd positions, for the ties
                            let step = [1.0, 0.5, 1.0 / 256.0][rnd(3) as usize];
                            let at = |v: u64| (v as f64 / 16.0 / step).round() * step - 8.0;
                            (at(rnd(640)), at(rnd(480)))
                        })
                        .collect()
                })
                .collect();
            let fixed: Vec<_> = contours.iter().map(|c| to_fixed(c)).collect();
            let (mut a, mut b) = (Surface::new(24, 16, [9; 3]), Surface::new(24, 16, [9; 3]));
            a.fill_path(&contours, red, Op::Over, &|_, _| true);
            let (mut c, mut d) = (b.clone(), b.clone());
            c.fill_union(&contours, red, &|_, _| true);
            for py in 0..16 {
                for px in 0..24 {
                    let (mut n, mut m) = (0, 0);
                    for j in 0..SY {
                        for i in 0..SX {
                            let (x, y) = (px as f64 + sample_x(i), py as f64 + sample_y(j));
                            let w: Vec<i32> = fixed.iter().map(|c| winding(c, x, y)).collect();
                            n += u32::from(w.iter().sum::<i32>() != 0);
                            m += u32::from(w.iter().any(|w| *w != 0));
                        }
                    }
                    b.blend(px, py, red, n);
                    d.blend(px, py, red, m);
                }
            }
            assert_eq!(a.px, b.px, "path, round {round}: {contours:?}");
            assert_eq!(c.px, d.px, "union, round {round}: {contours:?}");
        }
    }

    /// Coverage of half-pixel edges, as measured on the C raster reference
    /// (tut11a_full.png: blue wires over the background).
    #[test]
    fn half_pixel_edges_match_pixman() {
        let r = (10.5, 20.5, 15.5, 25.5); // device rect with half-pixel edges
        let full = u32::try_from(SX).unwrap_or(0);
        let fully = u32::try_from(SY).unwrap_or(0);
        assert_eq!(rect_coverage(r, 10, 22), 8 * fully, "left edge 8/17");
        assert_eq!(rect_coverage(r, 15, 22), 9 * fully, "right edge 9/17");
        assert_eq!(rect_coverage(r, 12, 20), 8 * full, "top edge 8/15");
        assert_eq!(rect_coverage(r, 12, 25), 7 * full, "bottom edge 7/15");
        assert_eq!(rect_coverage(r, 12, 22), 255, "inside");
        assert_eq!(rect_coverage(r, 9, 22), 0, "outside");
    }

    #[test]
    fn polygon_and_rect_paths_agree_on_rectangles() {
        // a rectangle given as a rotated vertex order still uses the rect rule; a general
        // polygon covering the same area gives the same interior
        let pts = [(10.5, 20.5), (15.5, 20.5), (15.5, 25.5), (10.5, 25.5)];
        assert_eq!(poly_coverage(&pts, 12, 22), 255);
        assert_eq!(poly_coverage(&pts, 9, 22), 0);
    }

    #[test]
    fn blend_matches_pixman_rounding() {
        // top-edge pixel of a blue wire in the reference: mask 136 over grey 200 -> R 148
        let mut s = Surface::new(1, 1, [200, 200, 200]);
        s.blend(
            0,
            0,
            Paint {
                rgb: [103, 154, 235],
                alpha: 255,
            },
            136,
        );
        let p = s.get(0, 0);
        assert_eq!(p[0], 148);
        assert!(
            (i32::from(p[1]) - 176).abs() <= 1 && (i32::from(p[2]) - 218).abs() <= 1,
            "{p:?}"
        );
    }

    #[test]
    fn union_counts_overlap_once() {
        // two overlapping translucent rects in one batch: the overlap is blended once
        let paint = Paint {
            rgb: [255, 0, 0],
            alpha: 128,
        };
        let r = |x0: f64, x1: f64| vec![(x0, 0.0), (x1, 0.0), (x1, 4.0), (x0, 4.0)];
        let mut a = Surface::new(8, 4, [0, 0, 0]);
        a.fill_union(&[r(0.0, 6.0), r(2.0, 8.0)], paint, &|_, _| true);
        let mut b = Surface::new(8, 4, [0, 0, 0]);
        b.fill_union(&[r(0.0, 8.0)], paint, &|_, _| true);
        assert_eq!(a.px, b.px);
    }

    /// The direct way for one rectangle gives the same pixels as the union of it with itself.
    #[test]
    fn one_rectangle_is_a_union_of_one() {
        for (alpha, x0, x1) in [(255, 1.5, 6.25), (128, 2.0, 7.0), (90, -3.0, 3.1)] {
            let paint = Paint {
                rgb: [255, 60, 0],
                alpha,
            };
            let r = vec![(x0, 0.4), (x1, 0.4), (x1, 3.5), (x0, 3.5)];
            let pattern = |x: usize, y: usize| (x + y) % 3 != 0;
            let mut a = Surface::new(8, 5, [7, 90, 200]);
            let mut b = a.clone();
            a.fill_union(std::slice::from_ref(&r), paint, &pattern);
            b.fill_union(&[r.clone(), r], paint, &pattern);
            assert_eq!(a.px, b.px);
        }
    }

    #[test]
    fn png_header_and_size() {
        let png = Surface::new(3, 2, [1, 2, 3]).to_png();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
    }
}
