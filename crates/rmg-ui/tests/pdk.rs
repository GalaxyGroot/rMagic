// SPDX-License-Identifier: MIT
//! P6-2: a real PDK (IHP SG13G2, reference/IHP-Open-PDK-main, unchanged) started the way
//! rMagic's GUI starts it (`-rcfile <pdk>/ihp-sg13g2.magicrc`, then tkshim::install):
//! its menus (Opts(callback)) appear in rMagic's menus, the device dialog works, and every
//! device of its Devices menu generates the same cells as C Magic
//! (reference/expected/pdk_ihp, docs/plan/P6-pdk/scripts/run_pdk.py).
//! One test: Magic starts once per process. Skipped (with a message) without the PDK.

use rmg_core::Magic;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The .mag files of `dir` without their timestamp line, by name.
fn mags(dir: &std::path::Path) -> std::collections::BTreeMap<String, String> {
    let mut m = std::collections::BTreeMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".mag") {
            continue;
        }
        let text = std::fs::read_to_string(e.path()).unwrap_or_default();
        let kept: String = text
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("timestamp "))
            .collect();
        m.insert(name, kept);
    }
    m
}

#[test]
fn ihp_sg13g2_in_rmagic() {
    let pdk = root().join("reference/IHP-Open-PDK-main/ihp-sg13g2/libs.tech/magic");
    let expected = root().join("reference/expected/pdk_ihp");
    if !pdk.is_dir() || !expected.is_dir() {
        eprintln!("skipped: no IHP PDK or reference (docs/plan/P6-pdk/scripts/run_pdk.py)");
        return;
    }
    let rc = pdk.join("ihp-sg13g2.magicrc");
    let rc = rc.to_string_lossy();
    let m = Magic::start(&["-dnull", "-noconsole", "-rcfile", &rc]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };
    assert_eq!(ok("tech name"), "ihp-sg13g2");
    rmg_ui::tkshim::install(&m);

    // ---- menus: the PDK's Devices menu, and its items in Magic's File and Drc menus
    let state = ok("::rmg::um_state");
    let menus = rmg_ui::menus::merge_user_menus(&rmg_ui::menus::load(), &state);
    let devices = menus
        .iter()
        .find(|m| m.title == "Devices")
        .expect("Devices menu");
    let gencells: Vec<String> = devices
        .entries
        .iter()
        .filter_map(|e| match e {
            rmg_ui::menus::Entry::Command { tcl, .. } => tcl
                .strip_prefix("magic::gencell sg13g2::")
                .map(|s| s.trim().to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(gencells.len(), 21, "{gencells:?}");
    let has = |title: &str, label: &str| {
        menus.iter().any(|m| {
            m.title == title
                && m.entries.iter().any(
                    |e| matches!(e, rmg_ui::menus::Entry::Command { label: l, .. } if l == label),
                )
        })
    };
    assert!(has("File", "Import SPICE"), "{state}");
    assert!(has("Drc", "DRC Routing"), "{state}");
    assert_eq!(
        menus.iter().filter(|m| m.title == "File").count(),
        1,
        "added to Magic's File menu, not a second one"
    );

    // ---- Tcl 8 names: $sg13g2::ruleset inside namespace sg13g2 resolves on Tcl 9
    assert_eq!(
        ok("namespace eval ::sg13g2 { dict get $sg13g2::ruleset contact_size }"),
        "0.16"
    );

    // ---- every device with its defaults == C Magic (on the Tcl 9 copy of the PDK)
    let dir = std::env::temp_dir().join(format!("rmg-pdk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tmp");
    ok(&format!("cd {{{}}}", dir.display()));
    let mut list = String::new();
    for d in &gencells {
        let cell = ok(&format!("magic::gencell_makecell sg13g2::{d}"));
        list.push_str(&format!("{d}\t{cell}\n"));
    }
    ok("drc catchup"); // as pdk_ihp.tcl: no pending DRC areas (<< checkpaint >>) saved
    ok("writeall force");
    assert_eq!(
        list,
        std::fs::read_to_string(expected.join("devices.txt")).expect("devices.txt"),
        "same devices and cell names"
    );
    let (got, want) = (mags(&dir), mags(&expected));
    assert_eq!(
        got.keys().collect::<Vec<_>>(),
        want.keys().collect::<Vec<_>>()
    );
    for (name, text) in &want {
        assert!(got.get(name) == Some(text), "{name} differs from C Magic");
    }

    // ---- the device dialog on a PDK device (menu command: Create, then Edit)
    ok("load rmg_pdk_top -silent");
    ok("magic::gencell sg13g2::sg13_lv_nmos");
    let st = ok("::rmg::gc_state");
    assert!(
        st.contains("open\t1") && st.contains("title\tNew device"),
        "{st}"
    );
    assert!(st.contains("\tw\t"), "width field: {st}");
    ok("::rmg::gc_set w 1.0");
    ok("box values 0 0 0 0; ::rmg::gc_button apply");
    assert_eq!(ok("llength [cellname list childinst rmg_pdk_top]"), "1");
    assert!(ok("::rmg::gc_state").contains("title\tEdit device"));
    let params =
        ok("cellname list property [lindex [cellname list children rmg_pdk_top] 0] parameters");
    assert!(params.contains("w 1.0"), "{params}");
    ok("::rmg::gc_button close");

    // ---- File ▸ Import SPICE (the PDK's item; tk_getOpenFile): a request, then the
    // procedure runs again with the chosen file
    ok("::rmg::take_filereq");
    ok("sg13g2::importspice");
    let req = ok("::rmg::take_filereq");
    assert!(req.starts_with("open sg13g2::importspice"), "{req}");
    let spice = dir.join("inv.spice");
    std::fs::write(
        &spice,
        ".subckt rmginv a y vdd vss\nXM1 y a vss vss sg13_lv_nmos w=1u l=0.13u\n\
         XM2 y a vdd vdd sg13_lv_pmos w=2u l=0.13u\n.ends\n",
    )
    .expect("spice");
    let r = m
        .eval(&format!("::rmg::file_answer {{{}}}", spice.display()))
        .expect("eval");
    // the procedure got the file (netlist_to_layout reads it)
    assert!(
        r.ok() && r.stdout.contains("Creating layout from inv.spice"),
        "{r:?}"
    );
    assert_eq!(ok("::rmg::take_filereq"), "", "answered: no new request");
    let _ = std::fs::remove_dir_all(&dir);
}
