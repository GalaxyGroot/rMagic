// SPDX-License-Identifier: MIT
//! rMagic's icon, drawn in code (no image asset): a rounded light tile with a small
//! transistor layout in Magic's layer colours — green diffusion, a red polysilicon gate
//! crossing it, blue metal1 taking the two contacts to separate rails. Used for the window / Dock icon;
//! packaging (P9) can render it to .icns/.ico with [`rgba`].

/// The icon as RGBA8 pixels, `size`×`size`, anti-aliased (4×4 supersampling).
pub fn rgba(size: u32) -> Vec<u8> {
    let n = size as usize;
    let mut out = vec![0u8; n * n * 4];
    const SS: usize = 4;
    for py in 0..n {
        for px in 0..n {
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    // sample position in unit coordinates (0..1), y down
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    let c = sample(x, y);
                    let a = c[3] as f32 / 255.0;
                    for k in 0..3 {
                        acc[k] += c[k] as f32 * a;
                    }
                    acc[3] += a;
                }
            }
            let i = (py * n + px) * 4;
            let cov = acc[3] / (SS * SS) as f32;
            for k in 0..3 {
                out[i + k] = if acc[3] > 0.0 {
                    (acc[k] / acc[3]).round() as u8
                } else {
                    0
                };
            }
            out[i + 3] = (cov * 255.0).round() as u8;
        }
    }
    out
}

/// Colour at (x, y) in unit coordinates (y down), RGBA.
fn sample(x: f32, y: f32) -> [u8; 4] {
    // rounded tile with a small margin (macOS-style icon proportions)
    let (m, r) = (0.06, 0.20);
    if !in_round_rect(x, y, m, m, 1.0 - m, 1.0 - m, r) {
        return [0, 0, 0, 0];
    }
    let inside = |x0: f32, y0: f32, x1: f32, y1: f32| x >= x0 && x <= x1 && y >= y0 && y <= y1;
    let metal = [92, 148, 238, 255];
    let poly = [226, 38, 38, 255];
    let diff = [40, 196, 80, 255];
    let contact_edge = [18, 22, 34, 255];
    // contacts: dark square with a cross, as Magic draws them
    for cx in [0.29, 0.71] {
        let (x0, y0, x1, y1) = (cx - 0.085, 0.50 - 0.085, cx + 0.085, 0.50 + 0.085);
        if inside(x0, y0, x1, y1) {
            let (u, v) = ((x - x0) / (x1 - x0), (y - y0) / (y1 - y0));
            let edge = u < 0.12 || u > 0.88 || v < 0.12 || v > 0.88;
            let cross = (u - v).abs() < 0.09 || (u + v - 1.0).abs() < 0.09;
            return if edge || cross { contact_edge } else { metal };
        }
    }
    // metal1: the left contact rises to the top rail, the right one drops to the bottom
    // rail (source and drain on different nets, as in a real transistor)
    if inside(0.16, 0.13, 0.84, 0.23)
        || inside(0.16, 0.77, 0.84, 0.87)
        || inside(0.24, 0.13, 0.34, 0.50)
        || inside(0.66, 0.50, 0.76, 0.87)
    {
        return metal;
    }
    // polysilicon gate crossing the diffusion, between the rails
    if inside(0.455, 0.29, 0.545, 0.71) {
        // the channel (gate over diffusion) a darker red, as a transistor
        return if y > 0.38 && y < 0.62 {
            [170, 24, 24, 255]
        } else {
            poly
        };
    }
    // diffusion band
    if inside(0.16, 0.38, 0.84, 0.62) {
        return diff;
    }
    // a thin rim so the light tile also stands out on light backgrounds
    if !in_round_rect(
        x,
        y,
        m + 0.012,
        m + 0.012,
        1.0 - m - 0.012,
        1.0 - m - 0.012,
        r - 0.012,
    ) {
        return [150, 156, 168, 255];
    }
    // background: light grey like Magic's layout canvas, faint vertical gradient, so the
    // layer colours read clearly
    let g = y * 18.0;
    [(242.0 - g) as u8, (244.0 - g) as u8, (247.0 - g) as u8, 255]
}

