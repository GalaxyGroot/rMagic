// SPDX-License-Identifier: MIT
//! P5-6: the manager windows ask Magic the same questions and send the same commands as
//! Magic's Tk managers; here they run against Magic (headless) on the tutorial cells.
//! One test: Magic starts once per process.

use rmg_core::Magic;
use rmg_ui::managers::{self, tcl, CellAction};

#[test]
fn managers_against_magic() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/magic/doc/tutcells");
    // work on a copy: the tests write drc.out and change labels
    let dir = std::env::temp_dir().join(format!("rmg-mgr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("tmp");
    for e in std::fs::read_dir(&src).expect("tutcells").flatten() {
        let _ = std::fs::copy(e.path(), dir.join(e.file_name()));
    }
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };
    ok(&format!("cd {{{}}}; load tut11a", dir.display()));
    let mut mg = managers::Managers::default();

    // ---- cell manager: tree, path to the window's cell, button commands
    mg.cell.refresh(&m);
    assert_eq!(mg.cell.roots.len(), 1);
    assert_eq!(mg.cell.roots[0].def, "tut11a");
    assert_eq!(mg.cell.selected, vec![0]);
    assert_eq!(mg.cell.instcallback(&m, CellAction::Load), ["load tut11a"]);
    assert_eq!(
        mg.cell.instcallback(&m, CellAction::Zoom),
        ["select top cell; view"]
    );
    // select the child tut11c (its first instance, as Tk) and expand / zoom to it
    mg.cell.selected = vec![0, 1];
    let cmds = mg.cell.instcallback(&m, CellAction::Expand);
    let inst = ok("lindex [cellname list instances tut11c] 0");
    assert_eq!(
        cmds,
        [format!("select cell {inst}"), "expand toggle".to_string()]
    );
    for c in &cmds {
        ok(c);
    }
    for c in mg.cell.instcallback(&m, CellAction::Zoom) {
        ok(&c);
    }
    assert!(ok("what -list").contains(&inst));
    // mgrselect: the tree follows the selected instance
    mg.cell.refresh(&m);
    ok(&format!("select clear; select cell {inst}"));
    mg.cell.follow_selection(&m);
    assert_eq!(
        mg.cell.selected,
        vec![0, 1],
        "tree did not follow the selection"
    );
    ok("select clear");

    // ---- DRC manager: rules and boxes from `drc listall why`, zoom to an error
    ok("select top cell; drc check; select clear; box 1 2 3 4; units microns");
    let wid: i32 = ok("lindex [windownames layout] 0").parse().expect("window");
    let boxed = ok("box values");
    mg.drc.refresh(&m, wid);
    assert_eq!(ok("box values"), boxed, "reading the errors moved the box");
    ok("units internal");
    assert!(!mg.drc.rules.is_empty(), "no DRC rules listed");
    let (why, boxes) = &mg.drc.rules[0];
    assert!(why.contains("width") || !why.is_empty());
    let b = boxes[0];
    ok(&mg.drc.zoom(0, 0).expect("zoom"));
    let bv: Vec<i64> = ok("box values")
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    assert_eq!(bv, b.to_vec(), "zoom set the box to the error");
    // Save: drcmgr.tcl's own drc_save_report, defined without Tk
    managers::install_procs(&m);
    ok("magic::drc_save_report");
    let report = std::fs::read_to_string(dir.join("drc.out")).expect("drc.out");
    assert!(report.starts_with("tut11a "), "{report}");
    assert!(report.contains(why.as_str()));
    // Magic's drc_load_report reads it back as feedback areas
    ok("feedback clear; magic::drc_load_report");
    let n: usize = ok("feedback count").trim().parse().expect("count");
    let total: usize = mg.drc.rules.iter().map(|r| r.1.len()).sum();
    // (an area is there once for each edge that breaks the rule)
    assert!(total > 0 && total <= n, "{total} errors, {n} in drc.out");
    ok("select top cell");
    let listed: std::collections::BTreeSet<Vec<i64>> =
        ok("join [concat {*}[dict values [drc listall why]]] \\n")
            .lines()
            .map(|l| {
                l.split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .collect()
            })
            .collect();
    let ours = mg.drc.rules.iter().flat_map(|r| r.1.iter());
    assert_eq!(
        ours.map(|a| a.to_vec())
            .collect::<std::collections::BTreeSet<_>>(),
        listed
    );
    ok("select clear");

    // ---- library manager: path dirs and their scmos cells
    mg.lib.refresh(&m);
    let here = mg
        .lib
        .dirs
        .iter()
        .find(|d| d.dir == "./")
        .expect("./ in path");
    assert!(here.cells.iter().any(|c| c.1 == "tut11a" && c.2 == "scmos"));

    // ---- tech manager
    mg.tech.refresh(&m);
    assert_eq!(mg.tech.name, "scmos");
    let techs = mg.tech.tech_names();
    for t in [
        "minimum",
        "nmos",
        "scmos",
        "scmosWR",
        "SCN3ME_SUBM.30",
        "SCN4M_SUBM.20",
    ] {
        assert!(techs.contains(&t), "{t} in {techs:?}");
    }
    // a layout is open: asked first
    assert_eq!(mg.tech.choose("nmos"), None);
    assert_eq!(mg.tech.confirm(false), None);
    assert_eq!(mg.tech.choose("nmos"), None);
    assert_eq!(
        mg.tech.confirm(true).as_deref(),
        Some("tech load nmos -noprompt")
    );
    assert_eq!(mg.tech.confirm(true), None, "asked once");
    assert_eq!(mg.tech.techparseunits().as_deref(), Some("scalegrid 1 1"));

    // ---- text helper: selected labels analysed, change and new-label commands run
    ok("box values -100 -300 100 -200; select area labels");
    mg.text.refresh(&m);
    assert_eq!(mg.text.selected, 2);
    assert_eq!(mg.text.form.layer, "metal2");
    assert_eq!(mg.text.form.just, "S");
    let mut f = mg.text.form.clone();
    f.text.clear(); // keep the texts, change the justification
    f.just = "N".into();
    for c in f.change_label() {
        ok(&c);
    }
    assert_eq!(ok("lindex [setlabel justify] 0"), "NORTH");
    ok("select clear; box values 0 0 10 10");
    mg.text.refresh(&m);
    assert_eq!(mg.text.selected, 0);
    let mut nf = mg.text.form.clone();
    nf.text = "rmg_test".into();
    // with a font: the same `label` command as texthelper.tcl (C Magic -dnull selects no
    // such label either; checked against the native reference)
    assert_eq!(
        nf.make_new_label()[0],
        "label rmg_test FreeSans 1um 0 0 0 center"
    );
    nf.font = "default".into();
    for c in nf.make_new_label() {
        ok(&c);
    }
    let w = tcl(&m, "select area labels; what -list");
    assert!(w.contains("rmg_test"), "{w}");

    // ---- P6-2: the toolkit's device dialog (toolkit.tcl's gencell) without Tk: a small
    // device library, its dialog recorded as a form, a change, Create
    rmg_ui::tkshim::install(&m);
    ok("load rmg_gc_top -silent");
    ok(r#"namespace eval ::rmgdemo {
        proc res_defaults {} { return {w 2 l 4 dummy 0 model poly note {}} }
        proc res_convert {p} { return $p }
        proc res_dialog {p} {
            magic::add_entry w "Width" $p
            magic::add_entry l "Length" $p
            magic::add_checkbox dummy "Add dummy" $p
            magic::add_selectlist model "Model" {poly diff} $p
            magic::add_message note "Area" $p
            magic::add_dependency ::rmgdemo::res_area res rmgdemo w l
        }
        proc res_area {pname p} { if {$pname eq "w"} { dict set p l [expr {2 * [dict get $p w]}] }; return $p }
        proc res_check {p} { return $p }
        proc res_draw {p} { box values 0 0 [dict get $p w] [dict get $p l]; paint m1 }
    }"#);
    ok("magic::gencell_dialog {} res rmgdemo {}");
    let st = ok("::rmg::gc_state");
    assert!(
        st.contains("open\t1") && st.contains("title\tNew device"),
        "{st}"
    );
    assert!(st.contains("field\tentry\tw\tWidth\t2"), "{st}");
    assert!(
        st.contains("field\tselect\tmodel\tModel\tpoly\tpoly\u{1f}diff"),
        "{st}"
    );
    // a change runs the dependency (Return / FocusOut in Tk): the length follows the width
    ok("::rmg::gc_set w 3");
    assert_eq!(ok("set ::magic::l_val"), "6", "dependency ran");
    // Create: the device cell is generated and placed, the dialog switches to Edit
    let before = ok("llength [cellname list childinst rmg_gc_top]");
    ok("box values 0 0 0 0; ::rmg::gc_button apply");
    let after = ok("llength [cellname list childinst rmg_gc_top]");
    assert_eq!(
        after.parse::<i32>().unwrap_or(0),
        before.parse::<i32>().unwrap_or(0) + 1,
        "Create placed a device"
    );
    assert!(ok("::rmg::gc_state").contains("title\tEdit device"));
    ok("::rmg::gc_button close");
    assert!(ok("::rmg::gc_state").contains("open\t0"));

    // ---- P6-3: the maze router helper (mazeroute.tcl) on its listbox / label stand-ins
    ok("load tut7b");
    ok("genmazehelper");
    assert!(ok("::rmg::maze_state").starts_with("open\t1"));
    ok("loadnetlist tut7b.net");
    let st = ok("::rmg::maze_state");
    assert!(st.contains("netlist\ttut7b.net"), "{st}");
    let nets = st.lines().filter(|l| l.starts_with("unrouted\t")).count();
    assert!(nets > 0, "no nets loaded: {st}");
    // selections and sorting go through the listbox stand-ins
    ok(".mazehelper.unrouted.contents selection clear 0 end; .mazehelper.unrouted.contents selection set 0");
    assert_eq!(ok(".mazehelper.unrouted.contents curselection"), "0");
    ok("sortnets");
    let after = ok("::rmg::maze_state")
        .lines()
        .filter(|l| l.starts_with("unrouted\t"))
        .count();
    assert_eq!(after, nets, "sortnets kept every net");
    // the native window reads the same state
    let (open, _, nl, un, _) = rmg_ui::toolwins::parse_maze(&ok("::rmg::maze_state"));
    assert!(open && nl == "tut7b.net" && un.len() == nets, "{un:?}");
    ok(".mazehelper.unrouted.contents selection set 0");
    // --> routes the selected net: it moves to the routed list
    // --> on a net: tut7b's nets are "Route unroutable" in C Magic too (checked with the
    // C reference, batch), so routenet leaves it in the unrouted list, as upstream
    ok("routenet");
    let (_, _, _, un2, ro2) = rmg_ui::toolwins::parse_maze(&ok("::rmg::maze_state"));
    assert_eq!(
        (un2.len(), ro2.len()),
        (nets, 0),
        "an unroutable net stays unrouted"
    );
    // the other mazeroute.tcl procs, unchanged, on the listbox stand-ins
    let unrouted = || {
        rmg_ui::toolwins::parse_maze(&ok("::rmg::maze_state"))
            .3
            .len()
    };
    let routed = || {
        rmg_ui::toolwins::parse_maze(&ok("::rmg::maze_state"))
            .4
            .len()
    };
    // verifynet on an unrouted net that is not connected: it stays unrouted
    ok(".mazehelper.unrouted.contents selection clear 0 end; .mazehelper.unrouted.contents selection set 0");
    ok("verifynet unrouted quiet");
    assert_eq!(
        (unrouted(), routed()),
        (nets, 0),
        "verifynet keeps an open net"
    );
    // ripupnet: a routed net goes back to unrouted (its wiring deleted, as upstream)
    let first = ok(".mazehelper.unrouted.contents get 0");
    ok(".mazehelper.unrouted.contents delete 0 0");
    ok(&format!(
        ".mazehelper.routed.contents insert end {{{first}}}"
    ));
    ok(".mazehelper.routed.contents selection set 0");
    assert_eq!(routed(), 1);
    ok("ripupnet");
    assert_eq!((unrouted(), routed()), (nets, 0), "ripupnet moved it back");
    // sortnetslr sorts each net's pins left to right: same nets
    ok("sortnetslr");
    assert_eq!(unrouted(), nets);
    // disassemble: a net of k pins becomes k-1 two-pin nets
    let pins: usize =
        ok("join [lmap n [.mazehelper.unrouted.contents get 0 end] {expr {[llength $n] - 1}}] +")
            .split('+')
            .filter_map(|v| v.trim().parse::<usize>().ok())
            .sum();
    ok("disassemble");
    assert_eq!(unrouted(), pins, "disassemble: two-pin nets");
    // savefailed writes the unrouted nets to the netlist label's file (upstream opens
    // that file itself for writing, not <name>.failed: kept as Magic does it)
    ok("savefailed");
    let saved = std::fs::read_to_string(dir.join("tut7b.net")).unwrap_or_default();
    assert_eq!(saved.lines().count(), pins, "{saved}");
    // obstructendpoints: list reads work; painting needs obs layers (scmos has none,
    // so routenet never calls it here, as upstream)
    let r = m.eval("obstructendpoints").expect("eval");
    assert!(!r.result.contains(".mazehelper"), "{r:?}");
    // resetmazehelper empties both lists
    ok("resetmazehelper");
    assert_eq!((unrouted(), routed()), (0, 0));
    // Params: the window flag and the router's tables
    ok("genmazeparams");
    assert!(ok("::rmg::maze_state").contains("params\t1"));
    assert!(ok("iroute layers -list").contains("metal1"));
    ok("destroy .mazeparams");
    ok("destroy .mazehelper");
    assert!(ok("::rmg::maze_state").starts_with("open\t0"));
    // ---- P6-3: the technology builder's window flag (Tools menu entry)
    ok("::rmg::techbuilder");
    assert_eq!(ok("::rmg::win_open .techbuilder"), "1");
    assert!(ok("::rmg::um_state").contains("Technology Builder"));
    ok("destroy .techbuilder");
    assert_eq!(ok("::rmg::win_open .techbuilder"), "0");
    let _ = std::fs::remove_dir_all(&dir);
}
