// SPDX-License-Identifier: MIT
//! Windows paths in typed commands and arguments. Magic separates folders with `/`, and in
//! Tcl a `\` starts a special character (`\t` is a tab), so `D:\tools\inv` can reach neither
//! as it is. On macOS and Linux, where `\` can be part of a name, nothing is changed.

/// `command` as typed, with the paths in it as Tcl and Magic read them. `os` is the
/// variable `RMAGIC_OS` (`runtime/magic/sys/.magicrc`, or the user's .magicrc), if it is set.
pub fn typed(command: &str, os: Option<&str>) -> String {
    if os.map_or(cfg!(windows), |os| os == "windows") {
        slashes(command)
    } else {
        command.to_string()
    }
}

/// A program argument (a file, a technology, an option) as Magic reads it on this system.
pub fn argument(arg: &str) -> String {
    if cfg!(windows) {
        arg.replace('\\', "/")
    } else {
        arg.to_string()
    }
}

/// Write each path that starts with a drive (`D:\lib\inv`, also `D:\\lib\\inv`) with `/`.
/// In quotes or braces it ends with them, so it can have spaces: `"D:\my cells\inv"`.
fn slashes(command: &str) -> String {
    let c: Vec<char> = command.chars().collect();
    let mut out = String::with_capacity(command.len());
    let mut i = 0;
    while i < c.len() {
        let before = i.checked_sub(1).map(|k| c[k]);
        let starts = before.is_none_or(|b| b.is_whitespace() || "\"{[;+=".contains(b));
        let drive = c[i].is_ascii_alphabetic() && c[i + 1..].starts_with(&[':', '\\']);
        if !(starts && drive) {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let quote = before.filter(|b| "\"{".contains(*b));
        let ends = |x: char| match quote {
            Some('{') => x == '}',
            Some(_) => x == '"',
            None => x.is_whitespace() || "\"}];".contains(x),
        };
        while i < c.len() && !ends(c[i]) {
            if c[i] != '\\' {
                out.push(c[i]);
                i += 1;
            } else if quote.is_none() && c.get(i + 1).is_some_and(|x| x.is_whitespace()) {
                // `\ ` is a space in the name
                out.extend([c[i], c[i + 1]]);
                i += 2;
            } else {
                out.push('/');
                i += if c.get(i + 1) == Some(&'\\') { 2 } else { 1 };
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_get_slashes() {
        for (typed, read) in [
            (
                r"load D:\tools\front\inv.mag",
                "load D:/tools/front/inv.mag",
            ),
            (r"load D:\\tools\\inv.mag", "load D:/tools/inv.mag"),
            (r"load D:/tools/inv", "load D:/tools/inv"),
            (r#"load "D:\my cells\inv""#, r#"load "D:/my cells/inv""#),
            (
                r"load {D:\my cells\inv}; box",
                "load {D:/my cells/inv}; box",
            ),
            (r"load D:\my\ cells\inv", r"load D:/my\ cells/inv"),
            (r"cd d:\lib\", "cd d:/lib/"),
            (r"path search +D:\lib", "path search +D:/lib"),
            (
                r"foreach f [glob C:\a\*.mag] {puts $f\n}",
                r"foreach f [glob C:/a/*.mag] {puts $f\n}",
            ),
            (r"C:\x", "C:/x"),
        ] {
            assert_eq!(slashes(typed), read);
        }
    }

    #[test]
    fn everything_else_stays() {
        for s in [
            r#"puts "a\tb\n""#,
            r"regexp {\d+:\s} $x",
            r"set s abC:\n",
            r"label a\[1\]",
            "box 0 0 1 1",
            "é: \\ü",
            "",
        ] {
            assert_eq!(slashes(s), s);
        }
    }

    #[test]
    fn only_on_windows() {
        let (read, arg) = if cfg!(windows) {
            ("load D:/a", "sub/a")
        } else {
            (r"load D:\a", r"sub\a")
        };
        assert_eq!(typed(r"load D:\a", None), read);
        assert_eq!(argument(r"sub\a"), arg);
        assert_eq!(typed(r"load D:\a", Some("windows")), "load D:/a");
        assert_eq!(typed(r"load D:\a", Some("linux")), r"load D:\a");
    }
}
