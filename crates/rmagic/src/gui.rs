// SPDX-License-Identifier: MIT
//! rmagic-gui: opens rMagic's window without a console window, for a double click in
//! Explorer or a layout file dropped on it. It starts `rmagic` from its own folder with the
//! same arguments, adding `-T scmos` when no technology or start-up file is given.
//! Shipped in the Windows package; macOS has rMagic.app.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

/// `rmagic`'s arguments for the ones given here.
fn arguments(given: Vec<String>) -> Vec<String> {
    let chosen = given
        .iter()
        .any(|a| a == "-T" || a == "-rcfile" || a == "--version" || a == "--help");
    let mut args: Vec<String> = if chosen {
        Vec::new()
    } else {
        vec!["-T".into(), "scmos".into()]
    };
    // Explorer gives `C:\cells\inv.mag`; Magic wants `/`
    args.extend(given.into_iter().map(|a| {
        if cfg!(windows) && Path::new(&a).is_file() {
            a.replace('\\', "/")
        } else {
            a
        }
    }));
    args
}

fn main() -> ExitCode {
    let log = std::env::temp_dir().join("rmagic-gui.log");
    match start(&log) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            show(&log);
            ExitCode::FAILURE
        }
        Err(e) => {
            let _ = std::fs::write(&log, format!("rmagic-gui: can't start rmagic: {e}\n"));
            show(&log);
            ExitCode::FAILURE
        }
    }
}

/// Run `rmagic` until its window closes; what it prints goes to `log`.
fn start(log: &Path) -> std::io::Result<bool> {
    let me = std::env::current_exe()?;
    let folder = me.parent().unwrap_or(Path::new("."));
    let out = std::fs::File::create(log)?;
    let mut rmagic = Command::new(folder.join(format!("rmagic{}", std::env::consts::EXE_SUFFIX)));
    rmagic
        .args(arguments(std::env::args().skip(1).collect()))
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    // a double click starts in the program's own folder: keep new cells out of it
    if std::env::current_dir().is_ok_and(|d| d == folder) {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            rmagic.current_dir(home);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        rmagic.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(rmagic.status()?.success())
}

/// Nobody sees a message printed here, so open the log.
fn show(log: &Path) {
    if cfg!(windows) {
        let _ = Command::new("notepad.exe").arg(log).spawn();
    } else if let Ok(text) = std::fs::read_to_string(log) {
        eprint!("{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::arguments;

    fn args(a: &[&str]) -> Vec<String> {
        arguments(a.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn scmos_unless_a_technology_is_chosen() {
        assert_eq!(args(&[]), ["-T", "scmos"]);
        assert_eq!(args(&["inv"]), ["-T", "scmos", "inv"]);
        assert_eq!(args(&["-T", "sky130A"]), ["-T", "sky130A"]);
        assert_eq!(args(&["-rcfile", "x"]), ["-rcfile", "x"]);
    }
}
