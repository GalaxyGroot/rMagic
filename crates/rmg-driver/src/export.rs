// SPDX-License-Identifier: MIT
//! Vector export of a window (P8-2): what the driver drew during one full redraw,
//! recorded as primitives in device pixels (y down), written as SVG, PDF or PostScript.
//!
//! - Fills keep their colour, opacity and stipple (an 8×8 tile in device pixels, read
//!   from the same function the rasterizer uses, so patterns line up as on screen).
//! - Overlapping shapes of one batch count once, as in Cairo: each batch is one path
//!   with the non-zero rule and all its polygons turned the same way.
//! - Bitmap-font text is written as text (Helvetica), vector-font labels as outlines.
//! - PostScript has no transparency: colours are blended over the window background.

/// A recorded fill or text.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// polygons filled as one non-zero path (a union)
    Fill(Vec<Vec<(f64, f64)>>),
    /// contours filled together, non-zero, as given (vector-font outlines: holes kept)
    Path(Vec<Vec<(f64, f64)>>),
    /// text: baseline position, size (pixels), string
    Text(f64, f64, f64, String),
}

/// One primitive with its paint.
#[derive(Clone, Debug, PartialEq)]
pub struct Prim {
    /// what
    pub kind: Kind,
    /// colour
    pub rgb: [u8; 3],
    /// opacity 0..=255
    pub alpha: u8,
    /// stipple: 8 rows of 8 bits (bit x = device column x mod 8), None = solid
    pub tile: Option<[u8; 8]>,
}

/// A window's drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    /// size in pixels
    pub w: usize,
    /// see `w`
    pub h: usize,
    /// background (the window's colour before drawing)
    pub bg: [u8; 3],
    /// in drawing order
    pub prims: Vec<Prim>,
}

impl Recording {
    /// Keep the `w` × `h` pixels from (`x0`, `y0`), both multiples of 8 so that stipples stay
    /// where they were. Shapes outside are clipped by the writers, not removed.
    pub fn crop(&mut self, x0: usize, y0: usize, w: usize, h: usize) {
        let (dx, dy) = (x0 as f64, y0 as f64);
        for p in &mut self.prims {
            match &mut p.kind {
                Kind::Fill(v) | Kind::Path(v) => {
                    for q in v.iter_mut().flatten() {
                        *q = (q.0 - dx, q.1 - dy);
                    }
                }
                Kind::Text(x, y, ..) => {
                    *x -= dx;
                    *y -= dy;
                }
            }
        }
        (self.w, self.h) = (w, h);
    }
}

/// The page of a PDF or PostScript file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sheet {
    /// as large as the drawing
    #[default]
    Fit,
    /// A4 paper
    A4 {
        /// turned on its side
        landscape: bool,
    },
    /// US Letter paper
    Letter {
        /// turned on its side
        landscape: bool,
    },
}

/// A drawing on its page, in points: scaled, then with its lower left corner at `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// width and height of the page
    pub page: (f64, f64),
    /// points per pixel
    pub scale: f64,
    /// lower left corner
    pub at: (f64, f64),
}

impl Sheet {
    /// Around a drawing on paper: half an inch.
    const MARGIN: f64 = 36.0;

    /// Where a drawing of `w` by `h` pixels goes: in the middle of the paper, as large as
    /// fits. Without paper one pixel is one point, or less, so that the page is no larger
    /// than a sheet: programs that put an EPS on paper cut off the rest.
    pub fn place(self, w: f64, h: f64) -> Placed {
        let (w, h) = (w.max(1.0), h.max(1.0));
        let (short, long, landscape) = match self {
            Sheet::Fit => {
                let scale = (595.0 / w).min(792.0 / h).min(1.0);
                return Placed {
                    page: (w * scale, h * scale),
                    scale,
                    at: (0.0, 0.0),
                };
            }
            Sheet::A4 { landscape } => (595.0, 842.0, landscape),
            Sheet::Letter { landscape } => (612.0, 792.0, landscape),
        };
        let (pw, ph) = if landscape {
            (long, short)
        } else {
            (short, long)
        };
        let scale = ((pw - 2.0 * Self::MARGIN) / w).min((ph - 2.0 * Self::MARGIN) / h);
        Placed {
            page: (pw, ph),
            scale,
            at: ((pw - w * scale) / 2.0, (ph - h * scale) / 2.0),
        }
    }
}

