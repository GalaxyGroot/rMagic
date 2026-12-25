#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""make_corpus.py - list the reference corpus cells (the .mag files shipped with Magic).

    python3 -I docs/plan/P0-setup/scripts/make_corpus.py vendor/magic reference/corpus/cells.tsv

Columns: dir (relative to vendor/magic), cell, tech. The cells stay in vendor/magic; the
runner copies a cell's whole directory into a scratch dir so subcells are found.
"""
import os
import sys

src, out = sys.argv[1], sys.argv[2]
rows = []
for base in ("scmos/examples", "doc/tutcells"):
    for d, _, fs in os.walk(os.path.join(src, base)):
        for f in sorted(fs):
            if f.endswith(".mag"):
                with open(os.path.join(d, f), encoding="latin-1") as fh:
                    lines = fh.read().splitlines()
                tech = next((l.split()[1] for l in lines[:3] if l.startswith("tech ")), "")
                rows.append((os.path.relpath(d, src), f[:-4], tech))
rows.sort()
with open(out, "w", encoding="utf-8") as fh:
    fh.write("dir\tcell\ttech\n")
    for r in rows:
        fh.write("\t".join(r) + "\n")
print(f"{out}: {len(rows)} cells")
