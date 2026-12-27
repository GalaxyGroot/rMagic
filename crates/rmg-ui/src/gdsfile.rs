// SPDX-License-Identifier: MIT
//! What a GDS II stream file holds: its library, units and cells, read without loading
//! anything into Magic (File ▸ Read GDS). Files are untrusted: lengths are checked and
//! nothing is kept but names.

use std::collections::HashSet;
use std::io::{BufReader, Read};
use std::path::Path;

/// The contents of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub library: String,
    /// micrometres per database unit
    pub unit: f64,
    /// the cells, in the file's order
    pub cells: Vec<String>,
    /// the cells no other cell uses
    pub tops: Vec<String>,
    /// cells that are used but not in the file
    pub missing: Vec<String>,
}

impl Info {
    /// The cell to open after reading: the one the library is named after (as Magic writes
    /// it), else the last top cell, where most programs put it.
    pub fn top(&self) -> Option<&String> {
        let named = self.tops.iter().find(|t| **t == self.library);
        named.or(self.tops.last()).or(self.cells.last())
    }
}

/// Read `path`, which may be compressed (gzip).
pub fn read(path: &Path) -> Result<Info, String> {
    let open = || std::fs::File::open(path).map_err(|e| e.to_string());
    let mut magic = [0; 2];
    let n = open()?.read(&mut magic).map_err(|e| e.to_string())?;
    let file = BufReader::with_capacity(1 << 20, open()?);
    if n == 2 && magic == [0x1f, 0x8b] {
        scan(BufReader::new(flate2::read::MultiGzDecoder::new(file)))
    } else {
        scan(file)
    }
}

const NOT_GDS: &str = "This is not a GDS file";

fn scan(mut r: impl Read) -> Result<Info, String> {
    const HEADER: u8 = 0x00;
    const LIBNAME: u8 = 0x02;
    const UNITS: u8 = 0x03;
    const ENDLIB: u8 = 0x04;
    const STRNAME: u8 = 0x06;
    const SNAME: u8 = 0x12;
    let mut info = Info::default();
    let mut used: Vec<String> = Vec::new();
    let mut seen_used: HashSet<String> = HashSet::new();
    let mut data = vec![0; 1 << 16];
    let mut first = true;
    loop {
        let mut head = [0; 4];
        if r.read_exact(&mut head).is_err() {
            return Err(if first {
                NOT_GDS
            } else {
                "The file is cut off"
            }
            .into());
        }
        let len = usize::from(u16::from_be_bytes([head[0], head[1]]));
        if len < 4 || (first && (head[2] != HEADER || len != 6)) {
            return Err(if first {
                NOT_GDS
            } else {
                "The file is damaged"
            }
            .into());
        }
        first = false;
        let body = &mut data[..len - 4];
        if r.read_exact(body).is_err() {
            return Err("The file is cut off".into());
        }
        match head[2] {
            LIBNAME => info.library = name(body),
            UNITS if body.len() == 16 => info.unit = real(&body[8..]) * 1e6,
            STRNAME => info.cells.push(name(body)),
            SNAME => {
                let n = name(body);
                if seen_used.insert(n.clone()) {
                    used.push(n);
                }
            }
            ENDLIB => break,
            _ => {}
        }
    }
    let defined: HashSet<&String> = info.cells.iter().collect();
    info.missing = used.into_iter().filter(|u| !defined.contains(u)).collect();
    let top = |c: &&String| !seen_used.contains(*c);
    info.tops = info.cells.iter().filter(top).cloned().collect();
    Ok(info)
}

/// A string record: padded with a zero byte to an even length.
fn name(body: &[u8]) -> String {
    let end = body.iter().position(|b| *b == 0).unwrap_or(body.len());
    String::from_utf8_lossy(&body[..end]).into_owned()
}

/// An 8-byte GDS real: sign, exponent of 16 (excess 64), 56 bits of fraction.
fn real(b: &[u8]) -> f64 {
    let Some((&e, m)) = b.split_first() else {
        return 0.0;
    };
    let m = m.iter().fold(0.0, |v, b| v * 256.0 + f64::from(*b));
    let v = m / 2f64.powi(56) * 16f64.powi(i32::from(e & 0x7f) - 64);
    if e & 0x80 == 0 {
        v
    } else {
        -v
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn record(out: &mut Vec<u8>, kind: u8, data_type: u8, body: &[u8]) {
        let len = u16::try_from(body.len() + 4).expect("short");
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&[kind, data_type]);
        out.extend_from_slice(body);
    }

    /// A library with these cells, each with the cells it uses.
    fn library(cells: &[(&str, &[&str])]) -> Vec<u8> {
        let text = |s: &str| {
            let mut v = s.as_bytes().to_vec();
            v.resize(v.len().next_multiple_of(2), 0);
            v
        };
        let mut f = Vec::new();
        record(&mut f, 0x00, 2, &[2, 88]);
        record(&mut f, 0x01, 2, &[0; 24]);
        record(&mut f, 0x02, 6, &text("LIB"));
        // 0.001 user units, 1e-9 m
        let units = [
            0x3e, 0x41, 0x89, 0x37, 0x4b, 0xc6, 0xa7, 0xf0, 0x39, 0x44, 0xb8, 0x2f, 0xa0, 0x9b,
            0x5a, 0x54,
        ];
        record(&mut f, 0x03, 5, &units);
        for (c, uses) in cells {
            record(&mut f, 0x05, 2, &[0; 24]);
            record(&mut f, 0x06, 6, &text(c));
            for u in *uses {
                record(&mut f, 0x0a, 0, &[]);
                record(&mut f, 0x12, 6, &text(u));
                record(&mut f, 0x11, 0, &[]);
            }
            record(&mut f, 0x07, 0, &[]);
        }
        record(&mut f, 0x04, 0, &[]);
        f
    }

    #[test]
    fn cells_and_tops() {
        let f = library(&[
            ("inv", &[]),
            ("nand", &["via"]),
            ("CHIP", &["inv", "nand", "inv"]),
            ("test", &[]),
        ]);
        let i = scan(&f[..]).expect("scan");
        assert_eq!(i.library, "LIB");
        assert!((i.unit - 0.001).abs() < 1e-12, "{}", i.unit);
        assert_eq!(i.cells, ["inv", "nand", "CHIP", "test"]);
        assert_eq!(i.tops, ["CHIP", "test"]);
        assert_eq!(i.missing, ["via"]);
        assert_eq!(i.top().map(String::as_str), Some("test"));
        // the library's own name wins
        let i = scan(&library(&[("LIB", &[]), ("x", &[])])[..]).expect("scan");
        assert_eq!(i.top().map(String::as_str), Some("LIB"));
    }

    #[test]
    fn damaged_files() {
        let f = library(&[("a", &[])]);
        assert_eq!(scan(&b"magic\ntech scmos\n"[..]), Err(NOT_GDS.into()));
        assert_eq!(scan(&b""[..]), Err(NOT_GDS.into()));
        for n in 7..f.len() - 1 {
            assert!(scan(&f[..n]).is_err(), "cut at {n}");
        }
        let mut z = f.clone();
        z[6..8].copy_from_slice(&[0, 2]); // a record shorter than its header
        assert!(scan(&z[..]).is_err());
    }
}
