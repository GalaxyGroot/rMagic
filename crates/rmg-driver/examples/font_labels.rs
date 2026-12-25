// SPDX-License-Identifier: MIT
//! Debugging aid: vector-font labels through grFontText (target/font_labels.png).
#![allow(clippy::expect_used, clippy::panic)]
fn main() {
    rmg_driver::install_with_screen(2400, 1600);
    let m = rmg_core::Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result
    };
    let wid: i32 = q("windowcaption off; windowscrollbars off; windowborder off; set o [windownames all]; \
        specialopen 0 0 800 500 layout; foreach w $o {catch {closewindow $w}}; load rmg_fonts -silent; \
        box values 0 0 40 4; paint m1; \
        box values 0 0 0 0; label Hello_Magic FreeSans 6 0 0 0 sw metal1; \
        box values 0 20 0 20; label Serif_123 FreeSerif 5 0 0 0 sw space; \
        box values 50 0 50 0; label Rotated FreeMono 4 90 0 0 sw space; \
        box values 0 -10 0 -10; label tiny FreeSans 0.2 0 0 0 sw space; \
        box values -5 -15 70 35; view; box remove; lindex [windownames layout] 0")
        .trim().parse().expect("wid");
    rmg_driver::reset_counts();
    let _ = q("redraw; update");
    let calls = rmg_driver::hook_counts()
        .into_iter()
        .find(|(k, _)| k == "grFontTextPtr")
        .map(|(_, n)| n);
    println!("grFontText calls: {calls:?}");
    let png = m
        .run(move || rmg_driver::window_png(wid))
        .expect("run")
        .unwrap_or_default();
    std::fs::write(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/font_labels.png"),
        png,
    )
    .expect("write");
}
