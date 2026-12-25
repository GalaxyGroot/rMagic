// SPDX-License-Identifier: MIT
//! P2-3 acceptance: eval, error result, output capture, Tcl events, a real Magic command.
//! One test function: Magic can be started only once per process.

use rmg_core::Magic;
use std::path::PathBuf;

#[test]
fn magic_thread() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    assert!(m.startup.ok(), "startup: {:?}", m.startup);

    // eval
    let r = m.eval("expr {1+1}").expect("eval");
    assert_eq!((r.code, r.result.as_str()), (0, "2"));

    // error result
    let r = m.eval("error boom").expect("eval");
    assert_eq!((r.code, r.result.as_str()), (1, "boom"));

    // output capture: Tcl puts and text with braces/quotes
    let r = m
        .eval(r#"puts "a {b} \"c\""; puts stderr oops"#)
        .expect("eval");
    assert_eq!(r.stdout, "a {b} \"c\"\n");
    assert_eq!(r.stderr, "oops\n");

    // Tcl events: after + vwait run on the Magic thread
    let r = m
        .eval("after 10 {set ::x 1}; vwait ::x; set ::x")
        .expect("eval");
    assert_eq!(r.result, "1");

    // a real Magic command: version text comes through TxPrintf -> captured stdout
    let r = m.eval("magic::version").expect("eval");
    assert!(r.ok(), "{r:?}");
    assert!(r.stdout.contains("8.3 revision 717"), "{r:?}");

    // load a corpus cell and run DRC (Magic messages and values both come back)
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    let r = m
        .eval(&format!(
            "cd {{{}}}; load tut11a; select top cell; drc check; drc catchup; drc list count total",
            dir.display()
        ))
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    assert!(r.stdout.contains("Cell tut11a read"), "{r:?}");
    assert_eq!(
        r.result, "20",
        "C Magic finds 20 DRC errors in tut11a: {r:?}"
    );
}