/// Signed area (shoelace); positive = counter-clockwise in y-down coordinates.
fn area(p: &[(f64, f64)]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

/// The contours to fill: a union batch turned the same way, outlines as they are.
fn contours(k: &Kind) -> Vec<Vec<(f64, f64)>> {
    match k {
        Kind::Fill(p) => same_way(p),
        Kind::Path(p) => p.iter().filter(|c| c.len() >= 3).cloned().collect(),
        Kind::Text(..) => Vec::new(),
    }
}

/// The polygons of a union batch all turned the same way (so non-zero = union).
fn same_way(polys: &[Vec<(f64, f64)>]) -> Vec<Vec<(f64, f64)>> {
    polys
        .iter()
        .filter(|p| p.len() >= 3)
        .map(|p| {
            let mut q = p.clone();
            if area(&q) < 0.0 {
                q.reverse();
            }
            q
        })
        .collect()
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

fn esc_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// SVG (1.1).
pub fn svg(r: &Recording) -> String {
    let mut defs = String::new();
    let mut body = String::new();
    let mut tiles: Vec<([u8; 8], [u8; 3])> = Vec::new();
    for p in &r.prims {
        let colour = format!("rgb({},{},{})", p.rgb[0], p.rgb[1], p.rgb[2]);
        let op = if p.alpha == 255 {
            String::new()
        } else {
            format!(" fill-opacity=\"{}\"", num(f64::from(p.alpha) / 255.0))
        };
        match &p.kind {
            Kind::Fill(_) | Kind::Path(_) => {
                let fill = match p.tile {
                    None => colour,
                    Some(t) => {
                        let i = match tiles.iter().position(|x| *x == (t, p.rgb)) {
                            Some(i) => i,
                            None => {
                                tiles.push((t, p.rgb));
                                let i = tiles.len() - 1;
                                defs.push_str(&format!(
                                    "<pattern id=\"s{i}\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\">"
                                ));
                                for (y, row) in t.iter().enumerate() {
                                    for x in 0..8 {
                                        if row >> x & 1 == 1 {
                                            defs.push_str(&format!(
                                                "<rect x=\"{x}\" y=\"{y}\" width=\"1\" height=\"1\" fill=\"{colour}\"/>"
                                            ));
                                        }
                                    }
                                }
                                defs.push_str("</pattern>\n");
                                i
                            }
                        };
                        format!("url(#s{i})")
                    }
                };
                let mut d = String::new();
                for poly in contours(&p.kind) {
                    for (k, (x, y)) in poly.iter().enumerate() {
                        d.push_str(if k == 0 { "M" } else { "L" });
                        d.push_str(&format!("{} {}", num(*x), num(*y)));
                    }
                    d.push('Z');
                }
                if !d.is_empty() {
                    body.push_str(&format!("<path d=\"{d}\" fill=\"{fill}\"{op}/>\n"));
                }
            }
            Kind::Text(x, y, size, text) => {
                body.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"{}\" fill=\"{colour}\"{}>{}</text>\n",
                    num(*x),
                    num(*y),
                    num(*size),
                    op.replace("fill-opacity", "opacity"),
                    esc_xml(text)
                ));
            }
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n<!-- rMagic window export -->\n<defs>\n{defs}</defs>\n<rect width=\"{w}\" height=\"{h}\" fill=\"rgb({},{},{})\"/>\n{body}</svg>\n",
        r.bg[0],
        r.bg[1],
        r.bg[2],
        w = r.w,
        h = r.h
    )
}

fn esc_ps(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            c => c.to_string(),
        })
        .collect()
}

fn rgb_f(c: [u8; 3]) -> String {
    format!(
        "{} {} {}",
        num(f64::from(c[0]) / 255.0),
        num(f64::from(c[1]) / 255.0),
        num(f64::from(c[2]) / 255.0)
    )
}

fn path_ops(k: &Kind, m: &str, l: &str, close: &str) -> String {
    let mut s = String::new();
    for poly in contours(k) {
        for (k, (x, y)) in poly.iter().enumerate() {
            s.push_str(&format!(
                "{} {} {}\n",
                num(*x),
                num(*y),
                if k == 0 { m } else { l }
            ));
        }
        s.push_str(close);
        s.push('\n');
    }
    s
}

