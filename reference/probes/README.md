# Command probes (docs/audit/02-commands.md)

`<client>/<name>/` holds the probes of one command from `docs/audit/inventory/commands.tsv`
(`_name` for the command `*name`: Windows allows no `*` in file names).

- `OPTIONS`: one line per option or form of the command:
  `option<TAB>sources<TAB>probe files (comma-separated)<TAB>note`.
  `sources` lists where the option was found: `usage` (the WindAddCommand string), `doc`
  (`vendor/magic/doc/html/<name>.html`), `c` (the option table in the C function). The C
  table wins; an option in one source only is still probed (or noted why not).
- `*.tcl`: probe scripts. Optional header line `# cell: <name>` (default `tut11a`); the
  `# mask: <regex>` lines (rare) mask run-specific values printed by that probe only (temp
  names, raw addresses, inode numbers); each needs a reason in OPTIONS. The
  fixture directory is a fresh copy of `vendor/magic/doc/tutcells`, tech `scmos`.
  **Each other non-comment line is one command**: the runner prints its return code and
  value (`== <command> -> {code value}`), so errors are compared too. After the last line
  `dump.tcl` prints the state; files the probe writes are collected.
- Run: `python3 -I docs/plan/P3-commands/scripts/run_probes.py <out-dir> [--magic BIN]`
  (C reference by default → `reference/expected/probes`), compare with `refcheck.py`.
