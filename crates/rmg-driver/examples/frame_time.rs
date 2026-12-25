// SPDX-License-Identifier: MIT
//! Frame-time measurement (P5-1, target item 6: pan/zoom ≤ 16 ms per frame): render a
//! 10×10 array of the corpus cell npn_array (expanded) in a layout window at 1200×800 and
//! 2400×1600 (Retina) and time full redraws, pans (1/10 window, through the backing
//! store) and zooms, each including the copy of the changed pixels for the UI.
//!
//!   cargo run --release -p rmg-driver --example frame_time
// a measurement tool run by hand: stopping on the first failure is what it should do
#![allow(clippy::expect_used, clippy::panic)]
use std::time::Instant;

fn main() {
    rmg_driver::install_with_screen(2400, 1600);
    let m = rmg_core::Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/magic/scmos/examples/bipolar");
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result
    };
    let wid: i32 = q(&format!(
        "cd {{{}}}; windowcaption off; windowscrollbars off; windowborder off; \
         set o [windownames all]; specialopen 0 0 1200 800 layout; \
         foreach w $o {{catch {{closewindow $w}}}}; load rmg_bench -silent; \
         getcell npn_array; select top cell; set b [box values]; \
         array 10 10; select clear; select top cell; expand; view; select clear; box remove; \
         lindex [windownames layout] 0",
        dir.display()
    ))
    .trim()
    .parse()
    .expect("wid");
    let paint = q("set n 0; foreach c [cellname list allcells] {incr n}; set n");
    println!("benchmark: rmg_bench = 10x10 npn_array, expanded ({paint} cells)");
    let mut frame = rmg_driver::Frame::default();
    for (w, h) in [(1200, 800), (2400, 1600)] {
        let _ = m.run(move || rmg_driver::reframe(wid, w, h));
        let _ = q("view; update");
        let mut f2 = std::mem::take(&mut frame);
        f2 = m
            .run(move || {
                rmg_driver::copy_frame(wid, &mut f2);
                f2
            })
            .expect("run");
        frame = f2;
        let mut time = |label: &str, cmd: &str, n: usize| {
            let mut v = Vec::new();
            for _ in 0..n {
                let t = Instant::now();
                q(cmd);
                let mut f2 = std::mem::take(&mut frame);
                f2 = m
                    .run(move || {
                        rmg_driver::copy_frame(wid, &mut f2);
                        f2
                    })
                    .expect("run");
                frame = f2;
                v.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            v.sort_by(|a, b| a.partial_cmp(b).expect("ms"));
            println!(
                "{w}x{h} {label:<22} median {:6.1} ms  max {:6.1} ms  (n={n})",
                v[n / 2],
                v[n - 1]
            );
        };
        if std::env::var_os("RMG_PROFILE").is_some() && w == 2400 {
            time("profile: redraws", "redraw; update", 300);
            return;
        }
        time("full redraw", "redraw; update", 10);
        time("pan 1/10 window", "scroll e .1 w; update", 20);
        time("pan back", "scroll w .1 w; update", 20);
        time("zoom in", "zoom 2; update", 6);
        time("zoom out", "zoom .5; update", 6);
        time("zoom 4x in + view", "zoom 4; update; view; update", 4);
    }
    let _ = q("cellname delete rmg_bench");
}
