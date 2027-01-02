// SPDX-License-Identifier: MIT
//! The log saved beside a GDS file that was written or read (gds.rs): what was asked for, the
//! design rule errors, Magic's messages and the result.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rmg_core::Magic;

use crate::managers::tcl;

/// A log being put together.
pub struct Log(String);

impl Log {
    pub fn new(magic: &Magic, title: &str) -> Log {
        let mut l = Log(format!("{title}\n\n"));
        // Magic renames Tcl's `clock`, for its own `clockwise`
        let now = "orig_clock format [orig_clock seconds] -format {%Y-%m-%d %H:%M:%S %z}";
        l.field("Date", tcl(magic, now).trim());
        l.field("rMagic", env!("CARGO_PKG_VERSION"));
        l
    }

    pub fn field(&mut self, name: &str, value: &str) {
        self.0.push_str(&format!("{name:<14} {value}\n"));
    }

    /// A heading with lines below it; nothing if there are none.
    pub fn section(&mut self, title: &str, text: &str) {
        let text = text.trim_matches(['\n', '\r']);
        if text.trim().is_empty() {
            return;
        }
        self.0.push_str(&format!("\n{title}:\n"));
        for l in text.lines() {
            self.0.push_str(&format!("  {}\n", l.trim_end()));
        }
    }

    /// Write it to `path`, over an older one.
    pub fn save(self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.0).map_err(|e| e.to_string())
    }
}

/// The log's name: that of the GDS file with `ending` added.
pub fn beside(gds: &Path, ending: &str) -> PathBuf {
    let mut p = gds.as_os_str().to_owned();
    p.push(ending);
    PathBuf::from(p)
}

/// The design rule errors of the cell in window `wid`: how many, and how many of each rule.
/// `state`: of the background check. Errors are looked for unless it found none or is off.
pub fn drc(magic: &Magic, wid: i32, (state, known): (&str, u32)) -> (String, String) {
    if state == "off" {
        return ("not checked: DRC is off".into(), String::new());
    }
    let found = if state == "idle" && known == 0 {
        Some(Vec::new())
    } else {
        let all = move || {
            let mut all = Vec::new();
            for piece in 0..rmg_sys::drc::pieces(wid)? {
                all.extend(rmg_sys::drc::errors(wid, piece)?);
            }
            Some(all)
        };
        magic.run(all).ok().flatten()
    };
    let Some(found) = found else {
        return ("not known".into(), String::new());
    };
    let mut rules: BTreeMap<String, BTreeSet<[i32; 4]>> = BTreeMap::new();
    for (why, area) in found {
        let why = why.replace('\n', " ");
        rules.entry(why).or_default().insert(area);
    }
    summary(&rules)
}

fn summary(rules: &BTreeMap<String, BTreeSet<[i32; 4]>>) -> (String, String) {
    let n: usize = rules.values().map(BTreeSet::len).sum();
    let total = match n {
        0 => "no errors".to_string(),
        1 => "1 error".to_string(),
        n => format!("{n} errors"),
    };
    let lines = rules
        .iter()
        .map(|(why, at)| format!("{:>6}  {why}\n", at.len()));
    (total, lines.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_text() {
        assert_eq!(
            beside(Path::new("a/chip.gds.gz"), ".log"),
            Path::new("a/chip.gds.gz.log")
        );
        let mut l = Log(String::new());
        l.field("Top cell", "chip");
        l.section("Messages", "\none  \n   two\n\n");
        l.section("Empty", " \n");
        assert_eq!(l.0, "Top cell       chip\n\nMessages:\n  one\n     two\n");
    }

    #[test]
    fn errors_by_rule() {
        let mut r = BTreeMap::new();
        assert_eq!(summary(&r), ("no errors".into(), String::new()));
        r.insert("wide".into(), BTreeSet::from([[0; 4], [1; 4]]));
        r.insert("apart".into(), BTreeSet::from([[0; 4]]));
        let want = "     1  apart\n     2  wide\n";
        assert_eq!(summary(&r), ("3 errors".into(), want.into()));
    }
}
