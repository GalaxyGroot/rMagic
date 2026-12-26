// SPDX-License-Identifier: MIT
//! P4-1 acceptance: Magic runs with `-d RMG`, windows open and close through the driver,
//! and redisplay reaches the drawing hooks. One test: Magic starts once per process.

use rmg_core::Magic;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn counts() -> BTreeMap<String, u64> {
    rmg_driver::hook_counts().into_iter().collect()
}

#[test]
fn rmg_driver_registration() {
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    assert!(m.startup.ok(), "{:?}", m.startup);
    assert_eq!(counts().len(), 45, "all 45 hooks are in the driver table");

    // windows open and close through GrCreateWindowPtr / GrDeleteWindowPtr
    let before = counts();
    let r = m.eval("openwindow; windownames all").expect("eval");
    assert!(r.ok(), "{r:?}");
    assert_eq!(r.result.split_whitespace().count(), 2, "{r:?}");
    let r = m
        .eval("closewindow [lindex [windownames all] 0]; windownames all")
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    assert_eq!(r.result.split_whitespace().count(), 1, "{r:?}");
    let after = counts();
    assert!(
        after["GrCreateWindowPtr"] > before["GrCreateWindowPtr"],
        "{after:?}"
    );
    assert!(
        after["GrDeleteWindowPtr"] > before["GrDeleteWindowPtr"],
        "{after:?}"
    );

    // loading and viewing a cell redraws through the drawing hooks
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    rmg_driver::reset_counts();
    let r = m
        .eval(&format!(
            "cd {{{}}}; load tut11a; select top cell; view; update",
            dir.display()
        ))
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    let c = counts();
    for hook in [
        "GrLockPtr",
        "GrUnlockPtr",
        "grFillRectPtr",
        "grSetWMandCPtr",
    ] {
        assert!(c[hook] > 0, "{hook} not called during redisplay: {c:?}");
    }
    let called: Vec<_> = c
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(k, _)| k.as_str())
        .collect();
    eprintln!("hooks called during load+view: {called:?}");

    // ---- P4-3: backing store, damage regions, scrolling ----
    let r = m
        .eval(
            "windowcaption off; windowscrollbars off; windowborder off; \
             set old [windownames all]; specialopen 0 0 400 300 layout; \
             foreach o $old { catch {closewindow $o} }; load tut11a; select top cell; view; \
             select clear; box remove; lindex [windownames layout] 0",
        )
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    let wid: i32 = r.result.trim().parse().expect("window id");
    let c = counts();
    assert!(
        c["GrCreateBackingStorePtr"] > 0 && c["GrPutBackingStorePtr"] > 0,
        "{c:?}"
    );
    let _ = m.run(move || rmg_driver::take_dirty(wid));

    // a small edit redraws a small area, not the whole window
    let r = m
        .eval("box values -30 -240 -26 -236; paint m1; box remove")
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    let dirty = m.run(move || rmg_driver::take_dirty(wid)).expect("run");
    let (x0, y0, x1, y1) = dirty.expect("something was redrawn");
    let area = (x1 - x0 + 1) * (y1 - y0 + 1);
    // Magic redraws the edited area plus what crosses it (here the outline and labels of the
    // tall tut11c instance the paint lands on), not the whole window
    eprintln!("damage after a small paint: {dirty:?}, {area} px of 120000");
    assert!(
        area * 2 < 400 * 300,
        "damage {dirty:?} is close to a full redraw"
    );

    // scrolling through the backing store gives the same pixels as a full redraw (inside
    // the 1-pixel border, whose half-covered pixels depend on drawing history)
    let r = m.eval("scroll e 15; scroll n 10").expect("eval");
    assert!(r.ok(), "{r:?}");
    let incremental = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    let r = m.eval("redraw").expect("eval");
    assert!(r.ok(), "{r:?}");
    let full = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    // Magic rounds a backing-store scroll to a multiple of 8 pixels and corrects the view
    // origin in sub-pixel units (windows/windView.c), so a scrolled image and a fresh redraw
    // can differ by one pixel of offset and at the redrawn strip's seam, in Magic's Cairo
    // driver too. Exact parity of the scroll path is checked against the C reference by the
    // scroll views (reference/views/*_scroll*.tcl). Here: same picture within 1 px.
    let (Some(a), Some(b)) = (incremental, full) else {
        panic!("no pixels")
    };
    let (w, h) = (398usize, 298usize); // interior of the 400x300 window
    fn px(v: &[u8], w: usize, x: usize, y: usize) -> &[u8] {
        &v[(y * w + x) * 3..(y * w + x) * 3 + 3]
    }
    let mut best = 0usize;
    let mut total = 0usize;
    for (dx, dy) in [(0i64, 0i64), (0, 1), (0, -1), (1, 0), (-1, 0)] {
        let mut same = 0;
        total = 0;
        for y in 20..h - 20 {
            for x in 20..w - 20 {
                total += 1;
                let (bx, by) = ((x as i64 + dx) as usize, (y as i64 + dy) as usize);
                if px(&a, w, x, y) == px(&b, w, bx, by) {
                    same += 1;
                }
            }
        }
        best = best.max(same);
    }
    assert!(
        best * 100 >= total * 95,
        "scrolled image vs redraw: {best}/{total} pixels match"
    );
    let c = counts();
    assert!(
        c["GrScrollBackingStorePtr"] > 0 || c["GrGetBackingStorePtr"] > 0,
        "{c:?}"
    );
    eprintln!("P4-3 checks passed (damage {dirty:?})");

    // ---- P5-2: input events through Magic's own macros (what the GUI sends) ----
    let press = |k: i32, x: i32, y: i32| {
        let r = m.run(move || rmg_driver::input(wid, k, x, y)).expect("run");
        assert_eq!(r, rmg_driver::Input::Ran, "key {k:#x}");
    };
    let q = |cmd: &str| m.eval(cmd).expect("eval").result;
    let _ = q("redraw; view");
    // Button1 moves the box's lower-left to the cursor, Button3 its upper-right
    press(0xfee9, 100, 80);
    press(0xfeeb, 260, 220);
    let b1: Vec<i32> = q("box values")
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    assert_eq!(b1.len(), 4, "{b1:?}");
    assert!(
        b1[0] < b1[2] && b1[1] < b1[3],
        "box from button clicks: {b1:?}"
    );
    // key macros: a = select visible, d = delete, u = undo. Counted with a query that does
    // not touch the selection (selection changes are undo events in Magic).
    press(i32::from(b'a'), 150, 150);
    let selected = q("what -list");
    assert!(
        selected.contains("metal1") || selected.contains("poly") || !selected.trim().is_empty(),
        "{selected}"
    );
    let before = q("llength [cellname list childinst tut11a]");
    press(i32::from(b'a'), 150, 150);
    press(i32::from(b'd'), 150, 150);
    let after_delete = q("llength [cellname list childinst tut11a]");
    press(i32::from(b'u'), 150, 150);
    let after_undo = q("llength [cellname list childinst tut11a]");
    assert_ne!(before, after_delete, "delete by key macro changed nothing");
    assert_eq!(before, after_undo, "undo by key macro did not restore");
    // Z / z zoom in and back out
    let v0 = q("view get");
    press(i32::from(b'Z'), 200, 150);
    let v1 = q("view get");
    press(i32::from(b'z'), 200, 150);
    assert_ne!(v0, v1, "Z did not zoom");
    // ':' is an interactive macro: its text goes to the console (P5-5)
    let r = m
        .run(move || rmg_driver::input(wid, i32::from(b':'), 200, 150))
        .expect("run");
    assert_eq!(r, rmg_driver::Input::Interactive(String::new()));
    let r = m.eval("imacro XK_v \"view \"; ").expect("eval");
    assert!(r.ok(), "{r:?}");
    let r = m
        .run(move || rmg_driver::input(wid, i32::from(b'v'), 200, 150))
        .expect("run");
    assert_eq!(r, rmg_driver::Input::Interactive("view ".into()));
    // output printed by key macros reaches the console log
    m.log_output(true);
    let _ = m.take_output();
    let r = m.run(move || rmg_driver::input(wid, 0x7e7e, 200, 150)); // unbound
    assert_eq!(r, Ok(rmg_driver::Input::None));
    let out = m.take_output();
    assert!(
        out.iter()
            .any(|(s, t)| *s == rmg_core::Stream::Err && t.contains("Unknown macro")),
        "{out:?}"
    );
    m.log_output(false);

    // ---- P5-4: palette icons drawn with Magic's display styles ----
    let icon = |n: &'static str, dis: bool| {
        m.run(move || rmg_driver::layer_icon(n, 24, dis))
            .expect("run")
            .unwrap_or_else(|| panic!("no icon for {n}"))
    };
    let m1 = icon("metal1", false);
    let m1_locked = icon("metal1", true);
    let poly = icon("polysilicon", false);
    assert_eq!(m1.len(), 24 * 24 * 3);
    assert_ne!(m1, poly, "different layers, same icon");
    assert_ne!(m1, m1_locked, "locked icon is not pale");
    assert!(m
        .run(|| rmg_driver::layer_icon("nosuchlayer", 24, false))
        .expect("run")
        .is_none());
    // rendering icons leaves the layout window's pixels alone
    let _ = q("redraw; update");
    let w0 = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    let _ = icon("labels", false);
    let w1 = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    assert_eq!(w0, w1, "icon rendering touched the layout window");

    // a resized window gets a new backing store (grTk1.c ConfigureNotify): highlights
    // restored from it after growing the window match a full redraw (they came back black)
    let _ = m.run(move || rmg_driver::reframe(wid, 360, 420));
    let _ = q("view; select top cell; update");
    let sel = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    let _ = q("redraw; update");
    let full = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    assert!(
        sel.is_some() && sel == full,
        "highlight redraw after resize differs from redraw"
    );

    // ---- P5-7: windows are separate native windows sharing Magic's screen space; each
    // keeps its own redraw areas (WindSeparateRedisplay), so a netlist window "over" a
    // layout window does not leave part of it undrawn (it came out black)
    let r = m
        .eval("set rmg_a [windownames all]; specialopen netlist; set rmg_b [windownames all]; lmap w $rmg_b {if {$w in $rmg_a} continue; set w}")
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    let nl: i32 = r.result.trim().parse().expect("netlist window id");
    let _ = m.run(move || rmg_driver::reframe(nl, 300, 400));
    let _ = m.run(move || rmg_driver::reframe(wid, 500, 380));
    let _ = q("view; update");
    let first = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    let _ = q("redraw; update");
    let again = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run");
    assert!(
        first.is_some() && first == again,
        "layout window not fully drawn next to the netlist window"
    );
    let _ = q(&format!("closewindow {nl}"));

    // ---- a window larger than the screen Magic was told about (maximized on a Retina
    // display) is drawn completely: the screen grows with the window (it was black
    // outside the start-up screen size)
    let _ = m.run(move || rmg_driver::reframe(wid, 1400, 1000));
    let _ = q("view; update");
    let px = m
        .run(move || rmg_driver::window_interior(wid))
        .expect("run")
        .expect("pixels");
    let black = px.chunks(3).filter(|c| c == &[0, 0, 0]).count();
    assert!(
        black * 50 < px.len() / 3,
        "{black} undrawn pixels in a window larger than the start-up screen"
    );

    // ---- P5-8: a press in the window runs the cursor form of a command at the press
    // position, exactly as `setpoint x y` + the command (the parity-probed form, reference
    // probes DBW/*/setpoint.tcl). With WIND_X_WINDOWS `setpoint` counts y from the top.
    let (ww, wh) = (400, 300);
    let _ = m.run(move || rmg_driver::reframe(wid, ww, wh));
    let _ = q("view; select clear");
    let state = |q: &dyn Fn(&str) -> String| {
        format!(
            "{} | {} | {}",
            q("box values"),
            q("what -list"),
            q("select area; set rmg_s [what -list]; select clear; set rmg_s")
        )
    };
    // every run starts from the saved cell (undo counting is fragile: box changes are
    // undo events too)
    const RESET: &str = "select clear; flush tut11a; select clear";
    let _ = q(RESET);
    // metal2 under the press point, for paint/erase cursor
    let (px, py) = (180, 140);
    let here: Vec<i64> = q(&format!("setpoint {px} {} {wid}; setpoint", wh - py))
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    assert_eq!(here.len(), 4, "setpoint: {here:?}");
    let (lx, ly) = (here[2], here[3]);
    let m2 = format!(
        "box values {} {} {} {}; paint m2",
        lx - 2,
        ly - 2,
        lx + 2,
        ly + 2
    );
    // an empty area far from the layout receives the paint
    let paint_setup = format!(
        "{m2}; box values {} {} {} {}",
        lx + 400,
        ly + 400,
        lx + 410,
        ly + 410
    );
    let erase_setup = format!(
        "{m2}; box values {} {} {} {}",
        lx - 10,
        ly - 10,
        lx + 10,
        ly + 10
    );
    for (key, cmd, setup) in [
        (
            i32::from(b'c'),
            "copy",
            "box values 0 0 10 10; paint m1; select area",
        ),
        (
            i32::from(b'm'),
            "move",
            "box values 0 0 10 10; paint m1; select area",
        ),
        (
            i32::from(b'M'),
            "stretch",
            "box values 0 0 10 10; paint m1; select area",
        ),
        (0xfeea, "paint cursor", paint_setup.as_str()), // Button2
        (0x1_0000 | 0xfeea, "erase cursor", erase_setup.as_str()), // Shift_Button2
    ] {
        let (x, y) = (px, py);
        let _ = q(setup);
        let r = m
            .run(move || rmg_driver::input(wid, key, x, y))
            .expect("run");
        assert_eq!(r, rmg_driver::Input::Ran, "{cmd}: no macro for {key:#x}");
        let by_press = state(&q);
        let _ = q(RESET);
        let _ = q(setup);
        let _ = q(&format!("setpoint {x} {} {wid}; {cmd}", wh - y));
        let by_setpoint = state(&q);
        let _ = q(RESET);
        assert_eq!(by_press, by_setpoint, "{cmd}: press vs setpoint");
        // and it did something: the state without the press differs (state() clears the
        // selection, so it is taken last, from a fresh setup)
        let _ = q(setup);
        let before = state(&q);
        let _ = q(RESET);
        assert_ne!(before, by_press, "{cmd}: the press changed nothing");
    }

    // ---- P4-5: the window / input hooks, called as Magic calls them
    use rmg_driver::hook_calls as h;
    // GrWindowId: window names are the ids; unknown names give 0 (as Cairo)
    let wid_s = wid.to_string();
    let id = m.run(move || h::window_id(&wid_s)).expect("run");
    assert_eq!(id, wid);
    assert_eq!(m.run(|| h::window_id("9999")).expect("run"), 0);
    assert_eq!(m.run(|| h::window_id("not-a-window")).expect("run"), 0);
    // GrEventPending follows the UI's input-pending flag; delivering input clears it
    rmg_driver::set_input_pending(true);
    assert_eq!(m.run(h::event_pending).expect("run"), 1);
    let _ = m.run(move || rmg_driver::input(wid, i32::from(b','), 10, 10)); // select clear
    assert_eq!(m.run(h::event_pending).expect("run"), 0);
    // GrReadPixel: 0, as Magic's Cairo driver (unimplemented there too)
    assert_eq!(m.run(move || h::read_pixel(wid, 5, 5)).expect("run"), 0);
    // GrGetCursorRootPos: the pointer plus the window's frame origin
    let _ = m.run(move || rmg_driver::set_point(wid, 30, 40));
    let root = m.run(move || h::cursor_root_pos(wid)).expect("run");
    let origin: Vec<i32> = q("windowpositions")
        .split_whitespace()
        .take(2)
        .filter_map(|v| v.parse().ok())
        .collect();
    assert_eq!(
        root,
        Some((30 + origin[0], 40 + origin[1])),
        "root position"
    );
    // GrConfigureWindow / GrOverWindow / GrUnderWindow from the grow, over, underneath commands
    let _ = rmg_driver::take_window_requests();
    let _ = m.run(move || rmg_driver::set_point(wid, 30, 40));
    let _ = q("over");
    let _ = m.run(move || rmg_driver::set_point(wid, 30, 40));
    let _ = q("underneath");
    let reqs = rmg_driver::take_window_requests();
    assert!(
        reqs.contains(&rmg_driver::WindowRequest::Raise(wid)),
        "{reqs:?}"
    );
    assert!(
        reqs.contains(&rmg_driver::WindowRequest::Lower(wid)),
        "{reqs:?}"
    );
    let _ = m.run(move || rmg_driver::set_point(wid, 30, 40));
    let _ = q("grow");
    let reqs = rmg_driver::take_window_requests();
    assert!(
        reqs.iter()
            .any(|r| matches!(r, rmg_driver::WindowRequest::Resize(w, _, _) if *w == wid)),
        "grow did not configure the window: {reqs:?}"
    );
    // the box in the window's pixels (the UI outlines it): where Magic paints the same area
    let frame = || {
        m.run(move || {
            let mut f = rmg_driver::Frame::default();
            rmg_driver::copy_frame(wid, &mut f);
            f
        })
        .expect("run")
    };
    let _ = q("load boxtest; box 0 0 40 30; findbox zoom; box 10 5 20 25; paint metal1; update");
    let f = frame();
    let [x0, y0, x1, y1] = f.tool_box.expect("a box");
    let px = |x: i32, y: i32| {
        let i = (y as usize * f.w + x as usize) * 3;
        f.rgb[i..i + 3].to_vec()
    };
    assert!(x1 - x0 > 20 && y1 - y0 > 20, "{:?}", f.tool_box);
    let (inside, cx, cy) = (px(x0 + 6, y0 + 6), (x0 + x1) / 2, (y0 + y1) / 2);
    for (x, y) in [(x1 - 6, y1 - 6), (cx, y0 + 6), (x0 + 6, cy)] {
        assert_eq!(px(x, y), inside, "in the box at {x} {y}");
    }
    for (x, y) in [(x0 - 6, cy), (x1 + 6, cy), (cx, y0 - 6), (cx, y1 + 6)] {
        assert_ne!(px(x, y), inside, "outside the box at {x} {y}");
    }
    let _ = q("box remove; update");
    assert_eq!(frame().tool_box, None);
    // GrClose (Magic's exit): the driver drops every window's state. Last: nothing draws
    // after this.
    assert!(!m.run(rmg_driver::window_ids).expect("run").is_empty());
    m.run(h::close).expect("run");
    assert!(
        m.run(rmg_driver::window_ids).expect("run").is_empty(),
        "GrClose kept windows"
    );

    // ---- a long scroll keeps no history: the list of text boxes doubled at each step ----
    let r = m.eval("load tut11a; view; update").expect("eval");
    assert!(r.ok(), "{r:?}");
    let before = counts()["GrScrollBackingStorePtr"];
    for i in 0..20 {
        let d = ["left", "right"][i % 2];
        let r = m.eval(&format!("scroll {d} 0.05; update")).expect("eval");
        assert!(r.ok(), "{r:?}");
    }
    assert!(counts()["GrScrollBackingStorePtr"] > before, "it scrolled");
    let boxes = m
        .run(move || rmg_driver::take_text_boxes(wid))
        .expect("run");
    assert!(boxes.is_empty(), "{} text boxes kept", boxes.len());
}
