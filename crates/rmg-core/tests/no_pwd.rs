// SPDX-License-Identifier: MIT
//! patches/0015: reading a cell's subcells must not need the environment variable PWD,
//! which is missing when rMagic is started from the desktop. One test function: Magic
//! starts once per process.

use rmg_core::Magic;
use std::path::PathBuf;

#[test]
fn subcells_are_read_without_pwd() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let eval = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/magic/doc/tutcells");
    let dir = dir.display().to_string().replace('\\', "/");
    eval("unset -nocomplain env(PWD)");
    // with a full path the subcells get one too, and tut11d is used by both tut11b and tut11c
    eval(&format!("load {{{dir}/tut11a}}; select top cell; expand"));
    let read = eval("cellname list exists tut11d");
    assert_eq!(read, "tut11d");
}
