// SPDX-License-Identifier: MIT
//! The start-up logo in plain characters: a chip with a transistor in the colours of
//! rMagic's icon, and the name. The console shows it below the start-up messages; `rmagic`
//! prints it in the terminal it was started from.

use std::io::{IsTerminal, Write};

/// The chip and the name, line by line.
const LINES: [(&str, &str); 6] = [
    (r"   | | | |   ", r"      __  __             _"),
    (r" +---------+ ", r" _ __|  \/  | __ _  __ _(_) ___"),
    (r"-|o        |-", r"| '__| |\/| |/ _` |/ _` | |/ __|"),
    (r"-|:[X]#[X]:|-", r"| |  | |  | | (_| | (_| | | (__"),
    (r" +---------+ ", r"|_|  |_|  |_|\__,_|\__, |_|\___|"),
    (r"   | | | |   ", r"                   |___/"),
];

/// What a part of the logo shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// the chip's outline and the name
    Text,
    /// contacts
    Metal,
    /// the gate
    Poly,
    /// diffusion
    Diffusion,
}

fn ink(c: char) -> Ink {
    match c {
        '[' | 'X' | ']' => Ink::Metal,
        '#' => Ink::Poly,
        ':' => Ink::Diffusion,
        _ => Ink::Text,
    }
}

/// The logo's lines, each in parts of one ink.
pub fn lines() -> Vec<Vec<(Ink, String)>> {
    LINES
        .iter()
        .map(|(chip, name)| {
            let mut parts: Vec<(Ink, String)> = Vec::new();
            for (i, c) in chip.chars().map(|c| (ink(c), c)) {
                match parts.last_mut() {
                    Some((last, t)) if *last == i => t.push(c),
                    _ => parts.push((i, c.to_string())),
                }
            }
            parts.push((Ink::Text, format!("   {name}")));
            parts
        })
        .collect()
}

/// The logo and `version` for a terminal.
fn terminal(version: &str, colour: bool) -> String {
    let mut out = String::new();
    for line in lines() {
        for (ink, text) in line {
            let code = match ink {
                Ink::Metal => "94",
                Ink::Poly => "31",
                Ink::Diffusion => "32",
                Ink::Text => "",
            };
            if colour && !code.is_empty() {
                out.push_str(&format!("\x1b[{code}m{text}\x1b[0m"));
            } else {
                out.push_str(&text);
            }
        }
        out.push('\n');
    }
    out.push_str(&format!("\n{version}\n"));
    out
}

/// Whether the terminal shows colours; `var` reads the environment. An old Windows console
/// would print the colour codes as text, so there only terminals known to have colours do.
fn colours(windows: bool, var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
    if set("NO_COLOR") || var("TERM").is_some_and(|t| t == "dumb") {
        return false;
    }
    !windows || ["WT_SESSION", "TERM", "TERM_PROGRAM"].into_iter().any(set)
}

/// Print the logo if rMagic was started from a terminal (not into a file or a pipe).
pub fn print(version: &str) {
    let mut out = std::io::stdout();
    if out.is_terminal() {
        let colour = colours(cfg!(windows), |n| std::env::var(n).ok());
        // (a terminal closed meanwhile is no reason to stop)
        let _ = out.write_all(terminal(version, colour).as_bytes());
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_is_even_and_plain_text() {
        for (chip, name) in LINES {
            assert_eq!(chip.len(), LINES[0].0.len(), "{chip}");
            assert!(chip.is_ascii() && name.is_ascii());
        }
        let plain = terminal("rMagic 1", false);
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("-|:[X]#[X]:|-   | |"));
        assert!(plain.ends_with("\n\nrMagic 1\n"));
        assert!(terminal("", true).contains("\x1b[31m#\x1b[0m"));
    }

    #[test]
    fn colours_only_where_the_terminal_has_them() {
        let with = |windows, vars: &[(&str, &str)]| {
            colours(windows, |n| {
                vars.iter()
                    .find(|(k, _)| *k == n)
                    .map(|(_, v)| v.to_string())
            })
        };
        assert!(with(false, &[("TERM", "xterm-256color")]));
        assert!(!with(false, &[("TERM", "dumb")]));
        assert!(!with(false, &[("NO_COLOR", "1")]));
        assert!(!with(true, &[]));
        assert!(with(true, &[("WT_SESSION", "x")]));
        assert!(!with(true, &[("WT_SESSION", "x"), ("NO_COLOR", "1")]));
    }
}
