// SPDX-License-Identifier: MIT
//! Magic's questions, which its Tk window asks with `tk_dialog`: nothing changes until they
//! are answered, and the answer runs the command. One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn magic_asks_before_it_writes_or_throws_away() {
    let dir = std::env::temp_dir().join(format!("rmg-questions-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let d = dir.display().to_string().replace('\\', "/");
    rmg_driver::install();
    let m = Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]).expect("start");
    rmg_ui::tkshim::install(&m);
    let q = |c: &str| {
        let r = m.eval(c).expect("eval");
        assert!(r.ok(), "{c}: {r:?}");
        r.result
    };
    let asked = || q("::rmg::take_question").replace('\u{1f}', "|");
    let modified = || q("lsort [cellname list modified]");
    let paint = |c: &str| q(&format!("load {c}; box 0 0 9 9; paint poly; erase metal1"));
    q(&format!("cd {{{d}}}"));
    for c in ["qa", "qb"] {
        paint(c);
        q(&format!("save {c}"));
        assert_eq!(asked(), "", "a new file: no question");
        q(&format!("load {c}; box 20 20 29 29; paint poly"));
    }

    // writeall: a question for each cell, and nothing written before the answer
    assert_eq!(modified(), "qa qb");
    q("writeall");
    assert!(asked().ends_with("|write|write|flush|skip|abort|autowrite"));
    assert_eq!(asked(), "", "shown once");
    assert_eq!(modified(), "qa qb");
    q("::rmg::answer write");
    assert_eq!(modified().split(' ').count(), 1, "one written");
    assert!(asked().contains("write"), "the next cell");
    q("::rmg::answer skip");
    assert_eq!(asked(), "");
    assert_eq!(modified().split(' ').count(), 1, "one skipped");
    q("writeall; ::rmg::answer autowrite");
    assert_eq!(modified(), "");

    // flush: "no" and no answer keep the changes; the command's variables are substituted
    q("load qa; box 40 40 49 49; paint poly");
    q("proc p {} {set c qa; flush $c}; p");
    assert!(asked().ends_with("|no|no|yes"));
    assert_eq!(modified(), "qa");
    q("::rmg::answer no");
    assert_eq!(modified(), "qa");
    q("p; ::rmg::answer yes");
    assert_eq!((modified(), asked()), (String::new(), String::new()));

    // save over another cell's file
    let file = || std::fs::read_to_string(dir.join("qb.mag")).expect("qb");
    let before = file();
    paint("qc");
    q("save qb");
    assert!(asked().contains("already exists"));
    assert_eq!(file(), before);
    q("::rmg::answer no");
    assert_eq!((file(), asked()), (before, String::new()));

    // netlist window: cleanup reads its answers from the terminal
    q("specialopen netlist");
    q("netlist qnet");
    q("add one two; add one three");
    q("cleanup");
    assert!(asked().ends_with("|dnet|dterm|skip|abort"));
    q("::rmg::answer abort");
    assert_eq!(asked(), "");
    assert!(m.eval("::rmg::answer yes").is_ok_and(|r| !r.ok()));
    q("cd /");
    let _ = std::fs::remove_dir_all(&dir);
}
