#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""run_probes.py - run command probes (reference/probes/<client>/<name>/*.tcl) headless.

    python3 -I docs/plan/P3-commands/scripts/run_probes.py <out-dir> [options]

Options:
  --magic PATH      binary (default: native C reference target/cmagic/tcl/.../bin/magic;
                    for rMagic pass target/debug/rmagic)
  --cad-root PATH   CAD_ROOT (default: the C reference's lib dir; rMagic: runtime)
  --only A/B,C/D    only these commands (client/name)
  --jobs N          parallel probes (default 6)

Each probe runs in a fresh copy of vendor/magic/doc/tutcells with tech scmos: the
`# cell:` cell (default tut11a) is loaded, `# mask: <regex>` lines are written
to masks.txt (refcheck masks those matches in this probe's output only), every other non-comment line runs as one
command with its return code and value printed (`== <cmd> -> {code value}`), then
reference/probes/dump.tcl prints the state. log.txt and every new or changed file go to
<out-dir>/<client>/<name>/<probe>/. Compare with refcheck.py. Format: reference/probes/README.md.
"""
import concurrent.futures
import filecmp
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
PROBES = os.path.join(ROOT, "reference", "probes")
FIXTURE = os.path.join(ROOT, "vendor", "magic", "doc", "tutcells")


def opt(a, name, default):
    return a[a.index(name) + 1] if name in a else default


def tcl_quote(s):
    """Quote a string as one Tcl word (braces, with backslash-escaped braces inside)."""
    return "{" + s.replace("\\", "\\\\").replace("{", "\\{").replace("}", "\\}") + "}"


def build_script(probe_path):
    cell = "tut11a"
    body = []
    with open(probe_path, encoding="utf-8") as f:
        for line in f.read().splitlines():
            s = line.strip()
            if s.startswith("# cell:"):
                cell = s.split(":", 1)[1].strip()
            elif s and not s.startswith("#"):
                body.append(s)
    out = [f"load {cell}"]
    for cmd in body:
        # pass the line hex-encoded so it reaches Tcl byte for byte (no quoting issues
        # with braces, brackets, backslashes or quotes), then echo and evaluate it
        h = cmd.encode("utf-8").hex()
        out.append(f"set ::rmg_c [encoding convertfrom utf-8 [binary format H* {h}]]")
        out.append('puts "== [list $::rmg_c] -> [list [catch {uplevel #0 $::rmg_c} ::rmg_r] $::rmg_r]"')
    out.append(f"source {tcl_quote(os.path.join(PROBES, 'dump.tcl'))}")
    out.append("quit -noprompt")
    return "\n".join(out) + "\n"


def run_probe(magic, cad_root, out, cmd_dir, probe):
    rel = os.path.relpath(cmd_dir, PROBES)
    name = probe[:-4]
    dest = os.path.join(out, rel, name)
    with tempfile.TemporaryDirectory(prefix="rmg-probe-") as tmp:
        work = os.path.join(tmp, "work")
        shutil.copytree(FIXTURE, work)
        script = os.path.join(tmp, "probe.tcl")
        with open(script, "w", encoding="utf-8") as f:
            f.write(build_script(os.path.join(cmd_dir, probe)))
        env = dict(os.environ, CAD_ROOT=cad_root, HOME=tmp)
        try:
            p = subprocess.run([magic, "-dnull", "-noconsole", "-T", "scmos", script], cwd=work,
                               env=env, input="", capture_output=True, text=True,
                               errors="replace", timeout=120)
            code, log = p.returncode, p.stdout + p.stderr
        except subprocess.TimeoutExpired:
            code, log = "timeout", ""
        log = log.replace(tmp, "<TMP>").replace(cad_root, "<CAD_ROOT>").replace(ROOT, "<ROOT>")
        os.makedirs(dest, exist_ok=True)
        with open(os.path.join(dest, "log.txt"), "w", encoding="utf-8") as f:
            f.write(f"exit: {code}\n{log}")
        masks = [l.split(":", 1)[1].strip() for l in open(os.path.join(cmd_dir, probe), encoding="utf-8")
                 if l.startswith("# mask:")]
        if masks:
            with open(os.path.join(dest, "masks.txt"), "w", encoding="utf-8") as f:
                f.write("\n".join(masks) + "\n")
        for dirpath, _, files in os.walk(work):
            for fn in files:
                pn = os.path.join(dirpath, fn)
                r = os.path.relpath(pn, work)
                po = os.path.join(FIXTURE, r)
                if not os.path.exists(po) or not filecmp.cmp(po, pn, shallow=False):
                    t = os.path.join(dest, r)
                    os.makedirs(os.path.dirname(t), exist_ok=True)
                    shutil.copy2(pn, t)
    return f"{rel}/{name}", code


def main():
    a = sys.argv[1:]
    if not a or a[0].startswith("-"):
        sys.exit(__doc__)
    out = os.path.abspath(a[0])
    inst = os.path.join(ROOT, "target/cmagic/tcl/install/usr/local")
    magic = os.path.abspath(opt(a, "--magic", os.path.join(inst, "bin/magic")))
    cad_root = os.path.abspath(opt(a, "--cad-root", os.path.join(inst, "lib")))
    only = [x for x in opt(a, "--only", "").split(",") if x]
    jobs = int(opt(a, "--jobs", "6"))
    todo = []
    for client in sorted(os.listdir(PROBES)):
        cdir = os.path.join(PROBES, client)
        if not os.path.isdir(cdir):
            continue
        for name in sorted(os.listdir(cdir)):
            d = os.path.join(cdir, name)
            if only and f"{client}/{name}" not in only:
                continue
            for p in sorted(os.listdir(d)) if os.path.isdir(d) else []:
                if p.endswith(".tcl"):
                    todo.append((d, p))
    if only:
        for o in only:
            shutil.rmtree(os.path.join(out, o), ignore_errors=True)
    else:
        shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out, exist_ok=True)
    bad = []
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        for name, code in ex.map(lambda t: run_probe(magic, cad_root, out, *t), todo):
            if code != 0:
                bad.append(f"{name}: exit {code}")
    for b in bad:
        print(b)
    print(f"{len(todo)} probes, {len(bad)} with non-zero exit -> {out}")


if __name__ == "__main__":
    main()
