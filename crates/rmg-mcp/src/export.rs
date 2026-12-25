// SPDX-License-Identifier: MIT
//! Vector export of a Magic window (P8-2): record the driver's drawing during a full
//! redraw (`rmg_driver::start_recording`), then write SVG, PDF or PostScript
//! (`rmg_driver::export`). Used by File ▸ Export Window… and the MCP `export` tool.

use rmg_core::Handle;

/// An export format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// SVG 1.1
    Svg,
    /// PDF 1.4
    Pdf,
    /// Encapsulated PostScript (Level 2)
    Eps,
}

impl Format {
    /// From a name or a file extension (svg, pdf, eps, ps).
    pub fn parse(s: &str) -> Option<Format> {
        match s.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "svg" => Some(Format::Svg),
            "pdf" => Some(Format::Pdf),
            "eps" | "ps" => Some(Format::Eps),
            _ => None,
        }
    }

    /// From a path's extension.
    pub fn of_path(p: &std::path::Path) -> Option<Format> {
        Format::parse(p.extension()?.to_str()?)
    }
}

/// The drawing of window `wid` in `format`.
pub fn export(magic: &Handle, wid: i32, format: Format) -> Result<Vec<u8>, String> {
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
    let rec = rec.ok_or_else(|| format!("window {wid}: nothing recorded"))?;
    Ok(match format {
        Format::Svg => rmg_driver::export::svg(&rec).into_bytes(),
        Format::Pdf => rmg_driver::export::pdf(&rec),
        Format::Eps => rmg_driver::export::ps(&rec).into_bytes(),
    })
}

/// Export window `wid` to `path` (format from the extension).
pub fn export_to(magic: &Handle, wid: i32, path: &std::path::Path) -> Result<(), String> {
    let f = Format::of_path(path)
        .ok_or_else(|| format!("{}: use .svg, .pdf, .eps or .ps", path.display()))?;
    let data = export(magic, wid, f)?;
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_names_and_paths() {
        assert_eq!(Format::parse("SVG"), Some(Format::Svg));
        assert_eq!(Format::parse(".ps"), Some(Format::Eps));
        assert_eq!(
            Format::of_path(std::path::Path::new("/tmp/a.pdf")),
            Some(Format::Pdf)
        );
        assert_eq!(Format::of_path(std::path::Path::new("/tmp/a.png")), None);
    }
}
