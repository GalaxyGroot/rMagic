// SPDX-License-Identifier: MIT
//! Escape in the layout: ends a wire, puts back what the pick tool took, and returns to the
//! box tool. One test: Magic starts once per process.

use rmg_core::{Magic, Stream};
use rmg_ui::tkshim;

#[test]
fn escape_cancels_and_returns_to_the_box_tool() {
    let tmp = std::env::temp_dir().join(format!("rmg-esc-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("tmp");
    // no keybindings.tcl of the user's; this is the only test of the process
    std::env::set_var("HOME", &tmp);
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    tkshim::install(&m);
    assert_eq!(rmg_ui::keybind::load_user(&m), None);
    m.log_output(true);
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result.trim().to_string()
    };
    let wid: i32 = q(
        "set old [windownames all]; specialopen 0 0 600 450 layout; \
         foreach o $old {catch {closewindow $o}}; load esc_test; \
         box values 0 0 40 40; paint m1; box values 60 0 80 40; paint poly; \
         box values 0 60 20 80; paint m1; box values -60 -60 140 140; view; \
         findbox zoom; select clear; box values 0 0 1 1; lindex [windownames layout] 0",
    )
    .parse()
    .expect("wid");
    let press = |k: i32, x: i32, y: i32| {
        let r = m.run(move || rmg_driver::input(wid, k, x, y)).expect("run");
        assert_eq!(r, rmg_driver::Input::Ran, "no macro for {k:#x}");
    };
    let esc = || press(27, 300, 220);
    let area = |l: &str| {
        q(&format!(
            "set b [box values]; box values -200 -200 300 300; \
             set r [lsort [select area {l}; what -list]]; set a [select bbox]; \
             select clear; box values {{*}}$b; list $r $a"
        ))
    };
    let idle = |what: &str| {
        assert_eq!(q("tool type"), "box", "{what}");
        assert_eq!(q("set Opts(motion)"), "", "{what}");
        assert_eq!(rmg_driver::cursor(), 0, "{what}: cursor");
        assert!(tkshim::motion_windows(&m).is_empty(), "{what}: <Motion>");
    };
    let (b1, b2) = (0xfee9, 0xfeea);

    // nothing going on: no message, the selection and the box stay
    let _ = q("box values 0 0 40 40; select area m1");
    let before = (q("select bbox"), q("box values"));
    let _ = m.take_output();
    esc();
    let out = m.take_output();
    assert!(
        !out.iter()
            .any(|(s, t)| *s == Stream::Err || t.contains("Unknown macro")),
        "{out:?}"
    );
    assert_eq!((q("select bbox"), q("box values")), before);
    idle("box tool");

    // each tool, idle; the selection stays
    for t in ["wiring", "nettool", "pick"] {
        let _ = q(&format!("tool {t}"));
        assert_eq!(q("tool type"), t);
        esc();
        idle(t);
        assert_eq!(q("select bbox"), before.0, "{t}");
    }

    let shapes = || (area("m1"), area("poly"), q("cellname list modified"));
    let saved = shapes();
    let sel = "box values 0 0 40 40; select area m1; tool pick";

    // a move: the shape leaves the layout and comes back where it was
    let _ = q(sel);
    press(b2, 200, 200);
    tkshim::motion(&m, wid, 260, 230);
    tkshim::motion(&m, wid, 320, 260);
    assert_ne!(q("set Opts(motion)"), "");
    esc();
    idle("move");
    assert_eq!(shapes(), saved, "the picked shape is back");

    // a move after dropping a copy on the way (Button1): the copy goes too
    let _ = q(sel);
    press(b2, 200, 200);
    tkshim::motion(&m, wid, 260, 300);
    press(b1, 260, 300);
    tkshim::motion(&m, wid, 320, 260);
    esc();
    idle("move with a copy");
    assert_eq!(shapes(), saved);

    // the user undid the pick, and an edit before it: Escape undoes no more
    let _ = q("box values 100 100 110 110; paint m2");
    let _ = q("box values 120 100 130 110; paint m2");
    let _ = q(sel);
    press(b2, 200, 200);
    tkshim::motion(&m, wid, 260, 230);
    let mut n = 0;
    while q("::rmg::undo_after $::rmg::pick_mark") == "1" {
        let _ = q("undo");
        n += 1;
        assert!(n < 20);
    }
    let _ = q("undo");
    let m2 = area("m2");
    esc();
    idle("undone by hand");
    assert_eq!(area("m2"), m2);
    assert_eq!(area("m1"), saved.0);

    // a copy: nothing left the layout, and the last edit is not undone
    let _ = q("box values 100 20 110 30; paint m2");
    let m2 = area("m2");
    let _ = q("box values 0 0 40 40; select area m1; tool pick");
    press((1 << 16) | b2, 200, 200);
    tkshim::motion(&m, wid, 320, 260);
    assert_ne!(q("set Opts(motion)"), "");
    esc();
    idle("copy");
    assert_eq!(area("m2"), m2, "the edit before the copy stays");
    assert_eq!(area("m1"), saved.0);

    // a move that was finished is not undone by a later Escape
    let _ = q(sel);
    press(b2, 200, 200);
    tkshim::motion(&m, wid, 320, 260);
    press(b2, 320, 260);
    let moved = area("m1");
    assert_ne!(moved, saved.0, "moved");
    esc();
    idle("after a drop");
    assert_eq!(area("m1"), moved);

    // a wire: the finished leg stays, the one being drawn does not
    let here: Vec<i64> = q(&format!("setpoint 300 230 {wid}; setpoint"))
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let _ = q(&format!(
        "select clear; box values {} {} {} {}; paint m3; tool wiring",
        here[2] - 3,
        here[3] - 3,
        here[2] + 3,
        here[3] + 3
    ));
    let start = area("m3");
    press(b1, 300, 220);
    assert_eq!(tkshim::motion_windows(&m), [wid]);
    tkshim::motion(&m, wid, 300, 330);
    press(b1, 300, 330);
    let leg = area("m3");
    assert_ne!(leg, start, "one leg");
    esc();
    idle("wire");
    assert_eq!(area("m3"), leg);

    // the user's own key wins
    let _ = q("::rmg::kb_set all ^\\[ {set ::mine 1}");
    esc();
    assert_eq!(q("set ::mine"), "1");
    let _ = std::fs::remove_dir_all(&tmp);
}
