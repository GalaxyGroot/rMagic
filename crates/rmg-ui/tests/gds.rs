// SPDX-License-Identifier: MIT
//! File ▸ Write GDS and Read GDS against a real Magic: a round trip, cells with the same name,
//! missing subcells and layers the style does not know. One test: Magic starts once per process.

use rmg_core::Magic;
use rmg_ui::gds::{ReadGds, WriteGds};
use std::path::Path;

/// Choose `file` and wait until it was looked into.
fn choose(r: &mut ReadGds, m: &Magic, file: &Path) {
    let ctx = eframe::egui::Context::default();
    r.set_file(file);
    for _ in 0..200 {
        r.look(&ctx, m);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn write_and_read() {
    let dir = std::env::temp_dir().join(format!("rmagic gds {}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    // the choices are remembered in the home folder
    std::env::set_var("HOME", &dir);
    std::env::set_var("USERPROFILE", &dir);
    let m = Magic::start(&["-dnull", "-noconsole", "-T", "scmos"]).expect("start");
    let ok = |cmd: &str| {
        let r = m.eval(cmd).expect("eval");
        assert!(r.ok(), "{cmd}: {r:?}");
        r.result.trim().to_string()
    };
    let wid = ok("windownames layout")
        .split(' ')
        .next()
        .and_then(|w| w.parse().ok());
    let wid = wid.unwrap_or(0);
    let log = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    let folder = dir.to_string_lossy().replace('\\', "/");
    ok(&format!("cd {{{folder}}}"));
    ok("load leaf; box 0 0 10 10; paint metal1; load chip; box 0 0 4 4; paint poly");
    ok("box 20 0 20 0; getcell leaf; load other; box 0 0 8 8; paint metal2");

    // a cell that is not in the window, to a path with a space, over an existing file
    let file = dir.join("chip.gds");
    std::fs::write(&file, "old").expect("write");
    let mut w = WriteGds::default();
    w.show(&m);
    assert!(w.file.ends_with("other.gds"), "{}", w.file);
    w.choose(&m, "cell chip");
    w.set_file(&file);
    let t = w.write(&m, wid, ("idle", 1));
    assert!(t.starts_with("Wrote "), "{t}");
    assert_eq!(ok("cellname list window"), "other");
    assert!(!dir.join("chip.gds.part").exists());
    let gz = dir.join("chip.gds.gz");
    w.set_file(&gz);
    let t = w.write(&m, wid, ("idle", 1));
    assert!(t.starts_with("Wrote "), "{t}");
    assert_eq!(&std::fs::read(&gz).expect("read")[..2], [0x1f, 0x8b]);
    assert_eq!(ok("gds compress"), "0");
    let l = log("chip.gds.gz.log");
    assert!(l.contains("Top cell       chip\n"), "{l}");
    assert!(l.contains("Date           20"), "{l}");
    assert!(
        l.contains("DRC            not checked: another cell"),
        "{l}"
    );
    assert!(l.contains("Result:\n  Wrote "), "{l}");

    // a file that can't be written leaves an existing one alone
    w.choose(&m, "cell nosuch");
    w.set_file(&file);
    let t = w.write(&m, wid, ("idle", 1));
    assert!(t.starts_with("Not written: "), "{t}");
    assert!(std::fs::metadata(&file).expect("file").len() > 100);

    let l = log("chip.gds.log");
    assert!(l.contains("Result:\n  Not written: "), "{l}");

    // the design rule errors are in the log, by rule
    ok("load thin; box 0 0 1 20; paint metal1");
    w.show(&m);
    w.set_file(&dir.join("thin.gds"));
    w.write(&m, wid, ("idle", 1));
    let l = log("thin.gds.log");
    assert!(l.contains("DRC errors:\n"), "{l}");
    assert!(l.contains("1  First-level metal width"), "{l}");
    w.write(&m, wid, ("off", 0));
    assert!(log("thin.gds.log").contains("not checked: DRC is off"));
    // no log if it is not wanted
    w.choose(&m, "log");
    w.set_file(&dir.join("quiet.gds"));
    w.write(&m, wid, ("idle", 0));
    assert!(dir.join("quiet.gds").exists() && !dir.join("quiet.gds.log").exists());

    // the same names: keep, rename and replace
    let metal = "box 0 0 10 10; select area; lindex [what -list] 0";
    ok("load leaf; box 0 0 10 10; erase metal1; paint metal2");
    let mut r = ReadGds::default();
    r.show(&m);
    choose(&mut r, &m, &file);
    let t = r.read(&m);
    assert!(t.contains("kept 2 of yours; chip is open"), "{t}");
    ok("load leaf");
    assert_eq!(ok(metal), "metal2");
    r.choose("rename");
    let t = r.read(&m);
    assert!(
        t.starts_with("Read 2 cells, renamed 2 of yours; chip is open"),
        "{t}"
    );
    ok("load leaf");
    assert_eq!(ok(metal), "metal1");
    ok("load leaf_1");
    assert_eq!(ok(metal), "metal2");
    ok("load leaf; box 0 0 10 10; erase metal1; paint metal2");
    r.choose("replace");
    choose(&mut r, &m, &gz);
    let t = r.read(&m);
    assert!(t.starts_with("Read 2 cells; chip is open"), "{t}");
    ok("load leaf");
    assert_eq!(ok(metal), "metal1", "the old shapes are gone");
    assert_eq!(ok("list [gds unique] [gds noduplicates]"), "0 0");

    // a layer the style does not know: metal1 (49 in scmos) becomes 250
    let mut bytes = std::fs::read(&file).expect("read");
    let mut changed = 0;
    for i in 0..bytes.len() - 6 {
        if bytes[i..i + 4] == [0, 6, 0x0d, 2] {
            bytes[i + 5] = 250;
            changed += 1;
        }
    }
    assert!(changed > 0);
    let odd = dir.join("odd.gds");
    std::fs::write(&odd, bytes).expect("write");
    choose(&mut r, &m, &odd);
    let t = r.read(&m);
    assert!(t.contains("chip is open, 1 warning"), "{t}");
    let l = log("odd.gds.read.log");
    assert!(l.contains("Same names     replace mine\n"), "{l}");
    assert!(l.contains("layer=250"), "{l}");

    // a subcell that can't be found: written all the same, and not in the file
    std::fs::write(
        dir.join("holed.mag"),
        "magic\ntech scmos\ntimestamp 1\n<< metal1 >>\nrect 0 0 5 5\nuse gone gone_0\n\
         timestamp 1\ntransform 1 0 9 0 1 9\nbox 0 0 5 5\n<< end >>\n",
    )
    .expect("write");
    ok("load holed");
    w.show(&m);
    let hole = dir.join("holed.gds");
    w.set_file(&hole);
    let t = w.write(&m, wid, ("idle", 1));
    assert!(t.starts_with("Wrote "), "{t}");
    assert_eq!(ok("gds undefined"), "0");

    drop(m);
    let _ = std::fs::remove_dir_all(&dir);
}
