// SPDX-License-Identifier: MIT
//! Practice cells open although Magic knows a cell of that name: an empty one gives way, a
//! drawn one stays. Search folders keep their drive on Windows (patches/0016). One test
//! function: Magic starts once per process.

use rmg_core::Magic;
use rmg_ui::help::practice_tcl;

#[test]
fn practice_cells_and_full_paths() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let run = |s: &str| m.eval(s).expect("eval");
    let ok = |s: &str| {
        let r = run(s);
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    let tmp = std::env::temp_dir().join(format!("rmg-practice-{}", std::process::id()));
    let (dir, other) = (tmp.join("practice"), tmp.join("other"));
    for d in [&dir, &other] {
        std::fs::create_dir_all(d).expect("tmp");
    }
    let from =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    for c in ["tut2a", "tut2b", "tut2c"] {
        std::fs::copy(from.join(format!("{c}.mag")), dir.join(format!("{c}.mag"))).expect("copy");
    }
    ok(&format!(
        "cd {{{}}}",
        other.display().to_string().replace('\\', "/")
    ));
    let drawn = "select top cell; set r [expr {[box values] ne {0 0 1 1}}]; select clear; set r";

    // `load tut2a` finds no file and makes an empty cell; the practice cell replaces it
    ok("set cells [path cell]; path cell .; load tut2a; path cell $cells");
    ok(&practice_tcl(&dir, "tut2a"));
    assert_eq!(ok("cellname list window"), "tut2a");
    assert_eq!(ok(drawn), "1", "the practice cell is empty");
    ok(&practice_tcl(&dir, "tut2a")); // again

    // now the folder is in the search path, also from another folder or drive
    ok("load tut2b");
    assert_eq!(ok(drawn), "1", "tut2b was not found: {}", ok("path search"));

    // `load tut11a` finds the installed cells, also without a search path (Magic's own cell
    // path has $CAD_ROOT/magic/tutorial); the user's copies take over from them
    ok("path search .; load tut11a; select top cell; expand; select clear");
    let place = |c: &str| ok(&format!("file normalize [cellname list filepath {c}]"));
    let installed = ok("file normalize [file join $CAD_ROOT magic tutorial]");
    assert_eq!(
        [place("tut11a"), place("tut11d")],
        [&*installed, &*installed]
    );
    for c in ["tut11a", "tut11b", "tut11c", "tut11d"] {
        std::fs::copy(from.join(format!("{c}.mag")), dir.join(format!("{c}.mag"))).expect("copy");
    }
    ok(&practice_tcl(&dir, "tut11a"));
    ok("select top cell; expand; select clear");
    let own = ok(&format!(
        "file normalize {{{}}}",
        dir.display().to_string().replace('\\', "/")
    ));
    assert_eq!([place("tut11a"), place("tut11d")], [&*own, &*own]);

    // a drawing is not thrown away
    ok("cellname delete tut2c; path search .; path cell .; load tut2c; box 0 0 9 9; paint metal1");
    let r = run(&practice_tcl(&dir, "tut2c"));
    assert!(
        !r.ok() && r.result.contains("another cell named tut2c"),
        "{r:?}"
    );
    assert_eq!(ok("lindex [cellname list exists tut2c] 0"), "tut2c");
    ok("load tut2c; select top cell");
    assert_eq!(ok("box values"), "0 0 9 9");

    // two files with one name are two cells: the second is refused, not mistaken
    std::fs::copy(dir.join("tut2b.mag"), other.join("tut2a.mag")).expect("copy");
    let r = run(&practice_tcl(&other, "tut2a"));
    assert!(!r.ok(), "{r:?}");

    // `cd` keeps a cell's place
    let at = ok("load tut2a; file normalize [cellname list filepath tut2a]");
    ok("cd ..");
    assert_eq!(ok("file normalize [cellname list filepath tut2a]"), at);
    ok("cd /");
    let _ = std::fs::remove_dir_all(&tmp);
}
