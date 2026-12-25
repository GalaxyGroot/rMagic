// SPDX-License-Identifier: MIT
//! Options ▸ Key Bindings: the user's file (~/.rmagic/keybindings.tcl) is applied at
//! start-up over Magic's bindings, a tool's binding is set without changing the tool, the
//! changes are what the file holds, and reset restores Magic's bindings.
//! One test: Magic starts once per process (and HOME is changed for it).

use rmg_core::Magic;

#[test]
fn user_bindings_load_set_and_reset() {
    let home = std::env::temp_dir().join(format!("rmg-kb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".rmagic")).expect("home");
    std::fs::write(
        home.join(".rmagic/keybindings.tcl"),
        "::rmg::kb_set box j {box size 9 9} 0\n::rmg::kb_set box a # 0\n",
    )
    .expect("file");
    // the tests of this file run in their own process, and this is the only one
    std::env::set_var("HOME", &home);

    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };
    rmg_ui::tkshim::install(&m);
    let default_a = ok("dict get [macro box list] a");
    assert_eq!(
        rmg_ui::keybind::load_user(&m),
        None,
        "file applied without error"
    );
    assert_eq!(ok("dict get [macro box list] j"), "box size 9 9");
    assert_eq!(ok("dict get [macro box list] a"), "#", "removed (a no-op)");

    // the list for the window: j changed, a shown as removed and changed
    let list =
        rmg_ui::keybind::parse_list(&ok("::rmg::kb_list box"), &ok("set ::rmg::kb_default(box)"));
    let j = list.iter().find(|b| b.key == "j").expect("j listed");
    assert!(j.changed && j.cmd == "box size 9 9");
    let a = list.iter().find(|b| b.key == "a").expect("a listed");
    assert!(a.changed && a.cmd == "#");

    // another tool's binding: the tool stays, the binding goes to that tool only
    ok("::rmg::kb_set pick k {box size 5 5}");
    assert_eq!(ok("set ::Opts(tool)"), "box");
    assert_eq!(ok("dict get [macro pick list] k"), "box size 5 5");
    assert_eq!(ok("dict exists [macro box list] k"), "0");
    // an unknown key name is an error, not a silent no-op
    assert!(!m
        .eval("::rmg::kb_set box Not_a_key {box size 1 1}")
        .expect("eval")
        .ok());

    // the changes (the file's contents) and reset
    let changes = ok("::rmg::kb_changes");
    assert!(
        changes.contains("::rmg::kb_set box j {box size 9 9} 0"),
        "{changes}"
    );
    assert!(changes.contains("::rmg::kb_set box a # 0"), "{changes}");
    assert!(
        changes.contains("::rmg::kb_set pick k {box size 5 5} 0"),
        "{changes}"
    );
    ok("::rmg::kb_reset");
    assert_eq!(ok("::rmg::kb_changes"), "");
    assert_eq!(ok("dict get [macro box list] a"), default_a);
    let _ = std::fs::remove_dir_all(&home);
}
