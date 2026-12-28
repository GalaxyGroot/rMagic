// SPDX-License-Identifier: MIT
//! Relative qualified variable names resolve as in Tcl 8 (current namespace, then global),
//! which the PDKs' device generators need; simple names follow Tcl 9.
//! One test: Magic starts once per process.

use rmg_core::Magic;

#[test]
fn qualified_names_resolve_as_in_tcl8() {
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result
    };
    // as a PDK does: the procedures first, some variables only later
    ok("namespace eval pdk {
        proc rule {} { return $pdk::ruleset }
        proc size {} { dict get ${pdk::sizes} contact }
        proc elem {} { return $pdk::arr(a) }
        proc has {} { info exists pdk::late }
        proc put {} { set pdk::ruleset 8 }
        proc link {} { upvar #0 pdk::ruleset r; return $r }
    }");
    ok("set ::pdk::ruleset 7; set ::pdk::sizes {contact 0.17}; set ::pdk::arr(a) x");
    assert_eq!(ok("pdk::rule"), "7");
    assert_eq!(ok("pdk::size"), "0.17");
    assert_eq!(ok("pdk::elem"), "x");
    assert_eq!(ok("namespace eval pdk {set pdk::ruleset}"), "7");
    assert_eq!(ok("pdk::has"), "0");
    ok("set ::pdk::late 1");
    assert_eq!(ok("pdk::has"), "1");

    // writing goes to the same variable, not to a new one
    ok("pdk::put");
    assert_eq!(ok("set ::pdk::ruleset"), "8");
    assert_eq!(ok("pdk::link"), "8");
    assert_eq!(ok("namespace exists ::pdk::pdk"), "0");

    // the current namespace comes first
    ok("namespace eval ::pdk::pdk {variable ruleset inner}");
    assert_eq!(ok("pdk::rule"), "inner");
    ok("namespace delete ::pdk::pdk");
    assert_eq!(ok("pdk::rule"), "8");

    // still an error when it is nowhere, and after it is gone
    ok("unset ::pdk::ruleset");
    let r = m.eval("pdk::rule").expect("eval");
    assert!(!r.ok() && r.result.contains("pdk::ruleset"), "{r:?}");

    // simple names: Tcl 9's rule, a namespace does not write to a global
    ok("set ::plain global; namespace eval pdk {set plain mine}");
    assert_eq!(ok("set ::plain"), "global");
}