fn tile_rects(t: [u8; 8], re: &str) -> String {
    let mut s = String::new();
    for (y, row) in t.iter().enumerate() {
        for x in 0..8 {
            if row >> x & 1 == 1 {
                s.push_str(&format!("{x} {y} 1 1 {re}\n"));
            }
        }
    }
    s
}

/// PDF 1.4: one page.
pub fn pdf(r: &Recording, sheet: Sheet) -> Vec<u8> {
    let (w, h) = (r.w as f64, r.h as f64);
    let on = sheet.place(w, h);
    // pixels, y down, to points
    let to_page = format!(
        "{k:.6} 0 0 -{k:.6} {} {}",
        num(on.at.0),
        num(on.at.1 + h * on.scale),
        k = on.scale
    );
    let mut content = format!(
        "{to_page} cm\n0 0 {w} {h} re W n\n{} rg 0 0 {w} {h} re f\n",
        rgb_f(r.bg)
    );
    let mut alphas: Vec<u8> = Vec::new();
    let mut tiles: Vec<[u8; 8]> = Vec::new();
    for p in &r.prims {
        let gs = if p.alpha < 255 {
            let i = alphas
                .iter()
                .position(|a| *a == p.alpha)
                .unwrap_or_else(|| {
                    alphas.push(p.alpha);
                    alphas.len() - 1
                });
            format!("/GA{i} gs\n")
        } else {
            String::new()
        };
        match &p.kind {
            Kind::Fill(_) | Kind::Path(_) => {
                let colour = match p.tile {
                    None => format!("{} rg\n", rgb_f(p.rgb)),
                    Some(t) => {
                        let i = tiles.iter().position(|x| *x == t).unwrap_or_else(|| {
                            tiles.push(t);
                            tiles.len() - 1
                        });
                        format!("/CsP cs {} /P{i} scn\n", rgb_f(p.rgb))
                    }
                };
                content.push_str(&format!(
                    "q\n{gs}{colour}{}f\nQ\n",
                    path_ops(&p.kind, "m", "l", "h")
                ));
            }
            Kind::Text(x, y, size, text) => {
                content.push_str(&format!(
                    "q\n{gs}{} rg\nBT /F1 {} Tf 1 0 0 -1 {} {} Tm ({}) Tj ET\nQ\n",
                    rgb_f(p.rgb),
                    num(*size),
                    num(*x),
                    num(*y),
                    esc_ps(text)
                ));
            }
        }
    }
    // objects: 1 catalog, 2 pages, 3 page, 4 content, 5 font, then patterns
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        String::new(), // page, filled below
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    let mut pat_refs = String::new();
    for (i, t) in tiles.iter().enumerate() {
        let cell = tile_rects(*t, "re f");
        objs.push(format!(
            "<< /Type /Pattern /PatternType 1 /PaintType 2 /TilingType 1 /BBox [0 0 8 8] /XStep 8 /YStep 8 /Matrix [{to_page}] /Resources << >> /Length {} >>\nstream\n{cell}endstream",
            cell.len()
        ));
        pat_refs.push_str(&format!("/P{i} {} 0 R ", objs.len()));
    }
    let gs: String = alphas
        .iter()
        .enumerate()
        .map(|(i, a)| {
            format!(
                "/GA{i} << /Type /ExtGState /ca {} >> ",
                num(f64::from(*a) / 255.0)
            )
        })
        .collect();
    objs[2] = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> /ExtGState << {gs}>> /Pattern << {pat_refs}>> /ColorSpace << /CsP [/Pattern /DeviceRGB] >> >> >>",
        num(on.page.0),
        num(on.page.1)
    );
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// Encapsulated PostScript: a picture for other documents.
pub fn eps(r: &Recording) -> String {
    postscript(r, None)
}

/// PostScript: a page to print.
pub fn ps(r: &Recording, sheet: Sheet) -> String {
    postscript(r, Some(sheet))
}

