// SPDX-License-Identifier: MIT
//! The Tools menu of the layout tools (runtime/magic/scripts) in rMagic's menus, next to
//! what a PDK adds there. One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn layout_tools_are_in_the_menus() {
    let load = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../runtime/magic/scripts/load.tcl"
    );
    let load = load.replace('\\', "/");
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r
    };
    // as .magicrc files do, before the window: a PDK's menu, then the tools
    ok("set Opts(callback) {magic::add_menu $framename pdk Devices
        magic::add_menu_command $framename pdk fet {puts fet}}");
    ok(&format!("source {{{load}}}"));
    rmg_ui::tkshim::install(&m);
    let count = |label: &str| {
        let state = ok("::rmg::um_state").result;
        state.lines().filter(|l| l.contains(label)).count()
    };
    assert_eq!(count("Devices\tcommand\tfet"), 1);
    assert_eq!(count("Tools\tcommand\tFill With Vias..."), 1);
    assert_eq!(count("Tools\tcommand\tGuard Ring..."), 1);
    assert_eq!(count("Tools\tcommand\tUndo Last Tool"), 1);
    for label in [
        "Stacked Path...",
        "Parallel Wires...",
        "Arrange Cells...",
        "Read GDS Folder...",
        "Write GDS Folder...",
        "Start Recording",
        "Save Recording...",
        "Cancel Recording",
        "Align Cells Left",
        "Align Cells Bottom",
        "Measure Selection",
        "Show Only Selected Layers",
        "Show All Layers",
        "Edit / Read-Only",
        "Schematic to Layout...",
        "Show Missing Wires",
        "Hide Missing Wires",
    ] {
        assert_eq!(count(&format!("Tools\tcommand\t{label}")), 1, "{label}");
    }

    // a tool added later is there at once, and nothing is there twice
    ok("layout::tool late -menu {Late One}; layout::menu_now");
    ok(&format!("source {{{load}}}"));
    assert_eq!(count("Late One"), 1);
    assert_eq!(count("Guard Ring"), 1);

    // an entry with settings opens their window, and its buttons run the tool
    ok("load lt_menu -silent; box values 0 0 20 20; paint ndiffusion; box values 0 0 20 20");
    ok("layout::choose layout::guardring");
    let state = || ok("layout::form_state").result;
    assert!(state().contains("name\tlayout::guardring\n"), "{}", state());
    assert!(state().contains("field\t-contacts\tWith contacts\tyesno\tyes\t"));
    ok("layout::form_apply layout::guardring {-layer {} -gap 4} 1");
    assert!(state().contains("bad\t1") && state().contains("say which layer once"));
    ok("layout::form_apply layout::guardring {-layer psubstratepdiff -gap 4um} 0");
    assert!(state().contains("bad\t0") && state().contains("gap 4"));
    assert!(state().contains("-layer\tLayer\tlayer\tpsubstratepdiff\t"));
    ok("layout::form_undo");
    assert!(state().contains("guardring was taken back"), "{}", state());
    ok("layout::form_apply layout::guardring {-layer psubstratepdiff} 1");
    assert_eq!(state(), "");
    ok("layout::undo");
    assert!(ok("layout::form_layers")
        .result
        .lines()
        .any(|l| l == "metal1"));

    // one without settings prints what the tool says
    let r = ok("layout::choose layout::show_all");
    assert!(r.stdout.contains("all layers are shown"), "{r:?}");
    let r = ok("layout::choose_undo");
    assert!(r.stderr.contains("layout"), "{r:?}");
}
