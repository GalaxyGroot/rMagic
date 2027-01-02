// SPDX-License-Identifier: MIT
//! The layout tools in runtime/magic/scripts, by tests/data/layout_tools.tcl, which also
//! runs in standard Magic. One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn layout_tools_work() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../runtime/magic/scripts");
    let test = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/layout_tools.tcl");
    let tmp = std::env::temp_dir().join(format!("rmg-layout-tools-{}", std::process::id()));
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
    // the example in the guide works as it is printed there
    let guide = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide.md");
    let guide = std::fs::read_to_string(guide)
        .expect("guide")
        .replace('\r', "");
    let example = guide
        .split("```tcl\n")
        .find(|b| b.starts_with("# stripes.tcl"));
    let example = example
        .and_then(|b| b.split("```").next())
        .expect("the example");
    ok(&format!("set example {{{example}}}"));
    let r = ok(&format!("source {{{}}}", path(test.as_ref())));
    let result = ok("list $fail [expr {$pass > 150}]").result;
    assert_eq!(result, "0 1", "{r:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}
