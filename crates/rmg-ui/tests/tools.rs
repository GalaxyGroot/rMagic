// SPDX-License-Identifier: MIT
//! P5-8: Magic's Tcl tools (tools.tcl) through rMagic's GUI input path: button presses go
//! through the tool's macros (with %W = the window), pointer motion runs the window's
//! `<Motion>` script (`bind` from tkshim). One test: Magic starts once per process.

use rmg_core::Magic;
use rmg_ui::tkshim;

#[test]
fn wiring_and_pick_tools() {
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    tkshim::install(&m);
    let tut = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/magic/doc/tutcells");
    // work on a copy: the test saves cells
    let src = std::env::temp_dir().join(format!("rmg-tools-{}", std::process::id()));
    std::fs::create_dir_all(&src).expect("tmp");
    for e in std::fs::read_dir(&tut).expect("tutcells").flatten() {
        let _ = std::fs::copy(e.path(), src.join(e.file_name()));
    }
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result
    };
    let r = q(&format!(
        "cd {{{}}}; windowcaption off; windowscrollbars off; windowborder off; \
         set old [windownames all]; specialopen 0 0 600 450 layout; \
         foreach o $old {{catch {{closewindow $o}}}}; load tut11d; select top cell; view; select clear; \
         lindex [windownames layout] 0",
        src.display()
    ));
    let wid: i32 = r.trim().parse().expect("wid");
    let _ = m.run(move || rmg_driver::reframe(wid, 600, 450));
    let _ = q("view");
    let press = |k: i32, x: i32, y: i32| {
        let r = m.run(move || rmg_driver::input(wid, k, x, y)).expect("run");
        assert_eq!(r, rmg_driver::Input::Ran, "no macro for {k:#x}");
    };
    let (b1, b2) = (0xfee9, 0xfeea);

    // ---- wiring tool: Button1 starts a wire (binds <Motion>), motion shows it,
    // Button2 ends it with a leg: new paint
    let _ = q("tool wiring");
    assert_eq!(q("tool type"), "wiring");
    assert_eq!(
        rmg_driver::cursor(),
        19,
        "wiring tool cursor (tools.tcl: cursor 19)"
    );
    // material under the start point (the wire takes its type from it)
    let here: Vec<i64> = q(&format!("setpoint 300 {} {wid}; setpoint", 450 - 220))
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let _ = q(&format!(
        "box values {} {} {} {}; paint m1; select clear",
        here[2] - 3,
        here[3] - 3,
        here[2] + 3,
        here[3] + 3
    ));
    let _ = q("save tut11d_saved"); // a clean "modified" state to compare with
    assert_eq!(
        q("cellname list modified").trim(),
        "",
        "modified before the wire"
    );
    press(b1, 300, 220);
    assert!(
        tkshim::motion_windows(&m).contains(&wid),
        "trackwire pick did not bind <Motion> on window {wid}"
    );
    tkshim::motion(&m, wid, 300, 330);
    press(b2, 300, 330);
    assert!(
        tkshim::motion_windows(&m).is_empty(),
        "trackwire done left the <Motion> binding"
    );
    assert!(
        !q("cellname list modified").trim().is_empty(),
        "the wiring tool painted nothing"
    );

    // ---- netlist tool (tools.tcl): its cursor and button bindings (netlist select / join
    // / terminal) are in place
    let _ = q("tool nettool");
    assert_eq!(q("tool type"), "nettool");
    assert_eq!(rmg_driver::cursor(), 18, "netlist tool cursor");
    for b in [0xfee9, 0xfeea, 0xfeeb] {
        let has = m.run(move || rmg_driver::has_macro(wid, b)).expect("run");
        assert!(has, "nettool binds button {b:#x}");
    }
    let _ = q("tool box");

    // ---- pick tool: Button2 picks the selection up (select pick + <Motion> = select
    // move), motion drags it, Button2 again drops it (copy center 0)
    let _ = q("tool box; select clear; box values 0 0 4 4; paint m1; select area m1");
    let sel0 = q("box values");
    assert_eq!(q("tool pick"), "");
    assert_eq!(q("tool type"), "pick");
    assert_eq!(rmg_driver::cursor(), 22, "pick tool cursor");
    // the wheel: the pick tool binds Button4/Button5 (scroll), so the GUI sends the macro
    let wheel_down = 0xfeed;
    let has = m
        .run(move || rmg_driver::has_macro(wid, wheel_down))
        .expect("run");
    assert!(has, "pick tool binds Button5");
    let _ = q("box values 0 0 4 4; select area m1");
    let cell_before = q("set rmg_u [units]; units internal; select bbox");
    press(b2, 200, 200);
    assert!(
        tkshim::motion_windows(&m).contains(&wid),
        "startselect did not bind <Motion>"
    );
    tkshim::motion(&m, wid, 260, 230);
    tkshim::motion(&m, wid, 320, 260);
    press(b2, 320, 260);
    assert!(
        tkshim::motion_windows(&m).is_empty(),
        "drop left the binding"
    );
    let cell_after = q("select bbox");
    assert_ne!(
        cell_before, cell_after,
        "the selection did not move ({sel0})"
    );
    let _ = q("units {*}$rmg_u; tool box");
    // the box tool has C Magic's X11 default wheel macro (XK_Pointer_Button5 "scroll d .05
    // w", installed by the GUI from proto.magicrc.in's #ifdef XLIB part); tools without
    // one get the GUI's scroll fallback instead of "Unknown macro"
    let has = m
        .run(move || rmg_driver::has_macro(wid, 0xfeed))
        .expect("run");
    assert!(has, "box tool: X11 default Button5 macro");
    let _ = std::fs::remove_dir_all(&src);

    // ---- Layer Manager: visibility (`see`) and editability (`tech lock`) as Magic has them
    let mut lm = rmg_ui::managers::LayerMgr::default();
    let order: Vec<String> = ["errors", "labels", "metal1", "m2contact"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    lm.open(&m, order, wid);
    assert_eq!(lm.state("metal1").map(|s| s.1), Some(Some(true)));
    assert_eq!(
        lm.state("m2contact").map(|s| s.0),
        Some("metal1".to_string()),
        "via on metal1's plane"
    );
    let _ = m.run(move || rmg_driver::set_point(wid, 10, 10));
    q(&rmg_ui::managers::see_command("metal1", false));
    q(&rmg_ui::managers::edit_command("metal1", false));
    q(&rmg_ui::managers::see_command("labels", false));
    lm.refresh(&m, wid);
    assert_eq!(
        lm.state("metal1").map(|s| (s.1, s.2)),
        Some((Some(false), true))
    );
    assert_eq!(lm.state("labels").map(|s| s.1), Some(Some(false)));
    q(rmg_ui::managers::ALL_VISIBLE);
    q(rmg_ui::managers::ALL_EDITABLE);
    lm.refresh(&m, wid);
    assert_eq!(
        lm.state("metal1").map(|s| (s.1, s.2)),
        Some((Some(true), false))
    );
    assert_eq!(lm.state("labels").map(|s| s.1), Some(Some(true)));
    // Sort: Metal only = the layers of the metal planes (each metal with its vias)
    lm.apply_sort(&m, wid, rmg_ui::managers::ListSort::Metal);
    // scmos: each metal followed by the vias on its plane
    let pos = |n: &str| lm.order.iter().position(|x| x == n);
    for n in ["metal1", "m2contact", "metal2", "m3contact", "metal3"] {
        assert!(pos(n).is_some(), "{n} missing: {:?}", lm.order);
    }
    assert!(
        pos("metal1") < pos("m2contact") && pos("m2contact") < pos("metal2"),
        "{:?}",
        lm.order
    );
    assert!(
        pos("metal2") < pos("m3contact") && pos("m3contact") < pos("metal3"),
        "{:?}",
        lm.order
    );
    assert!(
        pos("ndiffusion").is_none() && pos("polycontact").is_none(),
        "{:?}",
        lm.order
    );
    lm.apply_sort(&m, wid, rmg_ui::managers::ListSort::Tech);
    assert_eq!(lm.order[..3], ["errors", "labels", "subcell"]);

    // Sort: used = the layers of the open layout and its subcells, following edits
    q("load rmgchild; box 0 0 20 20; paint polysilicon; label a");
    q("load rmgused");
    lm.apply_sort(&m, wid, rmg_ui::managers::ListSort::Used);
    assert!(lm.order.is_empty(), "{:?}", lm.order);
    q("box 0 0 20 20; paint metal2; box 40 0 60 20; paint m2contact");
    lm.refresh(&m, wid);
    assert_eq!(lm.order, ["metal2", "m2contact"]);
    q("box 100 0 100 0; getcell rmgchild; select clear");
    lm.refresh(&m, wid);
    let mut found = lm.order.clone();
    found.sort();
    assert_eq!(
        found,
        ["labels", "m2contact", "metal2", "polysilicon", "subcell"]
    );
    assert_eq!(lm.state("polysilicon").map(|s| s.1), Some(Some(true)));
    q("box 0 0 20 20; erase metal2");
    lm.refresh(&m, wid);
    assert!(!lm.order.iter().any(|n| n == "metal2"), "{:?}", lm.order);
    lm.apply_sort(&m, wid, rmg_ui::managers::ListSort::Tech);
    assert!(lm.order.iter().any(|n| n == "metal2"));
}
