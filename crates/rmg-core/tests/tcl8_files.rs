// SPDX-License-Identifier: MIT
//! File names and script files as in Tcl 8: "~" is the home folder, and a script that is
//! not UTF-8 is read (`source`, and patches/0020: .magicrc and scripts on the command line).
//! One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn home_folder_and_latin1_scripts() {
    // a home folder with characters that are special to glob
    let dir = std::env::temp_dir().join(format!("rmg-tcl8 [a] {{b}}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).expect("dir");
    let write = |name: &str, text: &[u8]| std::fs::write(dir.join(name), text).expect(name);
    write(".magicrc", b"# caf\xe9\nset ::rc_read 1\n");
    write("cmd.tcl", b"set ::cmd_read caf\xe9\n");
    write("latin.tcl", b"set ::latin caf\xe9\n");
    write("utf8.tcl", "set ::utf8 caf\u{e9}\u{4e2d}\n".as_bytes());
    write("caller.tcl", b"set here 1\n");
    write("a.txt", b"hello");
    let home = dir.to_string_lossy().replace('\\', "/");
    // before Magic's thread starts
    std::env::set_var("HOME", &home);
    std::env::set_var("PDK_ROOT", "~/pdks");
    let script = format!("{home}/cmd.tcl");
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos", &script]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };

    // not UTF-8: ~/.magicrc, the command line's script, source
    assert_eq!(ok("set ::rc_read"), "1");
    assert_eq!(ok("set ::cmd_read"), "caf\u{e9}");
    ok("source ~/latin.tcl");
    assert_eq!(ok("set ::latin"), "caf\u{e9}");
    ok("source ~/utf8.tcl");
    assert_eq!(ok("set ::utf8"), "caf\u{e9}\u{4e2d}");
    // source still runs in the caller's frame
    assert_eq!(
        ok("proc p {} {source ~/caller.tcl; info exists here}; p"),
        "1"
    );

    // "~"
    assert_eq!(
        ok("file nativename $env(PDK_ROOT)").replace('\\', "/"),
        format!("{home}/pdks")
    );
    assert_eq!(ok("file exists ~/a.txt"), "1");
    assert_eq!(ok("file size ~/a.txt"), "5");
    assert_eq!(ok("file stat ~/a.txt st; set st(size)"), "5");
    assert_eq!(ok("proc q f {file isfile $f}; q ~/a.txt"), "1");
    assert_eq!(ok("file pathtype ~/a.txt"), "absolute");
    assert_eq!(ok("file join /x ~/a.txt"), "~/a.txt");
    assert_eq!(ok("file join x y"), "x/y");
    assert_eq!(
        ok("set f [open ~/a.txt]; set d [read $f]; close $f; set d"),
        "hello"
    );
    assert_eq!(ok("lmap f [glob ~/*.txt] {file tail $f}"), "a.txt");
    assert_eq!(
        ok("glob -nocomplain -types f -tails -directory ~ *.txt"),
        "a.txt"
    );
    ok("file copy ~/a.txt ~/sub/b.txt; file mkdir ~/new; file delete ~/a.txt");
    assert!(dir.join("sub/b.txt").is_file() && dir.join("new").is_dir());
    assert!(!dir.join("a.txt").exists());
    ok("cd ~/sub");
    assert_eq!(ok("file exists b.txt"), "1");
    // other names with "~" are ordinary files
    ok("close [open ~backup w]");
    assert!(dir.join("sub/~backup").is_file());
    assert_eq!(ok("file exists ~backup"), "1");
    assert_eq!(ok("file tail a/~backup"), "~backup");
    ok("cd /");
    let _ = std::fs::remove_dir_all(&dir);
}
