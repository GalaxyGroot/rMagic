// SPDX-License-Identifier: MIT
//! Options ▸ Key Bindings: the user's file (~/.rmagic/keybindings.tcl) is applied at
//! start-up over Magic's bindings, a tool's binding is set without changing the tool, the
//! changes are what the file holds, and reset restores Magic's bindings.
//! One test: Magic starts once per process (and HOME is changed for it).

use rmg_core::Magic;

#[test]
fn user_bindings_load_set_and_reset() {
    let tmp = std::env::temp_dir();
    // on macOS a link (/var is /private/var): Tcl reports the real path
    #[cfg(unix)]
    let tmp = tmp.canonicalize().expect("temp dir");
    let home = tmp.join(format!("rmg-kb-{}", std::process::id()));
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
    // the console's `history`: requests to the window, and Tcl's own
    ok("cd ~; history; history save -commands {my log.txt}");
    let asked = ok("::rmg::take_menureq");
    assert!(
        asked.starts_with("history list\u{1f}history save 1 0 "),
        "{asked}"
    );
    assert!(asked.ends_with("/my log.txt"), "{asked}");
    assert!(!m.eval("history save").expect("eval").ok());
    ok("history add {set x 1}; history event 1");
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

    // rMagic's keys for menu options: in every tool, and Magic's own keys stay
    for t in ["box", "wiring", "nettool", "pick"] {
        assert_eq!(
            ok(&format!("dict get [macro {t} list] ^O")),
            "::rmg::menu {File > Open...}"
        );
        assert_eq!(ok(&format!("dict get [macro {t} list] ^S")), "select less");
    }
    ok("::rmg::menu {Edit > Undo}");
    assert_eq!(ok("::rmg::take_menureq"), "Edit > Undo");
    assert_eq!(ok("::rmg::take_menureq"), "");

    // the window: a key for an option (all tools, one line in the file), its reset, and
    // the user's file with a problem: checked, then loaded
    let mut w = rmg_ui::keybind::KeyBindings::default();
    let menus = rmg_ui::menus::load();
    w.open(&m, &menus);
    w.bind_option(&m, "File > Save All and Quit", "^B");
    let file = home.join(".rmagic/keybindings.tcl");
    let text = std::fs::read_to_string(&file).expect("saved");
    let line = "::rmg::kb_set all ^B {::rmg::menu {File > Save All and Quit}} 0";
    assert!(text.contains(line), "{text}");
    w.unbind_option(&m, "Edit > Undo", "u");
    assert_eq!(ok("dict get [macro pick list] u"), "#");
    w.reset_option(&m, "Edit > Undo");
    w.reset_option(&m, "File > Save All and Quit");
    assert_eq!(ok("dict get [macro pick list] u"), "undo");
    assert_eq!(ok("dict get [macro box list] ^B"), "#");
    let mine = "# mine\nset ::mine 1\n::rmg::kb_set all q {box size 3 3}\nnonsense\n\
                ::rmg::kb_set all ^Y {::rmg::menu {File > No Such}}\n";
    std::fs::write(&file, mine).expect("file");
    let before = ok("::rmg::kb_changes");
    w.run_user_file(&m, true);
    assert_eq!(w.message(), "checked: 2 problems");
    assert_eq!(ok("::rmg::kb_changes"), before, "a check changes nothing");
    w.run_user_file(&m, false);
    assert_eq!(ok("dict get [macro nettool list] q"), "box size 3 3");
    w.bind_option(&m, "Edit > Undo", "^Y");
    let text = std::fs::read_to_string(&file).expect("saved");
    assert!(
        text.starts_with("# mine\nset ::mine 1\nnonsense\n"),
        "{text}"
    );
    // save every key, load it again: nothing differs, no line is a problem
    ok("::rmg::kb_reset");
    let mine = home.join("my keys.tcl");
    let shown = mine.to_string_lossy().replace('\\', "/");
    ok(&format!("keybindings save {{{shown}}}"));
    let full = std::fs::read_to_string(&mine).expect("saved");
    assert!(
        full.contains("::rmg::kb_set all ^O {::rmg::menu {File > Open...}}"),
        "{full}"
    );
    assert_eq!(
        ok(&format!("keybindings load {{{shown}}}")),
        format!("loaded {shown}")
    );
    assert_eq!(ok("::rmg::kb_changes"), "");
    // change it, with a procedure of its own, and load it: in effect, and kept for the
    // next start, with the file that was there before
    let changed = full.replace("all ^O {::rmg::menu {File > Open...}}", "all ^O my_open")
        + "proc my_open {} {}\n";
    std::fs::write(&mine, &changed).expect("file");
    ok(&format!("keybindings load {{{shown}}}"));
    assert_eq!(
        ok("::rmg::take_menureq"),
        "keybindings loaded\x1fkeybindings loaded"
    );
    w.changed_by_command(&m, &menus);
    assert_eq!(w.message(), format!("loaded {shown}"));
    assert_eq!(ok("dict get [macro wiring list] ^O"), "my_open");
    assert_eq!(std::fs::read_to_string(&file).expect("kept"), changed);
    let old = std::fs::read_to_string(home.join(".rmagic/keybindings-old.tcl")).expect("old");
    assert_eq!(old, text);
    // a file that is not there changes nothing
    assert!(!m.eval("keybindings load /no/such.tcl").expect("eval").ok());
    assert_eq!(ok("dict get [macro box list] ^O"), "my_open");
    ok("keybindings reset");
    w.changed_by_command(&m, &menus);
    let kept = std::fs::read_to_string(&file).expect("kept");
    assert!(
        kept.contains("proc my_open") && !kept.contains("\n::rmg::kb_set"),
        "{kept}"
    );
    ok("::rmg::kb_reset; ::rmg::kb_set box j {box size 9 9}; ::rmg::kb_set box a {}");
    ok("::rmg::kb_set pick k {box size 5 5}");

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
