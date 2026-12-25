// SPDX-License-Identifier: MIT
//! rMagic developer tasks.
//!
//!   cargo xtask ci        fmt --check, clippy -D warnings, tests, layering, licences, audit
//!   cargo xtask layers    only the layering check
//!   cargo xtask licences  only the licence check
//!   cargo xtask parity    build rmagic, run the corpus flows, compare with reference/expected
//!                         (or $RMG_EXPECTED)
//!   cargo xtask audit     audit status coverage, patch headers, vendor checksum
//!                         (docs/audit/README.md); `audit --strict` fails on any open row

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Layer of each crate (docs/spec/08-code-rules.md). A crate may depend only on lower layers.
const LAYERS: &[(&str, u32)] = &[
    ("rmg-sys", 0),
    ("rmg-driver", 1),
    ("rmg-core", 2),
    ("rmg-mcp", 3),
    ("rmg-ui", 4),
    ("rmagic", 5),
];

/// Same-layer dependencies that are allowed.
const SAME_LAYER_OK: &[(&str, &str)] = &[];

/// Layer from which GUI crates are allowed.
const UI_LAYER: u32 = 4;

fn root() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.parent().map(Path::to_path_buf).unwrap_or(here)
}

/// The expected outputs `parity` compares with: `reference/expected` (the committed C
/// reference), or `$RMG_EXPECTED` (a reference regenerated with C Magic on the same machine,
/// docs/plan/P7-platforms/scripts/ci_parity.sh).
fn expected_dir() -> PathBuf {
    std::env::var_os("RMG_EXPECTED")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("reference/expected"))
}

fn run(name: &str, cmd: &mut Command) -> bool {
    eprintln!("== {name}");
    match cmd.current_dir(root()).status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            eprintln!("!! {name} failed ({s})");
            false
        }
        Err(e) => {
            eprintln!("!! {name}: {e}");
            false
        }
    }
}

fn cargo() -> Command {
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

fn crate_manifests() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(root().join("crates")) {
        for e in rd.flatten() {
            let m = e.path().join("Cargo.toml");
            if m.is_file() {
                out.push(m);
            }
        }
    }
    out.sort();
    out
}

/// Tiny TOML reader: enough for `name = "..."` and the `[dependencies]` table keys.
fn package_and_deps(text: &str) -> (String, Vec<String>) {
    let mut name = String::new();
    let mut deps = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            section = l.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if section == "package" && k == "name" {
            name = v.trim().trim_matches('"').to_string();
        } else if section == "dependencies" {
            let k = k.split('.').next().unwrap_or(k);
            deps.push(k.to_string());
        }
    }
    (name, deps)
}

