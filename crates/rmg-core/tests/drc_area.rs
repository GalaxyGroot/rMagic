// SPDX-License-Identifier: MIT
//! Area and width rules, which follow touching tiles (patches/0021): marks that other
//! commands leave in the tiles do not change the errors.
//! One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn area_and_width_rules_follow_touching_tiles() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../runtime/magic/sys");
    let tech = std::fs::read_to_string(format!("{root}/scmos.tech")).expect("scmos.tech");
    let mut lines: Vec<&str> = tech.lines().collect();
    let drc = lines.iter().position(|l| l.trim() == "drc").expect("drc");
    lines.splice(
        drc + 1..drc + 1,
        [
            " area metal1 100 4 \"small area\"",
            " maxwidth metal2 12 bend_illegal \"too wide\"",
        ],
    );
    let dir = std::env::temp_dir().join(format!("rmg-drc-area-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    // no newline after the last line: Magic read on past it and could crash (patches/0022)
    std::fs::write(dir.join("rules.tech"), lines.join("\n")).expect("tech");
    let at = dir.to_string_lossy().replace('\\', "/");

    let m = Magic::start(&["-dnull", "-noconsole", "-T", &format!("{at}/rules")]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };
    ok(&format!("cd {{{at}}}"));
    ok("drc off; load areas -silent");
    // 80 is too small, 4 x 30 is enough, and so are three pieces of 48 that touch
    ok("box 0 0 8 10; paint metal1; box 40 0 44 30; paint metal1");
    ok("box 80 0 92 4; paint metal1; box 88 4 92 16; paint metal1; box 88 16 100 20; paint metal1");
    // 10 wide is fine however long, 20 x 20 is not
    ok("box 0 100 10 180; paint metal2; box 40 100 60 120; paint metal2");
    let errors = || {
        ok("select top cell; drc check; drc catchup");
        let found = ok("dict create {*}[drc listall why]");
        let has = |why: &str, n: &str| {
            let rule = format!("dict filter {{{found}}} key \"{why}*\"");
            let boxes = ok(&format!("lindex [{rule}] 1"));
            let areas = ok(&format!("llength [lsort -unique {{{boxes}}}]"));
            assert_eq!(areas, n, "{why}: {boxes}");
            boxes
        };
        // (the check goes square by square: one of its lines crosses the wide box)
        (has("small area", "1"), has("too wide", "2"))
    };
    ok("drc on");
    let first = errors();
    assert!(first.0.contains("0 0 8 10"), "{first:?}");
    assert!(first.1.contains("40 100 60 112"), "{first:?}");
    // extraction uses the same marks
    ok("extract all");
    assert_eq!(errors(), first);
    let _ = std::fs::remove_dir_all(&dir);
}
