#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""set_status.py - set one row of an audit status file.

    python3 -I xtask/audit/scripts/set_status.py <inventory> <key> <status> <evidence> [note]

e.g. set_status.py commands DBW:paint verified probes:DBW/paint "cursor form: GUI test P5-8"
Then run audit_status.py (or `cargo xtask audit`): it checks the evidence rules.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
if len(sys.argv) < 5:
    sys.exit(__doc__)
inv, key, status, evidence = sys.argv[1:5]
note = sys.argv[5] if len(sys.argv) > 5 else ""
path = os.path.join(HERE, "..", "status", inv + ".status.tsv")
lines = open(path, encoding="utf-8").read().splitlines()
for i, l in enumerate(lines):
    if l.split("\t")[0] == key:
        lines[i] = "\t".join([key, status, evidence, note])
        break
else:
    sys.exit(f"!! {key} not in {inv}.status.tsv")
open(path, "w", encoding="utf-8").write("\n".join(lines) + "\n")
print(f"{inv}: {key} -> {status}")
