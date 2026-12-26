// SPDX-License-Identifier: MIT
//! The commands for the simulator rSVsim (runtime/magic/tcl/rsvsim.tcl), with a small
//! script in rSVsim's place. One test function: Magic starts once per process.
#![cfg(unix)]

use rmg_core::Magic;
use std::os::unix::fs::PermissionsExt;

/// Prints its arguments; `spice` writes the raw file, `fail` fails.
const FAKE: &str = r#"#!/bin/sh
echo "args: $*"
case "$1" in
  spice) echo data > "$4" ;;
  fail) echo "no good" >&2; exit 3 ;;
esac
"#;

#[test]
fn layout_is_simulated_through_rsvsim() {
    let dir = std::env::temp_dir().join(format!("rmagic-rsvsim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    // macOS's temporary folder is behind a link, which Tcl's file normalize follows
    let dir = dir.canonicalize().expect("dir");
    let fake = dir.join("rsvsim");
    std::fs::write(&fake, FAKE).expect("fake rsvsim");
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    std::fs::write(dir.join("tb.cir"), "* test\n.include inv.spice\n.end\n").expect("circuit");
    let d = dir.display().to_string();

    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    assert!(m.startup.ok(), "startup: {:?}", m.startup);
    let ok = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r
    };
    let fails = |s: &str, why: &str| {
        let r = m.eval(s).expect("eval");
        assert!(!r.ok() && r.result.contains(why), "{s}: {r:?}");
        r
    };

    ok("set RSVSIM /nowhere/rsvsim");
    fails("rsvsim --version", "is not there");
    ok(&format!("set RSVSIM {{{d}}}")); // its folder is enough
    assert_eq!(ok("rsvsim a {b c}").stdout, "args: a b c\n");
    let r = fails("rsvsim fail", "rsvsim failed");
    assert!(r.stdout.contains("no good"), "{r:?}");
    fails("waves", "nothing simulated yet");
    fails("simplot v(out)", "nothing simulated yet");
    fails("simulate", "usage: simulate");
    fails(&format!("simulate {{{d}/none.cir}}"), "there is no file");
    fails(&format!("simulate {{{d}/tb.cir}}"), "has no name yet");

    // one transistor
    ok(&format!("cd {{{d}}}; drc off"));
    ok(
        "box 0 0 14 4; paint ndiffusion; box 6 -2 8 6; paint polysilicon; \
        box 7 5 7 5; label in center polysilicon; save inv",
    );
    ok(&format!("extract path {{{d}/mine}}"));
    ok(&format!("simulate {{{d}/tb.cir}}"));
    let net = std::fs::read_to_string(dir.join("inv.spice")).expect("netlist");
    assert!(net.contains("nfet") && net.contains(" in "), "{net}");
    assert!(dir.join("tb.raw").is_file());
    // the user's extraction folder is kept and not used
    assert_eq!(ok("extract list path").result, format!("{d}/mine"));
    assert!(!dir.join("mine").exists());
    let r = ok("simplot v(in) -o x.svg");
    assert_eq!(
        r.stdout,
        format!("args: plot --file {d}/tb.raw v(in) -o x.svg\n")
    );

    // a second run replaces the netlist, but never a file of the user's
    ok(&format!("simulate {{{d}/tb.cir}}"));
    std::fs::write(dir.join("inv.spice"), "* my own\n").expect("write");
    fails(&format!("simulate {{{d}/tb.cir}}"), "not written by Magic");
    let kept = std::fs::read_to_string(dir.join("inv.spice")).expect("read");
    assert_eq!(kept, "* my own\n");
    let _ = std::fs::remove_dir_all(&dir);
}
