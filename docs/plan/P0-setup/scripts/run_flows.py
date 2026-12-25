#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""run_flows.py - run a flow over every corpus cell with a Magic binary, collect outputs.

    python3 -I docs/plan/P0-setup/scripts/run_flows.py <notcl|tcl> <out-dir> [options]

Options:
  --magic PATH      binary to run (default: the native C reference built by build_c_magic.sh,
                    target/cmagic/<variant>/install/usr/local/bin/magic). For rMagic pass
                    target/debug/rmagic: it takes the same command line.
  --cad-root PATH   CAD_ROOT for the run (default: the C reference's lib dir)
  --cells A,B       only these cells (names from reference/corpus/cells.tsv)
  --jobs N          parallel cells (default 4)

For each cell the cell's directory is copied from vendor/magic into a scratch dir, the
flow (reference/flows/notcl.cmd on stdin, or reference/flows/tcl.tcl as a script) runs
there, and every file that is new or changed, plus log.txt (exit code, stdout+stderr),
is copied to <out-dir>/<dir with / as __>/<cell>/.
Compare two out-dirs with refcheck.py.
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


def opt(args, name, default):
    if name in args:
        i = args.index(name)
        return args[i + 1]
    return default


def cells():
    with open(os.path.join(ROOT, "reference/corpus/cells.tsv"), encoding="utf-8") as f:
        lines = f.read().splitlines()[1:]
    return [tuple(l.split("\t")) for l in lines if l.strip()]


def run_cell(variant, magic, cad_root, out, d, cell, tech):
    src = os.path.join(ROOT, "vendor/magic", d)
    dest = os.path.join(out, d.replace("/", "__"), cell)
    with tempfile.TemporaryDirectory(prefix="rmg-flow-") as tmp:
        work = os.path.join(tmp, "work")
        shutil.copytree(src, work)
        env = dict(os.environ, CAD_ROOT=cad_root, HOME=tmp)
        flow_dir = os.path.join(ROOT, "reference/flows")
        if variant == "notcl":
            with open(os.path.join(flow_dir, "notcl.cmd"), encoding="utf-8") as f:
                script = f.read().replace("@CELL@", cell)
            cmd = [magic, "-dnull", "-T", tech]
            stdin = script
        else:
            with open(os.path.join(flow_dir, "tcl.tcl"), encoding="utf-8") as f:
                script = f.read().replace("@CELL@", cell)
            sp = os.path.join(tmp, "flow.tcl")
            with open(sp, "w", encoding="utf-8") as f:
                f.write(script)
            cmd = [magic, "-dnull", "-noconsole", "-T", tech, sp]
            stdin = ""
        try:
            p = subprocess.run(cmd, cwd=work, env=env, input=stdin, capture_output=True,
                               text=True, errors="replace", timeout=300)
            code, log = p.returncode, p.stdout + p.stderr
        except subprocess.TimeoutExpired as e:
            code, log = "timeout", (e.stdout or "") if isinstance(e.stdout, str) else ""
        os.makedirs(dest, exist_ok=True)
        log = log.replace(tmp, "<TMP>").replace(cad_root, "<CAD_ROOT>").replace(ROOT, "<ROOT>")
        with open(os.path.join(dest, "log.txt"), "w", encoding="utf-8") as f:
            f.write(f"exit: {code}\n{log}")
        for dirpath, _, files in os.walk(work):
            for fn in files:
                p_new = os.path.join(dirpath, fn)
                rel = os.path.relpath(p_new, work)
                p_old = os.path.join(src, rel)
                if not os.path.exists(p_old) or not filecmp.cmp(p_old, p_new, shallow=False):
                    t = os.path.join(dest, rel)
                    os.makedirs(os.path.dirname(t), exist_ok=True)
                    shutil.copy2(p_new, t)
    return f"{d}/{cell}: exit {code}"


def main():
    a = sys.argv[1:]
    if len(a) < 2 or a[0] not in ("notcl", "tcl"):
        sys.exit(__doc__)
    variant, out = a[0], os.path.abspath(a[1])
    inst = os.path.join(ROOT, "target/cmagic", variant, "install/usr/local")
    magic = os.path.abspath(opt(a, "--magic", os.path.join(inst, "bin/magic")))
    cad_root = os.path.abspath(opt(a, "--cad-root", os.path.join(inst, "lib")))
    only = opt(a, "--cells", "")
    jobs = int(opt(a, "--jobs", "4"))
    todo = [c for c in cells() if not only or c[1] in only.split(",")]
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    bad = 0
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        futs = [ex.submit(run_cell, variant, magic, cad_root, out, *c) for c in todo]
        for f in futs:
            r = f.result()
            if not r.endswith("exit 0"):
                bad += 1
                print(r)
    print(f"{len(todo)} cells, {bad} with non-zero exit -> {out}")


if __name__ == "__main__":
    main()
