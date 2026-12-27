// SPDX-License-Identifier: MIT
//! File ▸ Export draws a layout off screen: the parts, the background, labels, grid and box,
//! and the user's window stays as it is. One test function: Magic starts once per process.

use rmg_core::Magic;
use rmg_driver::export::Kind;
use rmg_driver::{Area, Draw, Drawing};

const PLAIN: Draw = Draw {
    area: Area::Cell,
    white: true,
    labels: false,
    grid: false,
    outline: None,
};

#[test]
fn layouts_are_drawn_off_screen() {
    rmg_driver::install_with_screen(800, 600);
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    let q = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    let wid: i32 = q("lindex [windownames layout] 0")
        .trim()
        .parse()
        .expect("window");
    let _ = m.run(move || rmg_driver::reframe(wid, 400, 300));
    let draw = |d: Draw| {
        m.run(move || rmg_driver::draw_layout(wid, d))
            .expect("run")
            .expect("a layout window")
    };
    let ok = |d: Draw| -> Drawing { draw(d).expect("drawn") };
    let shape = |d: &Drawing| d.rec.w as f64 / d.rec.h as f64;
    let count = |d: &Drawing, c: [u8; 3]| d.rgb.chunks(3).filter(|p| **p == c).count();
    let texts = |d: &Drawing| {
        let is_text = |k: &Kind| matches!(k, Kind::Text(..) | Kind::Path(_));
        d.rec.prims.iter().filter(|p| is_text(&p.kind)).count()
    };

    // nothing drawn yet
    assert!(draw(PLAIN).is_err(), "an empty cell");
    // metal1 20 x 100, poly beside it; the window looks somewhere else
    q("box 0 0 20 100; paint metal1; box 30 0 40 50; paint poly");
    q("box 0 0 20 20; label VDD; box 0 0 20 50; view 200 200 300 300; redraw; update");
    let view = q("view get");

    let cell = ok(PLAIN);
    assert_eq!(cell.rgb.len(), cell.rec.w * cell.rec.h * 3);
    assert!((shape(&cell) - 0.4).abs() < 0.03, "{}", shape(&cell));
    assert!(cell.rec.h >= 1200, "{}", cell.rec.h);
    assert_eq!(cell.rgb[..3], [255; 3], "white");
    assert!(count(&cell, [255; 3]) > 1000 && count(&cell, [0; 3]) == 0);
    // both shapes, right up to the edges of the drawing
    let metal = &cell.rgb[(cell.rec.h / 4 * cell.rec.w + 60) * 3..][..3];
    assert_ne!(metal, [255; 3]);
    assert_eq!(texts(&cell), 0);

    let screen = ok(Draw {
        white: false,
        ..PLAIN
    });
    assert_eq!((screen.rec.w, screen.rec.h), (cell.rec.w, cell.rec.h));
    assert_eq!(count(&screen, [255; 3]), 0);
    assert_eq!(screen.rgb[..3], screen.rec.bg);

    let labels = ok(Draw {
        labels: true,
        ..PLAIN
    });
    assert!(texts(&labels) > 0);
    // Magic's labels are yellow: black on white
    assert!(count(&labels, [0; 3]) > 100);
    let ink = labels.rec.prims.iter().filter(|p| p.rgb == [0; 3]).count();
    assert!(ink > texts(&labels), "the label's box too");

    // the grid doesn't change the size
    q("grid 10");
    let grid = ok(Draw {
        grid: true,
        ..PLAIN
    });
    assert!(grid.grid && !cell.grid);
    assert_eq!((grid.rec.w, grid.rec.h), (cell.rec.w, cell.rec.h));
    assert!(grid.rgb != cell.rgb, "no grid lines");
    q("grid off");

    // the window as it is now, for the comparison below (each redraw of its frame changes
    // half-covered pixels a little)
    let interior = move || rmg_driver::window_interior(wid);
    let before = m.run(interior).expect("run");

    // inside the box: exactly 20 x 50, all metal but for its outline
    let inside = ok(Draw {
        area: Area::Box,
        ..PLAIN
    });
    assert!((shape(&inside) - 0.4).abs() < 0.01, "{}", shape(&inside));
    assert!(count(&inside, [255; 3]) * 20 < inside.rgb.len() / 3);
    let blue = [0, 90, 255];
    let outlined = ok(Draw {
        outline: Some(blue),
        ..PLAIN
    });
    assert!(count(&outlined, blue) > 1000);
    assert_eq!(count(&cell, blue), 0);

    // the window's view, at its size: nothing there
    let seen = ok(Draw {
        area: Area::View,
        ..PLAIN
    });
    assert!(seen.rec.w > 350 && seen.rec.w <= 400, "{}", seen.rec.w);
    assert_eq!(count(&seen, [255; 3]), seen.rgb.len() / 3);

    // the window itself did not change, and draws the same again
    assert_eq!(q("view get"), view);
    assert!(before.is_some());
    assert!(m.run(interior).expect("run") == before, "changed at once");

    // no box in this layout
    q("load other; box 0 0 5 5; paint poly; load tut_none; box 0 0 9 9; load other");
    q("box 0 0 0 0");
    let none = draw(Draw {
        area: Area::Box,
        ..PLAIN
    });
    assert!(none.is_err_and(|e| e.contains("box")));
    // a window that is no layout
    let r = m.run(|| rmg_driver::draw_layout(999, PLAIN)).expect("run");
    assert!(r.is_none());
}
