// SPDX-License-Identifier: MIT
//! rmagic: Magic VLSI without X11, Tk or XQuartz.
//!
//! Without feature `tcl` (P1): rmagic runs Magic's own `magicMain`, so
//! `rmagic -dnull -T scmos < script` is C `magic -dnull -T scmos < script`.
//! With feature `tcl` (P2): rmagic starts Magic under Tcl like C Magic's `magicdnull`, so
//! `rmagic -dnull -noconsole -T scmos script.tcl` is the C Tcl build's batch mode.
//! The GUI comes in P5.
#![forbid(unsafe_code)]

mod help;

use std::process::ExitCode;

fn main() -> ExitCode {
    let given: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("-psn_"))
        .collect();
    match help::check(&given) {
        help::Action::Start => {}
        help::Action::Help(text) => {
            print!("{text}");
            return ExitCode::SUCCESS;
        }
        help::Action::Wrong(text) => {
            eprint!("{text}");
            return ExitCode::from(2);
        }
    }
    // a release package's own Tcl script library (no Tcl installed on the machine)
    #[cfg(feature = "tcl")]
    let _ = rmg_core::use_bundled_tcl_library();
    // the window's own option, which Magic does not know
    let mut own = given;
    #[cfg_attr(not(feature = "tcl"), allow(unused_variables))]
    let serve = help::take_serve(&mut own);
    let mut args: Vec<String> = std::env::args().take(1).chain(own).collect();
    // Explorer and Windows shells give `C:\cells\inv.mag`; Magic wants `/`
    #[cfg(feature = "tcl")]
    for a in args.iter_mut().skip(1) {
        *a = rmg_core::paths::argument(a);
    }
    // `rmagic --write-iconset <dir>`: the icon at every size for the macOS .app
    // (scripts/make_app.sh)
    #[cfg(feature = "tcl")]
    if args.get(1).map(String::as_str) == Some("--write-iconset") {
        let Some(dir) = args.get(2) else {
            eprintln!("usage: rmagic --write-iconset <dir>");
            return ExitCode::from(2);
        };
        return match rmg_ui::icon::write_iconset(std::path::Path::new(dir)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("rmagic: {dir}: {e}");
                ExitCode::from(1)
            }
        };
    }
    // started from rMagic.app (Finder / Dock): no arguments, and the working directory is
    // "/". Start in the home folder with the scmos technology, as `rmagic -T scmos` would.
    let in_bundle = std::env::current_exe()
        .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        .unwrap_or(false);
    if in_bundle && args.len() == 1 {
        if let Some(home) = std::env::var_os("HOME") {
            let _ = std::env::set_current_dir(home);
        }
        args.extend(["-T".to_string(), "scmos".to_string()]);
    }
    #[cfg(feature = "tcl")]
    if args.get(1).map(String::as_str) == Some("--render-view") {
        return render_view(&args[2..]);
    }
    // MCP (P8): `mcp [magic args]` serves its own off-screen Magic on stdio;
    // `mcp --attach [server_id]` bridges stdio to a running rMagic's local server
    // (after `--mcp-serve`, `mcp` is a cell)
    #[cfg(feature = "tcl")]
    if serve.is_none() && args.get(1).map(String::as_str) == Some("mcp") {
        if args.get(2).map(String::as_str) != Some("--attach") {
            return mcp_stdio(&args[2..]);
        }
        let dir = rmg_mcp::tcp::info_dir();
        return match rmg_mcp::tcp::attach(
            &dir,
            args.get(3).map(String::as_str),
            std::io::stdin(),
            std::io::stdout(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("rmagic: {e}");
                ExitCode::from(1)
            }
        };
    }
    // GUI unless running in batch mode (-dnull) or asked for the version
    #[cfg(feature = "tcl")]
    if !args
        .iter()
        .skip(1)
        .any(|a| a == "-dnull" || a == "--version")
    {
        return match rmg_ui::run(&args[1..], serve) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("rmagic: {e}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().skip(1).any(|a| a == "--version") {
        println!("rmagic {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // Magic finds its tech files, styles and Tcl scripts through CAD_ROOT (rMagic's
    // runtime/ in development, lib/ next to the binary in packages).
    #[cfg(feature = "tcl")]
    if std::env::var_os("CAD_ROOT").is_none() {
        if let Some(cad) = rmg_core::find_cad_root() {
            std::env::set_var("CAD_ROOT", cad);
        }
    }
    // `-d RMG`: draw through rMagic's driver (P4) instead of Magic's NULL driver
    #[cfg(feature = "tcl")]
    if rmg_driver::selected(&args) {
        rmg_driver::install();
    }
    #[cfg(feature = "tcl")]
    let result = rmg_sys::run_tcl_batch(&args);
    #[cfg(not(feature = "tcl"))]
    let result = rmg_sys::run_main(&args);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rmagic: {e}");
            ExitCode::from(2)
        }
    }
}

