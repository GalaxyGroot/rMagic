// SPDX-License-Identifier: MIT
//! Schematic to Layout and Show Missing Wires (runtime/magic/scripts), by
//! tests/data/schematic.tcl with a small PDK of its own. One test: Magic starts once per
//! process.

use rmg_core::Magic;

#[test]
fn a_netlist_becomes_a_layout() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../runtime/magic/scripts");
    let test = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/schematic.tcl");
    let tmp = std::env::temp_dir().join(format!("rmg schematic {}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("dir");
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r
    };
    let path = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
    ok(&format!("cd {{{}}}", path(&tmp)));
    ok(&format!("source {{{}/load.tcl}}", path(dir.as_ref())));
    let r = ok(&format!("source {{{}}}", path(test.as_ref())));
    let result = ok("list $fail [expr {$pass > 50}]").result;
    assert_eq!(result, "0 1", "{r:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}
