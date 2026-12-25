#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""audit_status.py - create/merge the audit status files from the inventories.

    python3 -I xtask/audit/scripts/audit_status.py xtask/audit [--strict]

For each inventory (commands, gr_hooks, tk_usage, posix, tcl_procs) keeps a
<name>.status.tsv with columns  key  status  evidence  note.
New inventory items get a `todo` row; rows whose item disappeared become `gone`;
existing statuses are kept. Prints coverage per file. With --strict, exits 1 if any row
is not closed or a closed row lacks its required evidence (rules in docs/audit/01-inventories.md).
Inventories are read from <audit>/inventory/ (commands: crates/rmg-mcp/src/commands.tsv), status files live in <audit>/status/.
"""
import os
import sys

CLOSED = {"verified", "gui-verified", "replaced", "patched", "n/a", "dropped"}
ALL = CLOSED | {"todo", "gone"}
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
COMMANDS = os.path.join(ROOT, "crates", "rmg-mcp", "src", "commands.tsv")


def rows(path):
    with open(path, encoding="utf-8") as f:
        lines = f.read().splitlines()
    head = lines[0].split("\t")
    return [dict(zip(head, l.split("\t"))) for l in lines[1:] if l.strip()]


def keys(audit, name):
    inv = rows(COMMANDS if name == "commands" else os.path.join(audit, "inventory", name + ".tsv"))
    if name == "commands":
        ks = [f"{r['client']}:{'*' if r['debug'] else ''}{r['name']}" for r in inv]
    elif name == "gr_hooks":
        ks = [r["hook"] for r in inv]
    elif name == "tk_usage":
        ks = [r["where"].rsplit(":", 1)[0] for r in inv]
    elif name == "posix":
        ks = [r["where"] for r in inv]
    else:  # tcl_procs
        ks = [f"{r['proc']}@{r['where'].rsplit(':', 1)[0]}" for r in inv]
    seen, out = set(), []
    for k in ks:
        if k not in seen:
            seen.add(k)
            out.append(k)
    return out


def probe_problems(evidence):
    """Check `probes:<client>/<name>` evidence (docs/audit/02-commands.md): OPTIONS exists,
    every line names existing probe files, every probe file is listed, and every probe has
    reference output in reference/expected/probes. Returns a list of problems."""
    out = []
    for tok in evidence.split():
        if not tok.startswith("probes:"):
            continue
        # folders of the `*name` commands are `_name`: Windows allows no `*` in file names
        rel = tok[len("probes:"):].replace("*", "_")
        d = os.path.join(ROOT, "reference", "probes", rel)
        opts = os.path.join(d, "OPTIONS")
        if not os.path.isfile(opts):
            out.append(f"{rel}: no OPTIONS file")
            continue
        listed = set()
        with open(opts, encoding="utf-8") as f:
            for n, line in enumerate(f.read().splitlines(), 1):
                if not line.strip():
                    continue
                cols = line.split("\t")
                if len(cols) < 3 or not cols[2].strip():
                    out.append(f"{rel}/OPTIONS:{n}: no probe file for `{cols[0]}`")
                    continue
                for pf in cols[2].split(","):
                    pf = pf.strip()
                    listed.add(pf)
                    if not os.path.isfile(os.path.join(d, pf)):
                        out.append(f"{rel}/OPTIONS:{n}: {pf} missing")
        for pf in sorted(x for x in os.listdir(d) if x.endswith(".tcl")):
            if pf not in listed:
                out.append(f"{rel}: {pf} not listed in OPTIONS")
            exp = os.path.join(ROOT, "reference", "expected", "probes", rel, pf[:-4], "log.txt")
            if not os.path.isfile(exp):
                out.append(f"{rel}: no reference output for {pf} (run run_probes.py)")
    return out


def evidence_ok(r):
    s, ev, note = r["status"], r.get("evidence", ""), r.get("note", "")
    if s in ("verified", "gui-verified", "replaced", "patched"):
        return bool(ev.strip())
    if s == "n/a":
        return bool(note.strip())
    if s == "dropped":
        return "approved" in note.lower()
    return True


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    audit, strict = sys.argv[1], "--strict" in sys.argv
    bad = 0
    for name in ("commands", "gr_hooks", "tk_usage", "posix", "tcl_procs"):
        path = os.path.join(audit, "status", name + ".status.tsv")
        old = {r["key"]: r for r in rows(path)} if os.path.exists(path) else {}
        new_keys = keys(audit, name)
        out = []
        for k in new_keys:
            r = old.get(k, {"key": k, "status": "todo", "evidence": "", "note": ""})
            if r["status"] == "gone":
                r["status"] = "todo"
            out.append(r)
        for k, r in old.items():
            if k not in set(new_keys):
                r["status"] = "gone"
                out.append(r)
        with open(path, "w", encoding="utf-8") as f:
            f.write("key\tstatus\tevidence\tnote\n")
            for r in out:
                f.write("\t".join(r.get(c, "") for c in ("key", "status", "evidence", "note")) + "\n")
        counts = {}
        for r in out:
            counts[r["status"]] = counts.get(r["status"], 0) + 1
            if r["status"] not in ALL:
                print(f"!! {name}: {r['key']}: unknown status {r['status']}")
                bad += 1
            elif r["status"] in CLOSED and not evidence_ok(r):
                print(f"!! {name}: {r['key']}: {r['status']} without required evidence")
                bad += 1
            elif name == "commands" and r["status"] in ("verified", "gui-verified"):
                probs = probe_problems(r.get("evidence", ""))
                if "probes:" not in r.get("evidence", ""):
                    probs.append("verified command needs `probes:<client>/<name>` evidence")
                for pr in probs:
                    print(f"!! commands: {r['key']}: {pr}")
                    bad += 1
        closed = sum(v for k, v in counts.items() if k in CLOSED)
        detail = ", ".join(f"{k} {v}" for k, v in sorted(counts.items()))
        print(f"{name}: {closed}/{len(out)} closed ({detail})")
        if strict and closed != len(out):
            bad += 1
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
