// SPDX-License-Identifier: MIT
//! The 3D view of an inverter in every technology rMagic brings: the layers lie on each
//! other in the right order, with or without heights in the tech file. One test function:
//! Magic starts once per process.

use rmg_core::Magic;
use rmg_ui::view3d::View3d;

/// CIF layers from the bottom to the top.
const SCMOS: &[&str] = &["CWN", "CAA", "CPG", "CMF", "CMS"];
const SUBM: &[&str] = &["CWN", "CAA", "CPG", "CM1", "CM2"];
const NMOS: &[&str] = &["ND", "NP", "NM"];
/// (contact layer, the layer below, the layer above)
type Cuts = &'static [(&'static str, &'static str, &'static str)];
const SCMOS_CUTS: Cuts = &[("CVA", "CMF", "CMS")];
const SUBM_CUTS: Cuts = &[
    ("CCA", "CAA", "CM1"),
    ("CCP", "CPG", "CM1"),
    ("CV1", "CM1", "CM2"),
];

#[test]
fn an_inverter_in_every_technology() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let eval = |s: &str| {
        let r = m.eval(s).expect("eval");
        assert!(r.ok(), "{s}: {r:?}");
        r.result
    };
    eval(include_str!("data/inverter.tcl"));
    let root = format!("{}/../../runtime/magic", env!("CARGO_MANIFEST_DIR")).replace('\\', "/");
    let show = |tech: &str| {
        eval(&format!(
            "load inv -force; erase *; tech load {{{tech}}} -noprompt"
        ));
        eval("erase *; inverter");
        let mut v = View3d::default();
        v.open(&m);
        v
    };
    let check = |v: &View3d, tech: &str, order: &[&str], cuts: Cuts| {
        let z = |name: &str| {
            let l = v.layers().iter().find(|l| l.name == name);
            let l = l.unwrap_or_else(|| panic!("{tech}: no {name}"));
            assert!(l.visible && l.z.1 > l.z.0, "{tech}: {l:?}");
            l.z
        };
        for w in order.windows(2) {
            assert!(z(w[0]).0 < z(w[1]).0, "{tech}: {} below {}", w[0], w[1]);
        }
        for &(cut, below, above) in cuts {
            assert_eq!(z(cut), (z(below).1, z(above).0), "{tech}: {cut}");
        }
    };
    for (tech, order, cuts) in [
        ("sys/scmos", SCMOS, SCMOS_CUTS),
        ("sys/scmosWR", SCMOS, SCMOS_CUTS),
        ("sys/scmos-tm", SCMOS, SCMOS_CUTS),
        ("sys/scmos-sub", SCMOS, SCMOS_CUTS),
        ("sys/nmos", NMOS, &[] as Cuts),
        ("technology/scn3me_subm/SCN3ME_SUBM.30", SUBM, SUBM_CUTS),
        ("technology/scn4m_subm/SCN4M_SUBM.20", SUBM, SUBM_CUTS),
    ] {
        check(&show(&format!("{root}/{tech}")), tech, order, cuts);
    }

    // a real height replaces the default of its layer, and the others make room for it
    let dir = std::env::temp_dir().join(format!("rmg-view3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = format!("{root}/technology/scn4m_subm/SCN4M_SUBM.20.tech");
    let style = "\nstyle  lambda=0.20(p)";
    let text = std::fs::read_to_string(&file).expect("tech file");
    assert!(text.contains(style));
    let copy = |name: &str, line: &str| {
        // `render` lines follow the layers of their style
        let at = text.find(style).expect("style") + style.len();
        let next = text[at..].find("\nstyle").expect("next style") + at;
        let new = format!("{}\n{line}{}", &text[..next], &text[next..]);
        std::fs::write(dir.join(format!("{name}.tech")), new).expect("write");
        dir.join(name).display().to_string().replace('\\', "/")
    };
    let tech = copy(
        "partly",
        " render CM1 metal1 5.0 0.5\n render CM2 metal2 9.0 1.0\n",
    );
    let v = show(&tech);
    let z = |n: &str| v.layers().iter().find(|l| l.name == n).map(|l| l.z);
    assert_eq!((z("CM1"), z("CM2")), (Some((5.0, 5.5)), Some((9.0, 10.0))));
    check(&v, "partly", &["CAA", "CPG", "CM1", "CM2"], SUBM_CUTS);
    let _ = std::fs::remove_dir_all(&dir);
}
