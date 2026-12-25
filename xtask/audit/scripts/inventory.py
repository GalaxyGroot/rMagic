#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""inventory.py - build the rMagic audit inventories from the Magic C/Tcl sources.

    python3 -I xtask/audit/scripts/inventory.py <magic source> xtask/audit/inventory

Writes (all TSV, one row per item, columns documented in the header row):
  commands.tsv   every WindAddCommand: client, name, debug(*), usage, C function, file:line
                 (goes to crates/rmg-mcp/src/, where the MCP server uses it)
  gr_hooks.tsv   every graphics driver hook (gr*Ptr / Gr*Ptr) and what grNull.c/grTCairo set it to
  tk_usage.tsv   every Tcl script line that uses Tk (widgets, wm, bind, winfo, ...)
  posix.tsv      every C line using a POSIX-only API (fork/exec/signals/termios/pwd/...)
  tcl_procs.tsv  every proc defined in tcltk/*.tcl (name, file:line)
The audit status of each row is kept separately in xtask/audit/status/*.status.tsv, so re-running
this script after an upstream update shows what is new.
"""
import os
import re
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
COMMANDS = os.path.join(ROOT, "crates", "rmg-mcp", "src", "commands.tsv")


def read(path):
    with open(path, encoding="latin-1") as f:
        return f.read()


def c_files(root):
    for d, _, fs in os.walk(root):
        for f in sorted(fs):
            if f.endswith(".c"):
                yield os.path.join(d, f)


def rel(root, p):
    return os.path.relpath(p, root)


def commands(root):
    rows = []
    pat = re.compile(r'WindAddCommand\s*\(\s*(\w+)\s*,\s*((?:"(?:[^"\\]|\\.)*"\s*)+),\s*(\w+)', re.S)
    for p in c_files(root):
        text = read(p)
        for m in pat.finditer(text):
            client = m.group(1).replace("clientID", "").replace("ClientID", "")
            s = "".join(re.findall(r'"((?:[^"\\]|\\.)*)"', m.group(2), re.S))
            s = s.replace("\\\n", " ")
            s = s.replace("\\t", "\t").replace("\\n", " ")
            debug = s.startswith("*")
            s = s.lstrip("*")
            name = re.split(r"[\s\[]", s, maxsplit=1)[0]
            usage = re.sub(r"\s+", " ", s).strip()
            line = text.count("\n", 0, m.start()) + 1
            rows.append((client, name, "debug" if debug else "", usage, m.group(3), f"{rel(root, p)}:{line}"))
    return rows


def gr_hooks(root):
    hdrs = [os.path.join(root, "graphics", h) for h in ("graphics.h", "graphicsInt.h")]
    names = []
    for h in hdrs:
        for m in re.finditer(r"extern\s+[\w\s\*]*\(\s*\*\s*([gG]r\w+Ptr)\s*\)", read(h)):
            names.append((m.group(1), os.path.basename(h)))
    impl = {}
    for drv in ("grNull.c", "grTCairo1.c", "grTOGL1.c", "grTk1.c"):
        p = os.path.join(root, "graphics", drv)
        if os.path.exists(p):
            for m in re.finditer(r"\b([gG]r\w+Ptr)\s*=\s*(\w+)\s*;", read(p)):
                impl.setdefault(m.group(1), {})[drv] = m.group(2)
    rows = []
    for n, h in names:
        d = impl.get(n, {})
        rows.append((n, h, d.get("grNull.c", ""), d.get("grTCairo1.c", ""), d.get("grTOGL1.c", "")))
    return rows


TK = re.compile(
    r"\b(toplevel|frame|button|label|entry|text|canvas|scrollbar|menu|menubutton|"
    r"checkbutton|radiobutton|listbox|scale|spinbox|panedwindow|labelframe|ttk::\w+|"
    r"wm|winfo|bind|grid|pack|place|focus|grab|tk_\w+|tkwait|tk|image|font|"
    r"bell|clipboard|selection|option|destroy|raise|lower|event)\b(?=\s|$)"
)


def tk_usage(root):
    rows = []
    for d in ("tcltk", "scmos"):
        base = os.path.join(root, d)
        for dd, _, fs in os.walk(base):
            for f in sorted(fs):
                if not (f.endswith(".tcl") or f.endswith(".tcl.in")):
                    continue
                p = os.path.join(dd, f)
                for i, line in enumerate(read(p).splitlines(), 1):
                    s = line.strip()
                    if not s or s.startswith("#"):
                        continue
                    words = set(m.group(1) for m in TK.finditer(s) if s.startswith(m.group(1)) or ("[" + m.group(1)) in s or (" " + m.group(1) + " ") in (" " + s + " "))
                    if words & {"toplevel", "frame", "button", "label", "entry", "canvas", "menu",
                                "menubutton", "checkbutton", "radiobutton", "listbox", "scale",
                                "scrollbar", "wm", "winfo", "bind", "grid", "pack", "place",
                                "tkwait", "destroy", "spinbox", "labelframe", "panedwindow"} or any(w.startswith(("tk_", "ttk::")) for w in words):
                        rows.append((rel(root, p) + f":{i}", ",".join(sorted(words)), s[:120]))
    return rows


POSIX = re.compile(
    r"\b(v?fork|exec[lv]p?e?|popen|pclose|waitpid|wait|kill|signal|sigaction|sigvec|"
    r"sigsetmask|sigblock|alarm|setitimer|termios|tcgetattr|tcsetattr|ioctl|sgtty|"
    r"getpwnam|getpwuid|getuid|geteuid|pipe|dup2|fcntl|flock|lockf|select|readlink|symlink|"
    r"mkstemp|realpath|dlopen|gethostname|usleep)\s*\("
)


def posix(root):
    rows = []
    skip = ("graphics/grX11", "graphics/grOGL", "graphics/X11", "graphics/grTk", "graphics/grTOGL",
            "graphics/grTCairo", "graphics/W3D", "lisp/", "oa/")
    for p in c_files(root):
        r = rel(root, p)
        if r.startswith(skip):
            continue
        for i, line in enumerate(read(p).splitlines(), 1):
            m = POSIX.search(line)
            if m and not line.lstrip().startswith(("*", "/*", "//")):
                rows.append((f"{r}:{i}", m.group(1), line.strip()[:120]))
    return rows


def tcl_procs(root):
    rows = []
    base = os.path.join(root, "tcltk")
    for f in sorted(os.listdir(base)):
        if f.endswith(".tcl") or f.endswith(".tcl.in"):
            p = os.path.join(base, f)
            for i, line in enumerate(read(p).splitlines(), 1):
                m = re.match(r"\s*proc\s+(\S+)", line)
                if m:
                    rows.append((m.group(1), f"tcltk/{f}:{i}"))
    return rows


def write(path, header, rows):
    with open(path, "w", encoding="utf-8") as f:
        f.write("\t".join(header) + "\n")
        for r in rows:
            f.write("\t".join(str(c).replace("\t", " ") for c in r) + "\n")
    print(f"{os.path.basename(path)}: {len(rows)} rows")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    root, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    write(COMMANDS, ("client", "name", "debug", "usage", "function", "where"), commands(root))
    write(os.path.join(out, "gr_hooks.tsv"), ("hook", "header", "grNull", "grTCairo", "grTOGL"), gr_hooks(root))
    write(os.path.join(out, "tk_usage.tsv"), ("where", "tk_words", "line"), tk_usage(root))
    write(os.path.join(out, "posix.tsv"), ("where", "api", "line"), posix(root))
    write(os.path.join(out, "tcl_procs.tsv"), ("proc", "where"), tcl_procs(root))


if __name__ == "__main__":
    main()
