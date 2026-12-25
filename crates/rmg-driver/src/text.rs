// SPDX-License-Identifier: MIT
//! Interface text (cell names, label names, coordinates) for the driver's
//! `GrTextSize`/`grPutText` hooks, drawn with Magic's own bitmap fonts (`vfont.R.8`,
//! `vfont.B.12` in `$CAD_ROOT/magic/sys`, Berkeley vfont(5) format, as read by Magic's
//! `plot/plotRutils.c`). Magic's Cairo driver uses a system font through Cairo instead;
//! text pixels therefore cannot match the C raster reference and are masked in the
//! comparison (docs/audit/04-graphics-hooks.md), using the boxes recorded here.

use std::path::PathBuf;

/// One glyph: bitmap rows (MSB first), extents relative to the origin, advance.
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    up: i32,
    down: i32,
    left: i32,
    right: i32,
    width: i32,
    bits: Vec<u8>,
}

/// A vfont bitmap font.
#[derive(Clone, Debug, Default)]
pub struct Font {
    glyphs: Vec<Glyph>,
}

fn rd16(b: &[u8], off: usize, be: bool) -> i32 {
    let (x, y) = (
        b.get(off).copied().unwrap_or(0),
        b.get(off + 1).copied().unwrap_or(0),
    );
    i32::from(if be {
        u16::from_be_bytes([x, y])
    } else {
        u16::from_le_bytes([x, y])
    })
}

impl Font {
    /// Parse a vfont(5) file (VAX or Sun byte order). None if it is not one.
    pub fn parse(b: &[u8]) -> Option<Font> {
        if b.len() < 10 + 2560 {
            return None;
        }
        let be = match (rd16(b, 0, false), rd16(b, 0, true)) {
            (0o436, _) => false,
            (_, 0o436) => true,
            _ => return None,
        };
        let size = usize::try_from(rd16(b, 2, be)).ok()?;
        let base = 10 + 2560;
        let bits = b.get(base..base + size)?;
        let mut glyphs = Vec::with_capacity(256);
        for c in 0..256usize {
            let d = 10 + c * 10;
            let addr = usize::try_from(rd16(b, d, be)).ok()?;
            let nbytes = usize::try_from(rd16(b, d + 2, be)).ok()?;
            let sb = |o: usize| i32::from(b[d + o] as i8);
            let w = rd16(b, d + 8, be);
            let width = if w >= 0x8000 { w - 0x10000 } else { w };
            let gbits = if nbytes == 0 {
                Vec::new()
            } else {
                bits.get(addr..addr + nbytes)?.to_vec()
            };
            glyphs.push(Glyph {
                up: sb(4),
                down: sb(5),
                left: sb(6),
                right: sb(7),
                width,
                bits: gbits,
            });
        }
        Some(Font { glyphs })
    }

    fn glyph(&self, c: u8) -> Option<&Glyph> {
        self.glyphs
            .get(usize::from(c))
            .filter(|g| !g.bits.is_empty() || g.width > 0)
    }

    /// Advance of a space or tab: vfont files give them no width; Magic's own vfont code
    /// (plot/plotRutils.c PlotTextSize/PlotRasterText) advances by the width of 't'.
    fn space(&self) -> i32 {
        self.glyphs.get(usize::from(b't')).map_or(0, |g| g.width)
    }

    /// Text extents relative to the start of the baseline: (xbot, ybot, xtop, ytop), y up.
    pub fn extents(&self, text: &[u8]) -> (i32, i32, i32, i32) {
        let (mut w, mut up, mut down) = (0, 0, 0);
        for &c in text {
            if c == b' ' || c == b'\t' {
                w += self.space();
            } else if let Some(g) = self.glyph(c) {
                w += g.width;
                up = up.max(g.up);
                down = down.max(g.down);
            }
        }
        (0, -down, w, up)
    }

    /// Set pixels of `text` with its baseline start at device (x, y) (y down); `set` is
    /// called for every lit pixel.
    pub fn draw(&self, text: &[u8], x: i32, y: i32, set: &mut dyn FnMut(i32, i32)) {
        let mut ox = x;
        for &c in text {
            if c == b' ' || c == b'\t' {
                ox += self.space();
                continue;
            }
            let Some(g) = self.glyph(c) else { continue };
            let bpl = usize::try_from((g.left + g.right + 7) >> 3).unwrap_or(0);
            for i in 0..(g.up + g.down).max(0) {
                let row = usize::try_from(i).unwrap_or(0) * bpl;
                for j in 0..(g.left + g.right).max(0) {
                    let ju = usize::try_from(j).unwrap_or(0);
                    let byte = g.bits.get(row + ju / 8).copied().unwrap_or(0);
                    if byte & (0x80 >> (ju % 8)) != 0 {
                        set(ox - g.left + j, y - g.up + i);
                    }
                }
            }
            ox += g.width;
        }
    }
}

/// The fonts for Magic's text sizes (GR_TEXT_SMALL = 0, MEDIUM, LARGE, XLARGE).
#[derive(Default)]
pub struct Fonts {
    small: Option<Font>,
    large: Option<Font>,
}

impl Fonts {
    /// Load `vfont.R.8` and `vfont.B.12` from `$CAD_ROOT/magic/sys` (missing fonts are
    /// tolerated: text then draws nothing and measures with a fallback).
    pub fn load() -> Fonts {
        let dir = std::env::var_os("CAD_ROOT").map(|c| PathBuf::from(c).join("magic/sys"));
        let get = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read(d.join(name)).ok())
                .and_then(|b| Font::parse(&b))
        };
        Fonts {
            small: get("vfont.R.8"),
            large: get("vfont.B.12"),
        }
    }

    /// The font for text size `size`.
    pub fn for_size(&self, size: i32) -> Option<&Font> {
        // GR_TEXT_SMALL/MEDIUM -> 8 pt, LARGE and up -> 12 pt bold
        if size <= 1 {
            self.small.as_ref().or(self.large.as_ref())
        } else {
            self.large.as_ref().or(self.small.as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_font(name: &str) -> Font {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../runtime/magic/sys")
            .join(name);
        Font::parse(&std::fs::read(p).expect("font file")).expect("vfont")
    }

    #[test]
    fn parses_magic_fonts() {
        for name in ["vfont.R.8", "vfont.B.12", "vfont.I.12"] {
            let f = runtime_font(name);
            let (x0, y0, x1, y1) = f.extents(b"tut11a");
            assert_eq!(x0, 0);
            assert!(x1 > 20 && y1 > 3 && y0 <= 0, "{name}: {x0} {y0} {x1} {y1}");
        }
    }

    #[test]
    fn draws_lit_pixels_inside_extents() {
        let f = runtime_font("vfont.R.8");
        let (_, y0, x1, y1) = f.extents(b"Ab");
        let mut n = 0;
        f.draw(b"Ab", 10, 20, &mut |x, y| {
            n += 1;
            assert!(
                x >= 9 && x <= 10 + x1 + 1 && y >= 20 - y1 && y <= 20 - y0 + 1,
                "{x},{y}"
            );
        });
        assert!(n > 10);
    }

    #[test]
    fn spaces_advance_like_t() {
        let f = runtime_font("vfont.B.12");
        let (_, _, a, _) = f.extents(b"ab");
        let (_, _, b, _) = f.extents(b"a b");
        let (_, _, t, _) = f.extents(b"t");
        assert!(t > 0 && b == a + t, "{a} {b} {t}");
    }
}