/// `rmagic --render-view <view.tcl> <out.png> [W H]`: render a reference view off screen
/// with rMagic's driver (docs/audit/04-graphics-hooks.md). The window setup matches the C
/// raster renderer (docs/plan/P4-driver/scripts/docker/render_views.sh): no caption,
/// scroll bars or border, one layout window with frame (0,0)-(W,H) as Tk configures it
/// (Magic's areas are inclusive: the C reference logs All area (0,0) (800,600)), then the
/// view script.
/// `<VMAGIC>` in the view is replaced by the path of vendor/magic.
#[cfg(feature = "tcl")]
fn render_view(a: &[String]) -> ExitCode {
    let (Some(view), Some(out)) = (a.first(), a.get(1)) else {
        eprintln!("usage: rmagic --render-view <view.tcl> <out.png> [W H]");
        return ExitCode::from(2);
    };
    // absolute: the view script changes the working directory (`cd` to the cell)
    let out = match std::env::current_dir() {
        Ok(d) => d.join(out),
        Err(_) => std::path::PathBuf::from(out),
    };
    let w: i32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(800);
    let h: i32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(600);
    let vmagic = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic");
    let script = match std::fs::read_to_string(view) {
        Ok(s) => s.replace("<VMAGIC>", &vmagic.to_string_lossy()),
        Err(e) => {
            eprintln!("rmagic: {view}: {e}");
            return ExitCode::from(2);
        }
    };
    rmg_driver::install_with_screen(w, h);
    let m = match rmg_core::Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("rmagic: {e}");
            return ExitCode::from(1);
        }
    };
    let _ = m.run(rmg_driver::record_text_boxes);
    let prelude = format!(
        "windowcaption off; windowscrollbars off; windowborder off; \
         set rmg_old [windownames all]; specialopen 0 0 {} {} layout; \
         foreach rmg_o $rmg_old {{ catch {{closewindow $rmg_o}} }}",
        w, h
    );
    for (what, s) in [("prelude", prelude.as_str()), ("view", script.as_str())] {
        match m.eval(s) {
            Ok(r) if r.ok() => eprint!("{}", r.stdout),
            Ok(r) => eprintln!("rmagic: {what}: {} {}", r.result, r.stderr),
            Err(e) => {
                eprintln!("rmagic: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let wid = m
        .eval("lindex [windownames layout] 0")
        .ok()
        .and_then(|r| r.result.trim().parse::<i32>().ok())
        .unwrap_or(0);
    // let Magic finish its normal redisplay (as the C reference's `update`): no forced
    // full redraw, so a scroll shows the copied pixels plus the exposed strips, as C Magic
    let _ = m.eval(if std::env::var_os("RMG_VIEW_REDRAW").is_some() {
        "redraw"
    } else {
        "update"
    });
    match m.run(move || {
        (
            rmg_driver::window_png(wid),
            rmg_driver::take_text_boxes(wid),
        )
    }) {
        Ok((Some(png), boxes)) => match std::fs::write(&out, png) {
            Ok(()) => {
                // text boxes next to the image, for masking in raster comparisons
                let tsv: String = boxes
                    .iter()
                    .map(|(a, b, c, d)| format!("{a}\t{b}\t{c}\t{d}\n"))
                    .collect();
                let _ = std::fs::write(out.with_extension("text.tsv"), tsv);
                // hook call counts of this render (hook coverage audit, P4-5)
                let hooks: String = rmg_driver::hook_counts()
                    .iter()
                    .map(|(n, c)| format!("{n}\t{c}\n"))
                    .collect();
                let _ = std::fs::write(out.with_extension("hooks.tsv"), hooks);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("rmagic: {}: {e}", out.display());
                ExitCode::from(1)
            }
        },
        Ok((None, _)) => {
            eprintln!(
                "rmagic: window {wid} has no pixels (windows: {:?})",
                m.run(rmg_driver::window_ids)
            );
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("rmagic: {e}");
            ExitCode::from(1)
        }
    }
}

/// `rmagic mcp [magic args]`: an MCP server on stdio with its own Magic, drawn off
/// screen by rMagic's driver (so `render` works), technology scmos unless `-T` is given.
/// Everything Magic prints is captured into the replies; stdout carries only MCP messages.
#[cfg(feature = "tcl")]
fn mcp_stdio(extra: &[String]) -> ExitCode {
    rmg_driver::install_with_screen(1000, 800);
    let mut a: Vec<&str> = vec!["-d", "RMG", "-noconsole"];
    if !extra.iter().any(|x| x == "-T") {
        a.extend(["-T", "scmos"]);
    }
    a.extend(extra.iter().map(String::as_str));
    let m = match rmg_core::Magic::start(&a) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("rmagic: {e}");
            return ExitCode::from(1);
        }
    };
    // one layout window, as the GUI starts with
    let _ = m.eval("if {[windownames layout] eq {}} {openwindow}");
    let mut server = rmg_mcp::Server::new(m.handle());
    let stdin = std::io::stdin();
    match rmg_mcp::serve(&mut server, &mut stdin.lock(), &mut std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rmagic: {e}");
            ExitCode::from(1)
        }
    }
}
