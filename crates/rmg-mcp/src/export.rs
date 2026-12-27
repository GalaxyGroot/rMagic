// SPDX-License-Identifier: MIT
//! Vector export of a Magic window (P8-2): record the driver's drawing during a full
//! redraw (`rmg_driver::start_recording`), then write SVG, PDF or PostScript
//! (`rmg_driver::export`). Used by File ▸ Export Window… and the MCP `export` tool.

use rmg_core::Handle;
use rmg_driver::export::{Recording, Sheet};
use rmg_driver::{Draw, Drawing};

/// An export format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// SVG 1.1
    Svg,
    /// PDF 1.4
    Pdf,
    /// Encapsulated PostScript (Level 2): a picture
    Eps,
    /// PostScript (Level 2): a page
    Ps,
}

impl Format {
    /// From a name or a file extension (svg, pdf, eps, ps).
    pub fn parse(s: &str) -> Option<Format> {
        match s.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "svg" => Some(Format::Svg),
            "pdf" => Some(Format::Pdf),
            "eps" => Some(Format::Eps),
            "ps" => Some(Format::Ps),
            _ => None,
        }
    }

    /// From a path's extension.
    pub fn of_path(p: &std::path::Path) -> Option<Format> {
        Format::parse(p.extension()?.to_str()?)
    }
}

/// The drawing of window `wid` in `format`, as on screen.
pub fn export(magic: &Handle, wid: i32, format: Format) -> Result<Vec<u8>, String> {
    let rec = record(magic, wid)?;
    Ok(encode(&rec, format, Sheet::Fit))
}

/// Window `wid` as it is drawn on screen (any kind of window).
pub fn record(magic: &Handle, wid: i32) -> Result<Recording, String> {
    let started = magic
        .run(move || rmg_driver::start_recording(wid))
        .map_err(|e| e.to_string())?;
    if !started {
        return Err(format!("no window {wid}"));
    }
    // a full redraw of every window: the recorded one draws everything (no backing store)
    let r = magic.eval("redraw").map_err(|e| e.to_string());
    let rec = magic
        .run(move || rmg_driver::take_recording(wid))
        .map_err(|e| e.to_string())?;
    r?;
    rec.ok_or_else(|| format!("window {wid}: nothing recorded"))
}

/// Window `wid` drawn for File ▸ Export: a layout off screen as `d` says, another window
/// (netlist, colours, 3D) as it is on screen.
pub fn draw(magic: &Handle, wid: i32, d: Draw) -> Result<Drawing, String> {
    let layout = magic
        .run(move || rmg_driver::draw_layout(wid, d))
        .map_err(|e| e.to_string())?;
    if let Some(r) = layout {
        return r.map_err(String::from);
    }
    let rec = record(magic, wid)?;
    let rgb = magic
        .run(move || rmg_driver::window_pixels(wid))
        .map_err(|e| e.to_string())?
        .filter(|p| p.len() == rec.w * rec.h * 3)
        .ok_or_else(|| format!("window {wid} has no pixels"))?;
    Ok(Drawing {
        rec,
        rgb,
        grid: true,
    })
}

/// A drawing as a file of `format`; `sheet` is for PDF and PS.
pub fn encode(rec: &Recording, format: Format, sheet: Sheet) -> Vec<u8> {
    use rmg_driver::export as write;
    match format {
        Format::Svg => write::svg(rec).into_bytes(),
        Format::Pdf => write::pdf(rec, sheet),
        Format::Eps => write::eps(rec).into_bytes(),
        Format::Ps => write::ps(rec, sheet).into_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_names_and_paths() {
        assert_eq!(Format::parse("SVG"), Some(Format::Svg));
        assert_eq!(Format::parse(".ps"), Some(Format::Ps));
        assert_eq!(
            Format::of_path(std::path::Path::new("/tmp/a.pdf")),
            Some(Format::Pdf)
        );
        assert_eq!(Format::of_path(std::path::Path::new("/tmp/a.png")), None);
    }
}
