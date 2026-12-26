// SPDX-License-Identifier: MIT
//! Background DRC: replies don't wait for the check, requests interrupt it, and it still
//! finishes with the same errors. One test function: Magic starts once per process.

use rmg_core::Magic;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
fn requests_interrupt_the_check_and_it_finishes() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let eval = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    eval(&format!("cd {{{}}}", dir.display()));
    eval("load big; box values 0 0 1 1; getcell tut11a; array 12 12; select top cell; expand");
    // `drc catchup` is the reference: it waits for the whole check
    eval("drc catchup");
    let clean = eval("drc list count total");
    eval("box values 0 0 1500 1500; paint metal1; drc catchup");
    let want = eval("drc list count total");
    assert_ne!(clean, want, "the paint makes errors");
    eval("undo; drc catchup");

    m.background_drc(true);
    let start = Instant::now();
    eval("box values 0 0 1500 1500; paint metal1");
    let replied = start.elapsed();
    // requests of both kinds while it runs: they are answered, and the check goes on
    let (mut slowest, mut early) = (Duration::ZERO, 0);
    let mut got = String::new();
    while start.elapsed() < Duration::from_secs(120) {
        let t = Instant::now();
        assert_eq!(m.run(|| 7).expect("run"), 7);
        got = eval("drc list count total");
        slowest = slowest.max(t.elapsed());
        if got == want {
            break;
        }
        early += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    let total = start.elapsed();
    eprintln!(
        "reply {replied:?}, slowest request {slowest:?}, {early} before the end, all {:?}",
        total
    );
    assert_eq!(got, want, "the interrupted check finds every error");
    assert!(
        replied < total / 2,
        "the first reply came before the end of the check"
    );
    // a handle (MCP) still gets finished results
    let h = m.handle();
    let r = h
        .eval("undo; box values 0 0 1500 1500; paint metal1")
        .expect("eval");
    assert!(r.ok(), "{r:?}");
    assert_eq!(eval("drc list count total"), want);
}