/// PostScript (Level 2), encapsulated without a sheet. No transparency: colours blended over
/// `bg`.
fn postscript(r: &Recording, sheet: Option<Sheet>) -> String {
    let blend = |c: [u8; 3], a: u8| -> [u8; 3] {
        let a = f64::from(a) / 255.0;
        [0, 1, 2].map(|i| (f64::from(c[i]) * a + f64::from(r.bg[i]) * (1.0 - a)).round() as u8)
    };
    let on = sheet.unwrap_or_default().place(r.w as f64, r.h as f64);
    let (pw, ph) = (on.page.0.ceil(), on.page.1.ceil());
    let (kind, setup) = match sheet {
        None => (" EPSF-3.0", String::new()),
        // the paper to print on; an EPS must not choose one
        Some(_) => ("", format!("<< /PageSize [{pw} {ph}] >> setpagedevice\n")),
    };
    let mut s = format!(
        "%!PS-Adobe-3.0{kind}\n%%BoundingBox: 0 0 {pw} {ph}\n%%Creator: rMagic window export\n%%LanguageLevel: 2\n%%EndComments\n{setup}gsave\n{} {} translate {k:.6} -{k:.6} scale\n0 0 {w} {h} rectclip\n{} setrgbcolor 0 0 {w} {h} rectfill\n",
        num(on.at.0),
        num(on.at.1 + r.h as f64 * on.scale),
        rgb_f(r.bg),
        k = on.scale,
        w = r.w,
        h = r.h
    );
    let mut tiles: Vec<[u8; 8]> = Vec::new();
    for p in &r.prims {
        let c = blend(p.rgb, p.alpha);
        match &p.kind {
            Kind::Fill(_) | Kind::Path(_) => {
                let colour = match p.tile {
                    None => format!("{} setrgbcolor\n", rgb_f(c)),
                    Some(t) => {
                        let i = match tiles.iter().position(|x| *x == t) {
                            Some(i) => i,
                            None => {
                                tiles.push(t);
                                let i = tiles.len() - 1;
                                // defined under the flipped matrix: the tile is in device pixels
                                s.push_str(&format!(
                                    "/P{i} << /PatternType 1 /PaintType 2 /TilingType 1 /BBox [0 0 8 8] /XStep 8 /YStep 8 /PaintProc {{ pop\n{}}} >> matrix makepattern def\n",
                                    tile_rects(t, "rectfill")
                                ));
                                i
                            }
                        };
                        format!(
                            "[/Pattern /DeviceRGB] setcolorspace {} P{i} setcolor\n",
                            rgb_f(c)
                        )
                    }
                };
                s.push_str(&format!(
                    "gsave\n{colour}newpath\n{}fill\ngrestore\n",
                    path_ops(&p.kind, "moveto", "lineto", "closepath")
                ));
            }
            Kind::Text(x, y, size, text) => {
                s.push_str(&format!(
                    "gsave {} setrgbcolor /Helvetica findfont {} scalefont setfont {} {} translate 1 -1 scale 0 0 moveto ({}) show grestore\n",
                    rgb_f(c),
                    num(*size),
                    num(*x),
                    num(*y),
                    esc_ps(text)
                ));
            }
        }
    }
    s.push_str("grestore\nshowpage\n%%EOF\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Recording {
        Recording {
            w: 20,
            h: 10,
            bg: [200, 200, 200],
            prims: vec![
                Prim {
                    kind: Kind::Fill(vec![vec![(1.0, 1.0), (5.0, 1.0), (5.0, 5.0), (1.0, 5.0)]]),
                    rgb: [100, 150, 230],
                    alpha: 255,
                    tile: None,
                },
                Prim {
                    kind: Kind::Fill(vec![vec![(6.0, 1.0), (9.0, 1.0), (9.0, 4.0), (6.0, 4.0)]]),
                    rgb: [220, 20, 20],
                    alpha: 128,
                    tile: Some([0x81, 0, 0, 0, 0, 0, 0, 0x18]),
                },
                Prim {
                    kind: Kind::Text(2.0, 9.0, 6.0, "a<(b)".into()),
                    rgb: [0, 0, 0],
                    alpha: 255,
                    tile: None,
                },
            ],
        }
    }

    #[test]
    fn svg_has_paths_patterns_and_text() {
        let s = svg(&sample());
        assert!(s.starts_with("<?xml") && s.trim_end().ends_with("</svg>"));
        assert!(s.contains("fill=\"rgb(100,150,230)\""));
        assert!(s.contains("<pattern id=\"s0\"") && s.contains("fill=\"url(#s0)\""));
        assert!(s.contains("fill-opacity=\"0.502\""));
        // 4 tile bits on: 0x81 (x 0, 7) row 0, 0x18 (x 3, 4) row 7
        assert_eq!(s.matches("width=\"1\" height=\"1\"").count(), 4);
        assert!(s.contains(">a&lt;(b)</text>"));
    }

    #[test]
    fn pdf_is_well_formed() {
        let p = pdf(&sample(), Sheet::Fit);
        let t = String::from_utf8_lossy(&p);
        assert!(t.starts_with("%PDF-1.4") && t.trim_end().ends_with("%%EOF"));
        assert!(t.contains("/PatternType 1") && t.contains("/GA0 << /Type /ExtGState /ca 0.502"));
        assert!(t.contains("(a<\\(b\\)) Tj"));
        // the xref offsets (bytes) point at "N 0 obj"
        let xref = p
            .windows(6)
            .position(|w| w == b"\nxref\n")
            .map_or(0, |i| i + 1);
        let table = String::from_utf8_lossy(&p[xref..]).into_owned();
        for (n, line) in table.lines().skip(3).take(5).enumerate() {
            let off: usize = line.get(..10).and_then(|v| v.parse().ok()).unwrap_or(0);
            let want = format!("{} 0 obj", n + 1);
            assert!(p[off..].starts_with(want.as_bytes()), "object {}", n + 1);
        }
    }

    #[test]
    fn ps_blends_alpha_over_the_background() {
        let s = eps(&sample());
        assert!(s.starts_with("%!PS-Adobe-3.0 EPSF-3.0") && s.contains("%%BoundingBox: 0 0 20 10"));
        // (220,20,20) at 128/255 over (200,200,200): (210,110,110)
        assert!(s.contains(&rgb_f([210, 110, 110])), "{s}");
        assert!(s.contains("makepattern"));
    }

    #[test]
    fn pages() {
        // small: a pixel is a point; wide: made to fit a sheet
        let p = Sheet::Fit.place(20.0, 10.0);
        assert_eq!((p.page, p.scale), ((20.0, 10.0), 1.0));
        let p = Sheet::Fit.place(1190.0, 100.0);
        assert_eq!((p.page, p.scale), ((595.0, 50.0), 0.5));
        // paper: centred, inside the margins, as large as fits
        for (sheet, page) in [
            (Sheet::A4 { landscape: false }, (595.0, 842.0)),
            (Sheet::A4 { landscape: true }, (842.0, 595.0)),
            (Sheet::Letter { landscape: false }, (612.0, 792.0)),
        ] {
            for (w, h) in [(300.0, 1200.0), (1200.0, 300.0)] {
                let p = sheet.place(w, h);
                assert_eq!(p.page, page);
                let (rx, ry) = (page.0 - w * p.scale, page.1 - h * p.scale);
                assert!((rx.min(ry) - 72.0).abs() < 1e-9, "{sheet:?}");
                assert_eq!(p.at, (rx / 2.0, ry / 2.0));
            }
        }
        let a4 = Sheet::A4 { landscape: true };
        let pdf = String::from_utf8_lossy(&pdf(&sample(), a4)).into_owned();
        assert!(pdf.contains("/MediaBox [0 0 842 595]"));
        let page = ps(&sample(), a4);
        assert!(page.starts_with("%!PS-Adobe-3.0\n%%BoundingBox: 0 0 842 595\n"));
        assert!(page.contains("<< /PageSize [842 595] >> setpagedevice"));
        assert!(!eps(&sample()).contains("setpagedevice"));
    }

    #[test]
    fn crop_moves_the_shapes() {
        let mut r = sample();
        r.crop(8, 0, 12, 10);
        assert_eq!((r.w, r.h), (12, 10));
        assert!(matches!(&r.prims[1].kind, Kind::Fill(p) if p[0][0] == (-2.0, 1.0)));
        assert!(matches!(r.prims[2].kind, Kind::Text(x, y, ..) if (x, y) == (-6.0, 9.0)));
    }

    #[test]
    fn union_turns_polygons_the_same_way() {
        let cw = vec![(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)];
        let ccw = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let u = same_way(&[cw, ccw]);
        assert!(area(&u[0]) > 0.0 && area(&u[1]) > 0.0);
    }
}
