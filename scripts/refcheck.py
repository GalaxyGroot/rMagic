#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""refcheck.py - compare two flow output trees (C reference vs rMagic, or two runs).

    python3 -I scripts/refcheck.py compare <expected> <actual> [--max N]
    python3 -I scripts/refcheck.py gds <file.gds>     dump GDS records

Only things that legitimately change between runs are normalized (docs/audit/02-commands.md):
  .mag .ext        `timestamp N` lines
  .cif             the `( @@date : ... );` and `( @@compiled : ... );` (build date) comments
  .gds .gds2 .strm .gds.gz  the 12 date words of BGNLIB and BGNSTR records (record by
                   record; .gz is decompressed first)
  log.txt          `Compiled on <date>`, memory addresses (0x... with 6+ hex digits),
                   temporary file names (/tmp/magic...XXXXXX), line numbers in .tech files
  all text         `# Date: ...` header lines (logcommands); floating-point numbers to 6 significant digits (only where they differ)
Per-probe masks: regexes in a masks.txt next to the expected file (written by run_probes.py
from `# mask:` probe lines) apply to that directory only.
Exit 0 when every file matches, 1 otherwise. Missing or extra files are differences.
"""
import gzip
import os
import re
import struct
import sys

GDS_NAMES = {0x00: "HEADER", 0x01: "BGNLIB", 0x02: "LIBNAME", 0x03: "UNITS", 0x04: "ENDLIB",
             0x05: "BGNSTR", 0x06: "STRNAME", 0x07: "ENDSTR", 0x08: "BOUNDARY", 0x09: "PATH",
             0x0A: "SREF", 0x0B: "AREF", 0x0C: "TEXT", 0x0D: "LAYER", 0x0E: "DATATYPE",
             0x0F: "WIDTH", 0x10: "XY", 0x11: "ENDEL", 0x12: "SNAME", 0x13: "COLROW",
             0x16: "TEXTTYPE", 0x17: "PRESENTATION", 0x19: "STRING", 0x1A: "STRANS",
             0x1B: "MAG", 0x1C: "ANGLE", 0x21: "PATHTYPE", 0x2A: "PROPATTR", 0x2B: "PROPVALUE",
             0x2D: "BOX", 0x2E: "BOXTYPE"}


def gds_records(data):
    """[(name, payload bytes)]; BGNLIB/BGNSTR dates zeroed. Raises ValueError if malformed."""
    out, i = [], 0
    while i + 4 <= len(data):
        n, rt, dt = struct.unpack(">HBB", data[i:i + 4])
        if n < 4 or i + n > len(data):
            raise ValueError(f"bad record at byte {i}")
        payload = data[i + 4:i + n]
        if rt in (0x01, 0x05):
            payload = b"\0" * len(payload)
        out.append((GDS_NAMES.get(rt, f"0x{rt:02x}"), dt, payload))
        i += n
        if rt == 0x04:
            break
    return out


FLOAT = re.compile(r"[-+]?(?:\d+\.\d*|\.\d+)(?:[eE][-+]?\d+)?|[-+]?\d+[eE][-+]?\d+")


def norm_text(name, text):
    # date headers written by Magic into text output (e.g. logcommands: "# Date: ...")
    text = re.sub(r"(?m)^# Date: .*$", "# Date: <DATE>", text)
    if name.endswith((".mag", ".ext")):
        text = re.sub(r"(?m)^timestamp \d+$", "timestamp 0", text)
    if name.endswith(".cif"):
        text = re.sub(r"\( @@date : [^)]*\);", "( @@date : 0 );", text)
        text = re.sub(r"\( @@compiled : [^)]*\);", "( @@compiled : 0 );", text)
    if name == "log.txt":
        text = re.sub(r"Compiled on [^.\n]*\.", "Compiled on <DATE>.", text)
        # memory addresses (e.g. `undo print`) differ between any two runs
        text = re.sub(r"0x[0-9a-fA-F]{6,16}", "0xADDR", text)
        # times (*psearch, *tsearch, *redisplay) depend on how busy the machine is
        text = re.sub(r"\d+:\d\d(\.\d)?u \d+:\d\d(\.\d)?s", "<TIME>", text)
        text = re.sub(r"-?\d+ (us/(?:search|tile|l\*\*2)|uS(?:/rectangle)?|rects/sec)\b|"
                      r"-?\d+ (us/l\*\*2)", "<TIME>", text)
        # blank lines in the generated tech files depend on the system's preprocessor
        text = re.sub(r"(\.tech: line )\d+", r"\1N", text)
        # temporary file names (mkstemp), e.g. plot versatec's spool file
        text = re.sub(r"/tmp/magic\w*?[A-Za-z0-9]{6}\b", "/tmp/magicTMP", text)
    return text


def floats_close(a, b):
    """Lines equal after rounding every float to 6 significant digits."""
    r = lambda s: FLOAT.sub(lambda m: f"{float(m.group(0)):.6g}", s)
    return r(a) == r(b)


def compare_file(exp, act, name):
    with open(exp, "rb") as f:
        e = f.read()
    with open(act, "rb") as f:
        a = f.read()
    if e == a:
        return None
    if name.endswith((".gds", ".gds2", ".strm", ".gds.gz")):
        try:
            # decompress only real gzip data (drops gzip's own mtime); Magic may write
            # plain GDS to a .gz name
            e = gzip.decompress(e) if e[:2] == b"\x1f\x8b" else e
            a = gzip.decompress(a) if a[:2] == b"\x1f\x8b" else a
            re_, ra = gds_records(e), gds_records(a)
        except ValueError as err:
            return f"GDS parse error: {err}"
        if re_ == ra:
            return None
        for k, (x, y) in enumerate(zip(re_, ra)):
            if x != y:
                o = next((j for j in range(min(len(x[2]), len(y[2]))) if x[2][j] != y[2][j]), 0)
                o -= o % 4
                return (f"GDS record {k} ({x[0]}/{y[0]}) byte {o}: expected "
                        f"{x[2][o:o + 8].hex()} got {y[2][o:o + 8].hex()}")
        return f"GDS record count {len(re_)} vs {len(ra)}"
    te = norm_text(name, e.decode("latin-1"))
    ta = norm_text(name, a.decode("latin-1"))
    # per-probe masks (reference/probes/README.md): regexes listed in masks.txt next to
    # the expected file, e.g. run-specific temp names or addresses printed by one command
    mfile = os.path.join(os.path.dirname(exp), "masks.txt")
    if name != "masks.txt" and os.path.isfile(mfile):
        for rx in open(mfile, encoding="utf-8").read().splitlines():
            if rx.strip():
                te, ta = re.sub(rx, "<MASKED>", te), re.sub(rx, "<MASKED>", ta)
    if te == ta:
        return None
    le, la = te.splitlines(), ta.splitlines()
    for k in range(max(len(le), len(la))):
        x = le[k] if k < len(le) else "<EOF>"
        y = la[k] if k < len(la) else "<EOF>"
        if x != y and not floats_close(x, y):
            return f"line {k + 1}: expected {x!r} got {y!r}"
    return None


def files(root):
    out = set()
    for d, _, fs in os.walk(root):
        for f in fs:
            out.add(os.path.relpath(os.path.join(d, f), root))
    return out


def compare(exp, act, maxn):
    fe, fa = files(exp), files(act)
    diffs = [f"missing: {p}" for p in sorted(fe - fa)] + [f"extra: {p}" for p in sorted(fa - fe)]
    for p in sorted(fe & fa):
        r = compare_file(os.path.join(exp, p), os.path.join(act, p), os.path.basename(p))
        if r:
            diffs.append(f"differs: {p}: {r}")
    for d in diffs[:maxn]:
        print(d)
    if len(diffs) > maxn:
        print(f"... {len(diffs) - maxn} more")
    same = len(fe & fa) - sum(1 for d in diffs if d.startswith("differs"))
    print(f"refcheck: {same}/{len(fe | fa)} files identical, {len(diffs)} differences")
    return not diffs


def main():
    a = sys.argv[1:]
    if len(a) >= 3 and a[0] == "compare":
        maxn = int(a[a.index("--max") + 1]) if "--max" in a else 50
        sys.exit(0 if compare(a[1], a[2], maxn) else 1)
    if len(a) == 2 and a[0] == "gds":
        with open(a[1], "rb") as f:
            for name, dt, p in gds_records(f.read()):
                print(name, dt, p.hex())
        return
    sys.exit(__doc__)


if __name__ == "__main__":
    main()
