# rMagic guide

The short introduction is in the [README](../README.md).

Magic VLSI 8.3.717 on macOS, Windows and Linux **without X11, Tk or XQuartz**: Magic's own C
core and Tcl scripts, driven by a Rust wrapper and a native Rust (egui) front end.

Status: early development. Used mostly on macOS; the Linux and Windows builds are new.

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH   # Homebrew rustup
cargo xtask ci                                    # fmt, clippy, tests, layering, licences, audit
cargo xtask audit                                 # audit coverage (docs/audit)
sh docs/plan/P7-platforms/scripts/ci_parity.sh    # C Magic vs rMagic outputs, identical
```

| Path | What |
|---|---|
| `docs/` | audit inventories, status and scripts (`cargo xtask ci`); parity scripts |
| `crates/` | `rmg-sys` (C build + FFI), `rmg-driver`, `rmg-core`, `rmg-mcp`, `rmg-ui`, `rmagic` |
| `patches/` | changes to Magic's C code, applied to `vendor/magic` |
| `reference/` | corpus list, flows, command probes and C Magic's output for the probes |
| `vendor/magic` | Magic 8.3.717 with `patches/` applied (checksum in `vendor/magic.sha256`) |
| `runtime/` | Magic's runtime files (system .magicrc, styles, fonts) |

## Installation

Release packages (macOS app, Linux archive, Windows zip) are built by the GitHub workflow `release` when a version tag `v<version>` is pushed; they contain Tcl and need nothing installed. On macOS and Linux the README's one-line command installs them. rMagic contains Magic's C
code and scripts: Magic itself is not installed. It needs only Tcl 9 (the language Magic's
scripts run in) and, to build, Rust 1.85 or newer and a C compiler.

| System | Status |
|---|---|
| macOS (Apple silicon) | works |
| Linux | builds and passes the tests (x86_64); the window is little tested |
| Windows | builds (MinGW-w64); batch mode and MCP work; the window is little tested |

macOS:

```sh
sh docs/plan/P7-platforms/scripts/build_tcl.sh ~/tcl9   # Tcl 9.0 (Homebrew's is now 9.1)
export TCL_PREFIX=~/tcl9
cargo build --release -p rmagic
target/release/rmagic -T scmos                        # or: rmagic -rcfile <pdk>.magicrc
```

Linux: a C compiler, zlib and Tcl 9 (the distribution's `tcl9.0-dev`
where it exists, else `sh docs/plan/P7-platforms/scripts/build_tcl.sh ~/tcl9` and
`export TCL_PREFIX=~/tcl9`), then `cargo build --release -p rmagic`.

To install elsewhere, copy `target/release/rmagic` to a `bin/` folder and `runtime/magic` to
`../share/rmagic/magic` next to it (or set `CAD_ROOT` to a folder holding `magic/`).

## Command-line help

`rmagic help` lists the options and topics; `rmagic help <topic>` (`gui`, `batch`, `mcp`,
`mcp-attach`, ...) shows a topic's options and examples. A cell called `help` opens with
`rmagic help.mag`.

## MCP (Claude Code and other MCP clients)

`rmg-mcp` serves Magic over MCP with six tools: `eval_tcl`, `search_commands`, `describe_command`,
`list_windows`, `render` (a PNG of a window) and `export` (a window as SVG, PDF or EPS, also
in the GUI as File ▸ Export Window…). It uses no third-party crates.

```sh
claude mcp add rmagic -- /path/to/rmagic --mcp           # its own off-screen rMagic (stdio)
claude mcp add rmagic -- /path/to/rmagic --mcp-attach    # the rMagic window you have open
```

`--mcp-attach` needs File ▸ MCP Server ▸ Start in that window first. The server listens on
127.0.0.1 only, on a port the system picks. A client must first send a random token, which is
kept in `~/.rmagic/mcp/rmagic-<pid>.json` (readable by the user only; deleted when the server
stops). Magic's `socketcmd.tcl` (no authentication) is not used.

## PDKs

Start rMagic with the PDK's start-up file, as Magic:

```sh
rmagic -rcfile $PDK_ROOT/ihp-sg13g2/libs.tech/magic/ihp-sg13g2.magicrc
```

The PDK's Devices menu, its additions to Magic's menus and its device dialogs are native.
Checked with the IHP SG13G2 Open PDK: every device generator makes the same cells as C Magic
Its device scripts were written for Tcl 8; on Tcl 9 they draw empty
cells in C Magic, and rMagic's GUI makes them work.

## Key bindings

Options ▸ Key Bindings lists Magic's key and mouse bindings per tool (box, wiring, nettool,
pick), and sets, removes or resets them; a key can be named by pressing it, and a menu
command can be given a key. Changes are saved in `~/.rmagic/keybindings.tcl` and applied
when rMagic starts.

## Licences

- Rust code: MIT (`LICENSE`).
- Magic (`vendor/magic`, `patches/`): UC Berkeley notice, SPDX `HPND-UC-export-US` (`LICENSE-magic`).
- Tcl: BSD-style (`LICENSE-tcl`, added when Tcl is bundled).
- IHP Open PDK (`reference/IHP-Open-PDK-main`, test data only, not distributed): Apache-2.0.

Third-party Rust crates are permissive only; `cargo xtask licences` checks every crate in
`Cargo.lock`. Reviewed crates: `cc` (MIT OR Apache-2.0, build only); `eframe`/`egui` (MIT OR Apache-2.0, the GUI); `muda` (Apache-2.0 OR MIT, the macOS menu bar); `objc2`, `objc2-app-kit` (MIT, macOS window behaviour).
