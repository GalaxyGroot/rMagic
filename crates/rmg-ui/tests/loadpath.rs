// SPDX-License-Identifier: MIT
//! `load <cell>.mag` never reaches Tcl's own `load`, which opens it as a shared library (an
//! error box on Windows), and Windows paths may have backslashes (patches/0019). One test
//! function: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn load_a_layout_by_its_path() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    let dir = std::env::temp_dir().join(format!("rmg-loadpath-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).expect("tmp");
    let from =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    for (c, to) in [
        ("tut2a", "tut2a"),
        ("tut2b", "tut2b"),
        ("tut2c", "sub/tut2c"),
    ] {
        std::fs::copy(from.join(format!("{c}.mag")), dir.join(format!("{to}.mag"))).expect("copy");
    }
    let d = dir.display().to_string().replace('\\', "/");
    ok(&format!("cd {{{d}}}; path cell ."));

    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    assert_eq!(ok("set RMAGIC_OS"), os, "set by the system .magicrc");

    // Tcl's `load` still gets everything else first
    ok("rename tcl_load real_load; set seen {}");
    ok("proc tcl_load {args} {lappend ::seen $args; real_load {*}$args}");
    ok(&format!("load {{{d}/tut2a.mag}}"));
    assert_eq!(ok("set seen"), "", "opened as a library");
    assert_eq!(ok("cellname list window"), "tut2a");
    let drawn = "select top cell; set r [expr {[box values] ne {0 0 1 1}}]; select clear; set r";
    assert_eq!(ok(drawn), "1", "the cell is empty");
    ok("load tut2b");
    assert_eq!(ok("set seen"), "tut2b");

    // a full path with backslashes, a relative one, and a subcell: the name has no folder
    #[cfg(windows)]
    {
        ok("load other");
        ok(&format!("load {{{}\\tut2a.mag}}", dir.display()));
        assert_eq!(ok("cellname list window"), "tut2a");
        ok("load sub\\\\tut2c");
        assert_eq!(ok("cellname list window"), "tut2c");
        assert_eq!(ok(drawn), "1", "the cell is empty");
        ok(&format!(
            "load top; box 0 0 0 0; getcell {{{}\\tut2b}}",
            dir.display()
        ));
        assert_eq!(ok("cellname list children top"), "tut2b");
        assert!(!ok("cellname list allcells").contains('\\'));
    }
    std::fs::remove_dir_all(&dir).ok();
}