fn layers() -> bool {
    let table: BTreeMap<&str, u32> = LAYERS.iter().copied().collect();
    let mut ok = true;
    for m in crate_manifests() {
        let Ok(text) = fs::read_to_string(&m) else {
            continue;
        };
        let (name, deps) = package_and_deps(&text);
        let Some(&mine) = table.get(name.as_str()) else {
            eprintln!("!! layers: {name} has no layer in xtask LAYERS");
            ok = false;
            continue;
        };
        for d in deps.iter().filter(|d| d.starts_with("rmg-")) {
            let Some(&theirs) = table.get(d.as_str()) else {
                eprintln!("!! layers: {name} depends on unknown crate {d}");
                ok = false;
                continue;
            };
            let same_ok = SAME_LAYER_OK.contains(&(name.as_str(), d.as_str()));
            if theirs > mine || (theirs == mine && !same_ok) {
                eprintln!("!! layers: {name} (L{mine}) depends on {d} (L{theirs})");
                ok = false;
            }
        }
        // Nothing below the UI may use a GUI toolkit.
        if mine < UI_LAYER {
            for g in ["egui", "eframe", "winit", "tk"] {
                if deps.iter().any(|d| d == g) {
                    eprintln!("!! layers: {name} (L{mine}) uses GUI crate {g}");
                    ok = false;
                }
            }
        }
    }
    eprintln!("{}", if ok { "layers ok" } else { "layers FAILED" });
    ok
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            if p.is_dir() {
                rs_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
}

/// Licences accepted for third-party crates: permissive, compatible with distributing
/// rMagic under MIT (U1). An SPDX `OR` passes if any branch passes, `AND` needs all.
const PERMISSIVE: &[&str] = &[
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "BSL-1.0",
    "Unlicense",
    "CC0-1.0",
];

/// Reviewed exceptions: crates whose licence expression is not all-permissive but may be
/// shipped with an MIT program, with the reason. The expression must match exactly, so a
/// licence change is reviewed again.
const EXCEPTIONS: &[(&str, &str, &str)] = &[(
    "epaint_default_fonts",
    "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0",
    "egui's built-in fonts: the code is MIT/Apache; the font files (Ubuntu, Noto, Hack, emoji) are under the SIL Open Font Licence 1.1 and the Ubuntu Font Licence 1.0, which allow bundling them with software under any licence; they stay under their own licence (ship its text with binaries) and do not affect rMagic's MIT licence",
)];

/// Evaluate an SPDX licence expression against [`PERMISSIVE`]. `/` is an old spelling
/// of `OR`. Returns `None` for a malformed expression.
fn spdx_ok(expr: &str) -> Option<bool> {
    let spaced = expr
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ");
    let toks: Vec<&str> = spaced.split_whitespace().collect();
    let mut pos = 0;
    let r = spdx_or(&toks, &mut pos)?;
    (pos == toks.len()).then_some(r)
}

fn spdx_or(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut ok = spdx_and(t, pos)?;
    while t.get(*pos).is_some_and(|w| w.eq_ignore_ascii_case("OR")) {
        *pos += 1;
        ok |= spdx_and(t, pos)?;
    }
    Some(ok)
}

fn spdx_and(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut ok = spdx_atom(t, pos)?;
    while t.get(*pos).is_some_and(|w| w.eq_ignore_ascii_case("AND")) {
        *pos += 1;
        ok &= spdx_atom(t, pos)?;
    }
    Some(ok)
}

fn spdx_atom(t: &[&str], pos: &mut usize) -> Option<bool> {
    let w = *t.get(*pos)?;
    *pos += 1;
    if w == "(" {
        let r = spdx_or(t, pos)?;
        if t.get(*pos) != Some(&")") {
            return None;
        }
        *pos += 1;
        return Some(r);
    }
    if w == ")"
        || ["OR", "AND", "WITH"]
            .iter()
            .any(|k| w.eq_ignore_ascii_case(k))
    {
        return None;
    }
    let mut id = w.to_string();
    if t.get(*pos).is_some_and(|x| x.eq_ignore_ascii_case("WITH")) {
        let exc = t.get(*pos + 1)?;
        *pos += 2;
        id = format!("{id} WITH {exc}");
    }
    Some(PERMISSIVE.contains(&id.as_str()))
}

/// The cargo registry source directories (`$CARGO_HOME/registry/src/*`).
fn registry_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cargo")));
    let Some(home) = home else { return Vec::new() };
    let mut out: Vec<PathBuf> = fs::read_dir(home.join("registry/src"))
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// The `license` field of a package manifest (`[package]` table).
fn manifest_licence(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_package = l == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(v) = l.strip_prefix("license") {
            let v = v.trim_start();
            if let Some(v) = v.strip_prefix('=') {
                let v = v.trim().trim_matches('"').trim_matches('\'');
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Registry packages of Cargo.lock: (name, version).
fn lock_registry_packages() -> Vec<(String, String)> {
    let lock = fs::read_to_string(root().join("Cargo.lock")).unwrap_or_default();
    let mut out = Vec::new();
    for block in lock.split("[[package]]").skip(1) {
        if !block.contains("source = \"registry+") {
            continue;
        }
        let field = |k: &str| {
            block
                .lines()
                .find_map(|l| l.trim().strip_prefix(k))
                .map(|v| v.trim_matches('"').to_string())
                .unwrap_or_default()
        };
        out.push((field("name = "), field("version = ")));
    }
    out
}

/// Check the licence of every registry package of Cargo.lock.
fn check_registry(ok: &mut bool) {
    let pkgs = lock_registry_packages();
    let find = |dirs: &[PathBuf], name: &str, version: &str| {
        dirs.iter()
            .map(|d| d.join(format!("{name}-{version}")).join("Cargo.toml"))
            .find(|p| p.is_file())
    };
    let mut dirs = registry_dirs();
    if pkgs.iter().any(|(n, v)| find(&dirs, n, v).is_none()) {
        // sources of other platforms' crates are unpacked by `cargo fetch`
        let _ = cargo().args(["fetch", "--quiet"]).status();
        dirs = registry_dirs();
    }
    let mut counted = 0;
    for (name, version) in &pkgs {
        let Some(manifest) = find(&dirs, name, version) else {
            eprintln!("!! licences: {name} {version}: source not found in the cargo registry (run `cargo fetch`)");
            *ok = false;
            continue;
        };
        let text = fs::read_to_string(&manifest).unwrap_or_default();
        let lic = manifest_licence(&text).unwrap_or_default();
        if EXCEPTIONS.iter().any(|(n, l, _)| n == name && *l == lic) {
            counted += 1;
            continue;
        }
        match spdx_ok(&lic) {
            Some(true) => counted += 1,
            _ => {
                let shown = if lic.is_empty() {
                    "no licence field"
                } else {
                    lic.as_str()
                };
                eprintln!("!! licences: crate `{name}` {version}: `{shown}` is not permissive (review it; add an EXCEPTIONS entry with a reason if it may ship)");
                *ok = false;
            }
        }
    }
    eprintln!(
        "licences: {counted}/{} registry crates permissive",
        pkgs.len()
    );
}

fn licences() -> bool {
    let mut ok = true;
    let ws = fs::read_to_string(root().join("Cargo.toml")).unwrap_or_default();
    if !ws.contains("license = \"MIT\"") {
        eprintln!("!! licences: workspace licence is not MIT");
        ok = false;
    }
    for m in crate_manifests() {
        let text = fs::read_to_string(&m).unwrap_or_default();
        if !text.contains("license.workspace = true") {
            eprintln!(
                "!! licences: {} does not inherit the workspace licence",
                m.display()
            );
            ok = false;
        }
        // Crates take third-party dependencies from the workspace table only, so the
        // review below sees all of them.
        for line in text.lines() {
            let l = line.trim();
            if l.contains("version =") && !l.starts_with("version.workspace") {
                eprintln!(
                    "!! licences: {}: `{l}`: declare third-party crates in the workspace",
                    m.display()
                );
                ok = false;
            }
        }
    }
    // Every registry package in Cargo.lock must be permissively licensed.
    check_registry(&mut ok);
    let mut files = Vec::new();
    rs_files(&root().join("crates"), &mut files);
    rs_files(&root().join("xtask"), &mut files);
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_default();
        let head: String = text.lines().take(3).collect::<Vec<_>>().join("\n");
        if !head.contains("SPDX-License-Identifier: MIT") {
            eprintln!("!! licences: {} lacks the SPDX header", f.display());
            ok = false;
        }
    }
    eprintln!("{}", if ok { "licences ok" } else { "licences FAILED" });
    ok
}

fn ci() -> bool {
    let mut ok = true;
    ok &= run("fmt", cargo().args(["fmt", "--all", "--", "--check"]));
    ok &= run(
        "clippy",
        cargo().args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ]),
    );
    ok &= run("test", cargo().args(["test", "--workspace", "--quiet"]));
    ok &= layers();
    ok &= licences();
    ok &= audit(false);
    ok
}

/// Required header lines of every patch (docs/audit/07-patches.md).
const PATCH_HEADER: &[&str] = &["Patch:", "Why:", "Affects:", "Test:", "Upstreamable:"];

fn audit(strict: bool) -> bool {
    let r = root();
    let mut ok = true;
    // 1. status files: coverage and evidence rules
    let mut cmd = Command::new("python3");
    cmd.arg("-I")
        .arg(r.join("docs/audit/scripts/audit_status.py"))
        .arg(r.join("docs/audit"));
    if strict {
        cmd.arg("--strict");
    }
    ok &= run("audit status", &mut cmd);
    // 2. patch headers
    let mut patches: Vec<PathBuf> = fs::read_dir(r.join("patches"))
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    patches.retain(|p| p.extension().is_some_and(|x| x == "patch"));
    patches.sort();
    for p in &patches {
        let text = fs::read_to_string(p).unwrap_or_default();
        let head: Vec<&str> = text.lines().take(12).collect();
        for h in PATCH_HEADER {
            if !head.iter().any(|l| l.starts_with(h)) {
                eprintln!("!! audit: {} lacks the `{h}` header line", p.display());
                ok = false;
            }
        }
    }
    // 3. vendor/magic = ../magic-master + patches (checksum written by sync_magic.sh)
    let vendor = r.join("vendor/magic");
    if vendor.is_dir() {
        let sync = r.join("docs/plan/P0-setup/scripts/sync_magic.sh");
        ok &= run(
            "audit vendor checksum",
            Command::new("sh").arg(sync).arg("--check"),
        );
    } else {
        eprintln!(
            "audit: vendor/magic not synced yet (run docs/plan/P0-setup/scripts/sync_magic.sh)"
        );
    }
    eprintln!("{}", if ok { "audit ok" } else { "audit FAILED" });
    ok
}

/// Run the corpus flows with rmagic and compare them with `reference/expected/<variant>`
/// (docs/audit/03-flows.md).
fn parity(variant: &str) -> bool {
    let r = root();
    let scripts = r.join("docs/plan/P0-setup/scripts");
    // tcl (the product): rMagic's own runtime (docs/plan/P2-tcl/scripts/make_runtime.sh).
    // notcl (the P1 regression build): Magic installs a different system .magicrc/.initrc
    // without Tcl, so it uses the C notcl install's runtime.
    let cad = if variant == "tcl" {
        r.join("runtime")
    } else {
        r.join("target/cmagic/notcl/install/usr/local/lib")
    };
    if !cad.join("magic/sys").is_dir() {
        eprintln!(
            "!! parity: no runtime at {}; run make_runtime.sh (tcl) or build_c_magic.sh notcl",
            cad.display()
        );
        return false;
    }
    let out = r.join(format!("target/flows/rmagic-{variant}"));
    let mut build = cargo();
    build.args(["build", "--quiet", "-p", "rmagic"]);
    // the P1 build (Magic without its Tcl wrapper) goes to its own target dir, so it never
    // replaces the default (Tcl) target/debug/rmagic
    let bin = if variant == "notcl" {
        build.args(["--no-default-features", "--target-dir", "target/notcl"]);
        r.join("target/notcl/debug/rmagic")
    } else {
        r.join("target/debug/rmagic")
    };
    run("parity build", &mut build)
        && run(
            "parity run",
            Command::new("python3")
                .arg("-I")
                .arg(scripts.join("run_flows.py"))
                .arg(variant)
                .arg(&out)
                .arg("--magic")
                .arg(&bin)
                .arg("--cad-root")
                .arg(&cad),
        )
        && (variant != "tcl" || probes(&bin, &cad))
        && run(
            "parity compare",
            Command::new("python3")
                .arg("-I")
                .arg(scripts.join("refcheck.py"))
                .arg("compare")
                .arg(expected_dir().join(variant))
                .arg(&out),
        )
}

/// Run the command probes (reference/probes) with rmagic and compare them with
/// reference/expected/probes (docs/audit/02-commands.md).
fn probes(bin: &Path, cad: &Path) -> bool {
    let r = root();
    let out = r.join("target/probes");
    run(
        "probes run",
        Command::new("python3")
            .arg("-I")
            .arg(r.join("docs/plan/P3-commands/scripts/run_probes.py"))
            .arg(&out)
            .arg("--magic")
            .arg(bin)
            .arg("--cad-root")
            .arg(cad),
    ) && run(
        "probes compare",
        Command::new("python3")
            .arg("-I")
            .arg(r.join("docs/plan/P0-setup/scripts/refcheck.py"))
            .arg("compare")
            .arg(expected_dir().join("probes"))
            .arg(&out),
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let task = args.first().cloned().unwrap_or_default();
    let strict = args.iter().any(|a| a == "--strict");
    let ok = match task.as_str() {
        "ci" => ci(),
        "layers" => layers(),
        "licences" | "licenses" => licences(),
        "audit" => audit(strict),
        "parity" => parity(args.get(1).map_or("notcl", String::as_str)),
        _ => {
            eprintln!("usage: cargo xtask ci|layers|licences|audit [--strict]|parity [notcl|tcl]");
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spdx_expressions() {
        assert_eq!(spdx_ok("MIT"), Some(true));
        assert_eq!(spdx_ok("MIT OR Apache-2.0"), Some(true));
        assert_eq!(spdx_ok("MIT/Apache-2.0"), Some(true));
        assert_eq!(spdx_ok("Apache-2.0 WITH LLVM-exception OR MIT"), Some(true));
        assert_eq!(spdx_ok("(MIT OR Apache-2.0) AND Unicode-3.0"), Some(true));
        assert_eq!(spdx_ok("MPL-2.0"), Some(false));
        assert_eq!(spdx_ok("MIT AND LGPL-2.1"), Some(false));
        assert_eq!(spdx_ok("GPL-3.0 OR MIT"), Some(true));
        assert_eq!(spdx_ok("(MIT OR Apache-2.0) AND OFL-1.1"), Some(false));
        assert_eq!(spdx_ok("GPL-2.0 WITH Classpath-exception-2.0"), Some(false));
        assert_eq!(spdx_ok(""), None);
        assert_eq!(spdx_ok("(MIT"), None);
        assert_eq!(spdx_ok("MIT OR"), None);
    }

    #[test]
    fn manifest_field() {
        let t = "[package]\nname = \"x\"\nlicense = \"MIT OR Apache-2.0\"\n[dependencies]\nlicense = \"no\"\n";
        assert_eq!(manifest_licence(t).as_deref(), Some("MIT OR Apache-2.0"));
        assert_eq!(manifest_licence("[package]\nlicense-file = \"L\"\n"), None);
    }
}