fn in_round_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// The icon for windows (egui `IconData`, 256×256), built once.
pub fn data() -> std::sync::Arc<eframe::egui::IconData> {
    static ICON: std::sync::OnceLock<std::sync::Arc<eframe::egui::IconData>> =
        std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        std::sync::Arc::new(eframe::egui::IconData {
            rgba: rgba(256),
            width: 256,
            height: 256,
        })
    })
    .clone()
}

/// Windows: set the main window's icon again a few times after the start. The taskbar asks
/// a new window for its icon only once; when the computer is busy, the answer comes too
/// late and the taskbar keeps a blank icon until it is set again.
#[cfg(windows)]
pub fn settle(ctx: &eframe::egui::Context) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    const AFTER: [u64; 5] = [1, 3, 8, 20, 40]; // seconds
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    static DONE: AtomicUsize = AtomicUsize::new(0);

    let done = DONE.load(Ordering::Relaxed);
    let Some(after) = AFTER.get(done) else {
        return;
    };
    let passed = START.get_or_init(Instant::now).elapsed();
    let after = Duration::from_secs(*after);
    if passed >= after {
        DONE.store(done + 1, Ordering::Relaxed);
        ctx.send_viewport_cmd_to(
            eframe::egui::ViewportId::ROOT,
            eframe::egui::ViewportCommand::Icon(Some(data())),
        );
    } else {
        ctx.request_repaint_after(after - passed);
    }
}

#[cfg(not(windows))]
pub fn settle(_: &eframe::egui::Context) {}

/// The icon as an RGBA PNG of `size`×`size` (for the macOS .app icon set and Windows
/// .ico; stored deflate blocks, no compression dependency).
pub fn png(size: u32) -> Vec<u8> {
    let px = rgba(size);
    let n = size as usize;
    let mut raw = Vec::with_capacity(n * (n * 4 + 1));
    for y in 0..n {
        raw.push(0);
        raw.extend_from_slice(&px[y * n * 4..(y + 1) * n * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        let len = u16::try_from(c.len()).unwrap_or(u16::MAX);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &v in &raw {
        a = (a + u32::from(v)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    for (kind, data) in [
        (&b"IHDR"[..], &ihdr[..]),
        (b"IDAT", &z[..]),
        (b"IEND", &[][..]),
    ] {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Write a macOS icon set (`icon_16x16.png` … `icon_512x512@2x.png`) into `dir`, for
/// `iconutil -c icns`.
pub fn write_iconset(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for base in [16u32, 32, 128, 256, 512] {
        std::fs::write(dir.join(format!("icon_{base}x{base}.png")), png(base))?;
        std::fs::write(
            dir.join(format!("icon_{base}x{base}@2x.png")),
            png(base * 2),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_corners_transparent_and_layers() {
        let n = 64usize;
        let px = rgba(n as u32);
        let at = |x: usize, y: usize| &px[(y * n + x) * 4..(y * n + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "corner transparent");
        assert_eq!(at(n / 2, n / 2)[3], 255, "centre opaque");
        // the diffusion (green) left of the gate, metal (blue) in the top rail
        let g = at((0.20 * n as f32) as usize, n / 2);
        assert!(g[1] > g[0] && g[1] > g[2], "diffusion green: {g:?}");
        let b = at(n / 2, (0.18 * n as f32) as usize);
        assert!(b[2] > b[0] && b[2] > b[1], "metal blue: {b:?}");
        // a preview for people (on white): target/rmagic-icon.png
        let size = 256usize;
        let big = rgba(size as u32);
        let mut s = rmg_driver::surface::Surface::new(size, size, [255, 255, 255]);
        for i in 0..size * size {
            let a = big[i * 4 + 3] as u32;
            for k in 0..3 {
                let v = (big[i * 4 + k] as u32 * a + 255 * (255 - a)) / 255;
                s.px[i * 3 + k] = v as u8;
            }
        }
        let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/rmagic-icon.png");
        let _ = std::fs::write(out, s.to_png());
        // the RGBA PNG starts with the PNG signature and an RGBA IHDR
        let p = png(32);
        assert_eq!(&p[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(p[25], 6, "colour type RGBA");
    }
}
