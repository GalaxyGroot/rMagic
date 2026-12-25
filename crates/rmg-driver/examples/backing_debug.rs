// SPDX-License-Identifier: MIT
//! Debugging aid: for each scroll direction, compare the window after an incremental
//! scroll (through the backing store) with a full redraw of the same view
//! (`cargo run -p rmg-driver --example backing_debug`).
fn main() {
    rmg_driver::install();
    let Ok(m) = rmg_core::Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]) else {
        return;
    };
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/magic/doc/tutcells");
    let r = m.eval(&format!(
        "cd {{{}}}; windowcaption off; windowscrollbars off; windowborder off; set old [windownames all]; \
         specialopen 0 0 400 300 layout; foreach o $old {{ catch {{closewindow $o}} }}; load tut11a; \
         select top cell; view; select clear; box remove; lindex [windownames layout] 0",
        dir.display()
    ));
    let wid: i32 = r.map(|r| r.result.trim().parse().unwrap_or(0)).unwrap_or(0);
    for cmd in ["scroll e 15", "scroll w 15", "scroll n 10", "scroll s 10"] {
        let _ = m.eval("view; redraw");
        let _ = m.eval(cmd);
        let inc = m
            .run(move || rmg_driver::window_interior(wid))
            .ok()
            .flatten();
        let _ = m.eval("redraw");
        let full = m
            .run(move || rmg_driver::window_interior(wid))
            .ok()
            .flatten();
        let diff = match (&inc, &full) {
            (Some(a), Some(b)) => a.chunks(3).zip(b.chunks(3)).filter(|(x, y)| x != y).count(),
            _ => usize::MAX,
        };
        println!("{cmd}: {diff} differing pixels");
    }
}
