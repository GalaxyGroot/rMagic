// SPDX-License-Identifier: MIT
//! Tutorial 2: `s` selects a chunk, again the whole region, again the whole net, though the
//! window asks Magic things of its own in between. One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn select_again_grows_the_selection() {
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    rmg_ui::tkshim::install(&m);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/magic/doc/tutcells")
        .display()
        .to_string()
        .replace('\\', "/");
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result
    };
    let wid: i32 = q(&format!(
        "set old [windownames all]; specialopen 0 0 600 450 layout; \
         foreach o $old {{catch {{closewindow $o}}}}; load {{{dir}/tut2b}}; view; \
         lindex [windownames layout] 0"
    ))
    .parse()
    .expect("window");
    // the pixel of a point on the L's upright: Magic's `cursor` tells where a pixel is
    let at = |x: i32, y: i32| -> (f64, f64) {
        m.run(move || rmg_driver::set_point(wid, x, y))
            .expect("run");
        let c = m.ask("cursor").expect("ask").result;
        let v: Vec<f64> = c
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect();
        (v[0], v[1])
    };
    let (x, y) = (0..600)
        .flat_map(|x| (0..450).step_by(5).map(move |y| (x, y)))
        .step_by(7)
        .find(|&(x, y)| at(x, y) == (-16.0, 12.0))
        .expect("the L");
    // `s` pressed `n` times without moving; then the selected layers and their area
    let press = |n: i32| {
        q("select clear");
        for _ in 0..n {
            m.run(move || rmg_driver::input(wid, i32::from(b's'), x, y))
                .expect("run");
            // what the window asks after a key
            for s in ["cellname list window", "::rmg::status", "::rmg::cursortext"] {
                assert!(m.ask(s).expect("ask").ok(), "{s}");
            }
        }
        (q("lsort [lindex [what -list] 0]"), q("select bbox"))
    };
    let of = |l: &str, b: &str| (l.to_string(), b.to_string());
    assert_eq!(press(1), of("metal1", "-18 4 -15 14"), "chunk");
    assert_eq!(press(2), of("metal1", "-18 4 -12 14"), "region");
    let (net, _) = press(3);
    assert!(
        net.contains("polysilicon") && net.contains("metal1"),
        "{net}"
    );
}
