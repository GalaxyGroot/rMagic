// SPDX-License-Identifier: MIT
//! IRSIM and Netgen (runtime/magic/tcl/edatools.tcl), with a small script in Docker's
//! place. One test function: Magic starts once per process.
#![cfg(unix)]

use rmg_core::Magic;
use std::os::unix::fs::PermissionsExt;

/// `docker`: `image inspect` knows every image but `nosuch`; `run` plays IRSIM (answers
/// commands) or Netgen (writes a report; mismatch if the schematic says "wrong").
const FAKE: &str = r#"#!/bin/sh
here=$(dirname "$0")
if [ "$1" = image ]; then
  [ "$5" = nosuch ] && { echo "Error: No such image: nosuch" >&2; exit 1; }
  exit 0
fi
[ "$1" = rm ] && exit 0
echo "$*" >> "$here/args"
case "$*" in
*irsim*)
  echo "*** IRSIM"
  while read -r cmd rest; do
    printf 'irsim> '
    case "$cmd" in
      print) echo "$rest" ;;
      d) for n in $rest; do printf '%s=1 ' "$n"; done; echo; echo "time = 10.000ns" ;;
      die) exit 1 ;;
      exit) exit 0 ;;
      *) echo "$cmd $rest" >> "$here/sent" ;;
    esac
  done ;;
*netgen*)
  for report; do :; done
  echo "Subcircuit summary:" > "$report"
  if grep -q wrong inv.spice; then r="Netlists do not match."; else r="Circuits match uniquely."; fi
  printf 'Final result: %s\n' "$r" >> "$report" ;;
esac
"#;

#[test]
fn irsim_and_lvs_run_in_docker() {
    let dir = std::env::temp_dir().join(format!("rmagic-edatools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let dir = dir.canonicalize().expect("dir");
    let d = dir.display().to_string();
    let fake = dir.join("docker");
    std::fs::write(&fake, FAKE).expect("fake docker");
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    std::env::set_var("HOME", &dir); // the settings are kept in ~/.rmagic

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
    };
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();

    ok(&format!(
        "cd {{{d}}}; drc off; set DOCKER {{{d}/docker}}; set env(PATH) /nowhere:$env(PATH)"
    ));
    fails("irsim h in", "not running");
    fails("irsim start", "has no name yet");
    ok(
        "box 0 0 14 4; paint ndiffusion; box 6 -2 8 6; paint polysilicon; \
        box 7 5 7 5; label in center polysilicon; box 1 1 1 1; label GND center ndiffusion; \
        box 13 1 13 1; label out center ndiffusion; save inv",
    );
    ok("edatools docker nosuch");
    fails("irsim start", "no Docker image \"nosuch\"");
    ok("edatools docker eda:1");
    assert!(read(".rmagic/edatools.tcl").contains("set ::DOCKER_IMAGE eda:1"));

    // IRSIM: started with the layout, its supplies on; commands go through
    let r = ok("irsim start");
    assert!(r.stdout.contains("supply: GND = 0"), "{r:?}");
    fails("irsim start", "already running");
    assert!(read("inv.sim").starts_with("| units:"));
    let args = read("args");
    assert!(
        args.contains("--network none")
            && args.contains(&format!("-v {d}:/work"))
            && args.contains("irsim scmos100.prm inv.sim"),
        "{args}"
    );
    ok("irsim h in");
    let sent = read("sent");
    assert!(
        sent.contains("l GND\n") && sent.ends_with("h in\n"),
        "{sent}"
    );
    assert_eq!(ok("irsim d out").stdout, "out=1 \ntime = 10.000ns\n");
    // a value on the layout, and none after the end
    ok("box 0 0 2 2; watchnode out; watchtime");
    let shown = ok("list [element configure irsim_1 text] [element configure irsim_2 text]");
    assert_eq!(shown.result, "out=1 time=10.000ns");
    fails("watchnode in nocolour", "not a colour");
    fails("irsim die", "the program ended");
    assert_eq!(ok("element names").result, "");
    fails("irsim s", "not running");

    // LVS: the labels become the pins, and the user's netlist settings stay
    let sch = "* schematic\n.subckt inv in out\n+ GND\nM1 out in GND GND nfet w=4u l=2u\n.ends\n";
    std::fs::write(dir.join("inv.spice"), sch).expect("schematic");
    let before = ok("list [ext2spice cthresh] [ext2spice format] [ext2spice scale]").result;
    assert_eq!(ok("lvs inv.spice").result, "match");
    let after = ok("list [ext2spice cthresh] [ext2spice format] [ext2spice scale]").result;
    assert_eq!(before, after);
    let net = read("inv_layout.spice");
    assert!(net.contains(".subckt inv in out GND\n"), "{net}");
    assert_eq!(read("inv.spice"), sch);
    std::fs::write(dir.join("inv.spice"), sch.replace("schematic", "wrong")).expect("write");
    let r = ok("lvs inv.spice");
    assert_eq!(r.result, "mismatch");
    assert!(r.stdout.contains("does NOT match"), "{r:?}");
    std::fs::write(dir.join("other.spice"), "* empty\n").expect("write");
    fails("lvs other.spice", "has no \".subckt inv\"");
    let _ = std::fs::remove_dir_all(&dir);
}
