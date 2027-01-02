# rMagic guide

The short introduction is in the [README](../README.md).

Magic VLSI 8.3.717 on macOS, Windows and Linux **without X11, Tk or XQuartz**: Magic's own C
core and Tcl scripts, driven by a Rust wrapper and a native Rust (egui) front end.

Status: early development. Used mostly on macOS; the Linux and Windows builds are new.

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH   # Homebrew rustup
cargo xtask ci                                    # fmt, clippy, tests, layering, licences, audit
cargo xtask audit                                 # audit coverage (xtask/audit)
sh scripts/ci_parity.sh    # C Magic vs rMagic outputs, identical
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
sh scripts/build_tcl.sh ~/tcl9   # Tcl 9.0 (Homebrew's is now 9.1)
export TCL_PREFIX=~/tcl9
cargo build --release -p rmagic
target/release/rmagic -T scmos                        # or: rmagic -rcfile <pdk>.magicrc
```

Linux: a C compiler, zlib and Tcl 9 (the distribution's `tcl9.0-dev`
where it exists, else `sh scripts/build_tcl.sh ~/tcl9` and
`export TCL_PREFIX=~/tcl9`), then `cargo build --release -p rmagic`.

To install elsewhere, copy `target/release/rmagic` to a `bin/` folder and `runtime/magic` to
`../share/rmagic/magic` next to it (or set `CAD_ROOT` to a folder holding `magic/`).

## Command-line help

`rmagic help` lists the options and topics; `rmagic help <topic>` (`gui`, `batch`, `mcp`,
...) shows a topic's options and examples. `help` and `mcp` are commands: a cell with one of
these names opens with `rmagic help.mag` or `rmagic mcp.mag`.

## MCP (Claude Code and other MCP clients)

`rmg-mcp` serves Magic over MCP with six tools: `eval_tcl`, `search_commands`, `describe_command`,
`list_windows`, `render` (a PNG of a window) and `export` (a window as SVG, PDF or EPS; the
GUI has more choices in File ▸ Export Window…). It uses no third-party crates.

```sh
claude mcp add rmagic -- /path/to/rmagic mcp                    # its own off-screen rMagic (stdio)
claude mcp add rmagic-window -- /path/to/rmagic mcp --attach    # the rMagic window you have open
```

`mcp --attach` needs a server in that window: choose File ▸ MCP Server ▸ Start, or open the
window with `rmagic --mcp-serve` (`--mcp-serve=8123` for a fixed port). Up to 0.1.18 these
were the options `--mcp` and `--mcp-attach`. The server listens on 127.0.0.1 only, on a port
the system picks unless you give one. A client must first send a random token, which is
kept in `~/.rmagic/mcp/rmagic-<pid>.json` (readable by the user only; deleted when the server
stops). Magic's `socketcmd.tcl` (no authentication) is not used.

## PDKs

Start rMagic with the PDK's start-up file, as Magic:

```sh
rmagic -rcfile $PDK_ROOT/ihp-sg13g2/libs.tech/magic/ihp-sg13g2.magicrc
```

The PDK's Devices menu, its additions to Magic's menus and its device dialogs are native.
Checked with the IHP SG13G2 Open PDK: every device generator makes the same cells as C Magic.
PDK scripts are written for Tcl 8 and rMagic contains Tcl 9, which no longer finds a name such as
`$sky130::ruleset` from inside namespace `sky130`. rMagic finds it as Tcl 8 did, in the window,
in scripts and over MCP.
Two more Tcl 8 habits work: `~` is your home folder in file names (`source ~/my.tcl`, `cd ~`,
`PDK_ROOT=~/pdks`), and a script that is not UTF-8 is read as Latin-1 instead of refused.
Otherwise the rules are Tcl 9's: `010` is ten, and a name without `::` inside a namespace is
never a global variable.

## Help menu

- **Quick Start:** one page on the window, the mouse and the main keys. It opens by itself the
  first time you start rMagic.
- **Find Command:** search the menu options and every Tcl command of rMagic, by name or by what
  they do. Run a menu option, put a command in the console or open its full page.
- **Tutorials:** Magic's own, as PDFs. They were written for Magic 7. The simulation tutorials
  need the separate program IRSIM (see below), and the Scheme commands do not work in rMagic.
  Magic 8 changed some keys the tutorials use (Quick Start lists them): `f` select cell is now
  `i`, `C` select clear is `,`, `t` move is `m`, `T` stretch is `M`, `z` zoom to the box is
  Ctrl+Z, `,` center is Ctrl+Shift+Z and `y` drc why is `?`. The commands are the same, except
  `extresis` (now `extresist`), and `rsim`, `startrsim` and `simcmd` (use `irsim`).
- **Open Practice Cell:** the cells the tutorials use. rMagic opens your copy in
  `~/.rmagic/practice`; delete a file there to get the original back. `load tut2a` in the
  console finds the cells too: the installed ones until you open a practice cell here.

The files are in `runtime/magic/docs` and `runtime/magic/tutorial`, so they work without internet.

## Saving the console

```tcl
history                          ;# the commands you typed
history save log.txt             ;# the whole console: commands, results and messages
history save -commands run.tcl   ;# only the commands, to run again with `source run.tcl`
```

An existing file is replaced only with `-force`. A right click in the console has Save Output
too, and Copy All.

## Paths on Windows, macOS and Linux

rMagic detects the system when it starts, and its built-in `.magicrc` sets `RMAGIC_OS` to
`windows`, `macos` or `linux`. On Windows a path can be typed or pasted in the console as Windows
writes it, or with `/`; put a path with spaces in quotes:

```tcl
load D:\cells\inv.mag
load "D:\my cells\inv.mag"
load D:/cells/inv.mag
```

On macOS and Linux paths use `/` and are not changed. Your own `.magicrc` is read later, so one file
can serve every computer, and it can also set `RMAGIC_OS` itself:

```tcl
if {$RMAGIC_OS eq "windows"} {
    set PDK_ROOT D:/pdks
} else {
    set PDK_ROOT /opt/pdks
}
```

In a `.magicrc` or another script write `/` on Windows too: there Tcl reads `\t` as a tab.

## Technologies

Options ▸ Tech Manager lists the technologies: click the name beside "Technology" to change it.
Change it before you draw: the shapes of an open layout may disappear. Open technology file
loads any Magic `.tech` file, and a file in a folder of its own in `magic/technology` (Windows:
`lib\magic\technology`) is in the list the next time you open the window.

## Drawing a layer

1. Left-click sets the lower left corner of the box, right-click the upper right one. The box has
   a yellow outline with dark edges; the status bar shows where it is. Options ▸ Box Style changes
   the outline's colour and thickness, also for the next time rMagic starts.
2. Middle-click a layer in the Layers list to paint it into the box, or press P over it.
   Shift + middle-click, or E, erases it.

Layers ▸ Layer Manager lists the layers in a table. Sort ▸ Used in this layout keeps only the
layers of the open layout and its subcells, and follows your changes. Apply order shows the same
list in the Layers panel, which stays as it is until you apply another.

White dots mark design rule errors, such as a shape that is too narrow. Click the DRC light in the
status bar for the list of all errors (see Design rule checking), or put the box around the dots and
press `?` to see the rule in the console.

## Grid

Window ▸ Set grid (Ctrl+G) sets the grid to any size in microns and shows it. The
recommended size is one lambda, the unit of the technology's design rules. A grid can only be a
whole number of the technology's own steps, so the dialog says when a size is too small or will be
rounded. Grid on and Grid off (Alt+G, Alt+Shift+G) show and hide it.

## Exporting a layout

File ▸ Export Window… writes the layout as PDF, SVG, EPS, PS or PNG and shows a preview.

- **Area**: the whole cell, the current view, or the part inside the box.
- **Page** (PDF and PS): as large as the layout, or A4 or Letter with the layout centred.
- **Background**: white (labels are then black), or as on screen.
- **Show**: labels, grid and box. A grid whose lines would be too close together is left out.

Hidden layers stay hidden, and your window keeps its view. EPS and PS have no transparency: where
layers overlap, the upper one covers the lower. Use PDF where that matters (pdfLaTeX takes it too).

## GDS files

File ▸ Write GDS… writes a cell with everything below it.

- **Top cell**: any cell that is loaded; your window keeps its view.
- **Output style**: the technology's rules for turning layers into GDS layers.
- **Check**: whether all subcells are found. You can still write the file if not.
- A file name that ends in `.gz` is compressed.

File ▸ Read GDS… shows what is in a file before you read it: its library, cells and units, and
which cells have the name of one you have loaded.

- **Same names**: keep your cells, rename them (`inv` becomes `inv_1`), or replace them.
  Replacing can't be undone.
- **Read-only**: the cells can't be changed, and are written again exactly as in the file.
- After reading, the top cell is open, and the window lists what Magic complained about, such as
  GDS layers the input style does not know.

**Save log** keeps a record beside the GDS file: `chip.gds.log` for writing, `chip.gds.read.log`
for reading. It has the date, the settings, Magic's messages and the result; the one for writing
also counts the design rule errors of each rule, if the top cell is open in your window and DRC is
on. The next run replaces it. **Show log** opens it.

rMagic remembers the choices for each technology, except replacing. They hold for these windows
only: `gds write` and `gds read` in the console keep the settings you give them with `gds`.
The style you choose is the technology's current one afterwards.

## 3D view

Options ▸ 3D Display (Shift+F9) shows the cell in 3D. Every layer has a default height, from the
order of the technology's layers: well, diffusion, poly, metal 1, metal 2 and so on, with each
contact between the layers it connects. Heights in the technology file replace the defaults, layer
by layer; point at a layer in the list to see which it has. To give your own, add a line for a
layer to the file's `cifoutput` style (display style, bottom and thickness in microns):

```
render CM1 metal1 1.0 0.5
```

A file without `render` lines may also give them as `height` lines in its `extract` section.

## Design rule checking

rMagic checks the design rules by itself, in the background: a command does not wait for it,
and the check goes on afterwards. Drc ▸ Auto DRC (Alt+D, or `drc off` / `drc on` in the
console) turns this off and on. While it is off, new errors are not marked, and Drc ▸ DRC
update checks once. The light in the status bar is green (on, no errors), red (errors), yellow
(checking) or unlit (off). Turning it on checks what was missed. It is on
again the next time rMagic starts, unless your start-up file turns it off.

Drc ▸ DRC Error List (Alt+Shift+D, or a click on the light) lists every error by rule, and follows
your changes. Click an error, or press Next and Previous, to zoom to it with the box around it. The
area of a width error is the space that the shape lacks, so it lies beside the shape. A shape that
is too narrow both ways counts as two errors.

Right-click an error for more:

- **Zoom In** and **Show Surroundings** show it from close by, or with the layout around it.
- **Explain** says what the rule means, the value it asks for and what usually helps. The text comes
  from the words of the rule in the technology file, so it is a hint: the process's manual decides.
- **Copy** copies the rule and the position.
- **Ignore This Error** and **Ignore This Rule** take errors off the list until rMagic is closed.
  They stay errors: the layout is still marked and the light still counts them. An error that
  changes its place or size is listed again. "Show ignored" lists them too, and the same menu takes
  them back.

A large cell's list is read in steps, and you can go on working meanwhile.

## Layout tools

Tcl scripts that draw for you, as SKILL scripts do in Virtuoso. Turn them on with a line in your
`.magicrc`, in your home folder or your project's folder:

```tcl
source $CAD_ROOT/magic/scripts/load.tcl
```

They are then in the Tools menu, and can be typed in the console:

| Command | What it does |
|---|---|
| `layout::viafill` | fills the overlap of two layers inside the box with their contact |
| `layout::guardring -layer psubstratepdiff` | draws a guard ring around the selection, or around the box |
| `layout::stack -from metal1 -to metal2` | draws a path on several layers with contacts along it, in the box or along `-points` |
| `layout::wires -layer metal1` | fills the box with parallel wires, or draws a bus with bends along `-points` |
| `layout::arrange` | spaces the selected cells evenly, or aligns them: `-align bottom -space 10` |
| `layout::measure` | rulers and the size of the selection or the box |
| `layout::show metal1`, `layout::show` | shows only these layers; all layers again |
| `layout::editmode` | makes the cell read-only, or allows changes again |
| `layout::gds_read folder`, `layout::gds_write folder` | reads all GDS files of a folder; writes one file for each top cell |
| `layout::schematic -netlist file` | starts a layout from a SPICE netlist, or updates it: see below |
| `layout::missing_wires`, `layout::hide_missing` | draws a line for each wire that is missing; takes the lines away |
| `layout::record_start`, `layout::record_save -name my_cell` | records what you draw and makes a tool of it |
| `layout::undo` | takes back the whole last tool (`u` takes back one drawing step). If you did something since, even a click: `layout::undo -all` |
| `layout::help`, `layout::help viafill` | lists the tools, or explains the options of one |

- Sizes come from the technology file. If it has no rule for something, the tool says which option to
  give. Numbers are in Magic's internal units.
- The guard ring, the wires and the stacked path use the layers of the last time when you choose them in
  the menu: type them once in the console. The guard ring draws
  nothing if layout is in the way, and no well. With IHP SG13G2 also give it `-width`, because Magic can't
  tell scripts the contact's width there.
- Each tool says how many kinds of design-rule errors are where it drew.
- The tools clear the selection.
- A menu entry with `...` opens a window with the tool's settings. An empty field shows what is used
  instead. Apply draws and keeps the window open, OK closes it. Lengths can be typed in microns: `0.5um`.

### From a schematic to a layout

This needs a PDK with device generators, such as sky130: start rMagic with the PDK's `.magicrc`
([PDKs](#pdks)).

1. In Rxcircuit, choose File > Load PDK Symbols, draw the circuit with sky130's symbols, and write the
   SPICE netlist (Netlist > Write SPICE netlist). Any other ngspice netlist works too.
2. In rMagic, choose Tools > Schematic to Layout... and the netlist. The PDK draws each transistor,
   resistor, capacitor and diode in the size of the netlist: PMOS above, NMOS below, the others to the
   right, devices that share nets next to each other. Circuits inside the circuit get a cell of their own.
   Standard cells are placed if Magic finds them.
3. Move the devices as you like and draw the wires. A line shows each wire that is missing. Choose
   Tools > Show Missing Wires to update the lines; it also lists nets that are joined by mistake. To see a
   line's net, put the box on it and type `feedback why`.
4. Save the cells. Nothing is saved for you.

After a change in the schematic, write the netlist again and choose Schematic to Layout... again. New devices
are added below, devices with another size are replaced where they are, and the rest stays as you
placed it, also with settings you changed in the PDK's own window. Devices that are no longer in the
netlist are listed, not deleted. The names must stay the same: renumbering the components in the
schematic gives each name to another device.

- In a netlist without sky130's names, `nmos` and `pmos` are taken as its 1.8 V transistors. Ideal resistors
  and capacitors (`R1 a b 10k`) are not placed: use those of the PDK.
- Sources and the analysis are left out, so a test circuit that includes the drawing works as well.
- Some devices break a rule on their own, such as the smallest metal area of a gate's contact, until a
  wire reaches them. These errors are named apart.
- Undo takes back the changes in the top cell.

### Record a layout tool

1. Draw a box. The recording counts from its lower left corner.
2. Choose Tools > Start Recording, and draw as always: mouse, keys, menus, commands or layout tools.
3. Choose Tools > Save Recording... and give it a name.

It is then in the Tools menu, now and after every start, and draws the same at the lower left corner of
the box. The script is in `.rmagic/scripts` of your home folder: open it in an editor to change numbers.
If you use undo while recording, the wrong step and the undo are both in the script; it still draws the
right thing. What depends on the layout that was there (such as selecting something and moving it) needs
the same layout there when you run it. Places in Magic's wire tool, cells and labels are recorded too.

### Write your own layout tool

Write one file for each tool and put it in the folder `.rmagic/scripts` of your home folder (on Windows
`C:\Users\<you>\.rmagic\scripts`). Its `.tcl` files are loaded with the tools above, and an update of rMagic
leaves them alone. For another folder, such as one you share with others, add a line to your `.magicrc`
after the one above (on Windows too, write `/`):

```tcl
layout::load D:/team/scripts
```

Send the file to share the tool. A script can do everything you can do on your computer, so only load
scripts from people you trust.

A complete tool:

```tcl
# stripes.tcl
namespace eval mytools {}

layout::tool mytools::stripes -menu "Stripes" -form {
   {-layer "Layer" layer metal1}
   {-count "Number of stripes" number 4}
} -help {
   Draw stripes of a layer in the box, as narrow and as close as the design rules allow.
   mytools::stripes ?-layer name? ?-count n?
}

proc mytools::stripes {args} {
   set o [layout::options stripes {-layer metal1 -count 4} $args]
   set layer [dict get $o -layer]
   set count [layout::distance stripes -count [dict get $o -count]]
   set width [layout::width $layer]
   set space [layout::spacing $layer]
   lassign [layout::box] x1 y1 x2 y2
   layout::run stripes {
      for {set i 0} {$i < $count} {incr i} {
         set x [expr {$x1 + $i * ($width + $space)}]
         layout::paint $layer $x $y1 [expr {$x + $width}] $y2
      }
      set area [list $x1 $y1 [expr {$x + $width}] $y2]
      set errors [layout::report $area]
   }
   return "$count stripes of $layer, $width wide, $space apart; $errors"
}
```

`-form` gives the tool a settings window; leave it out and the menu entry runs the tool at once. Each field
is `{option label kind hint choices}`. The kinds are `layer`, `number`, `text`, `file`, `folder`, `choice` (with the
list of choices) and `yesno` (the hint is its value at the start).

Use a name of your own before `::`, as `mytools` here: if two scripts define the same command, the last
one loaded wins. To try a change, run `layout::load` or `source` again; no restart is needed.

| Command | Answer |
|---|---|
| `layout::width layer`, `layout::spacing a ?b?` | the design rule; an error if there is none |
| `layout::margin contact layer` | how far the layer must reach past the contact, 0 if no rule asks for it |
| `layout::contact_between a b`, `layout::contact_list` | the contact that joins two layers; all of them |
| `layout::box`, `layout::selection_box`, `layout::selection_layers` | the box; the area and layers of the selection |
| `layout::layers_between a b` | the layers and contacts that lead from one layer to another |
| `layout::path_offset points n`, `layout::path_boxes points width` | a path beside a path; the rectangles of a path |
| `layout::overlap_missing cuts before after` | how much overlap contacts need at their ends, from the errors before and after |
| `layout::options name defaults args` | the options as a dictionary, with a message for a wrong one |
| `layout::run name { ... }` | draws as one tool: one undo, and nothing is left if it fails |

Only inside `layout::run`:

| Command | What it does |
|---|---|
| `layout::paint layer x1 y1 x2 y2` | paints a rectangle |
| `layout::ring layer box gap width` | paints a ring around a box |
| `layout::paint_clear layers areas { ... } ?-join?` | runs the drawing commands, and fails if they would harm layout in these areas; with `-join` the same layers may be there |
| `layout::report box`, `layout::errors box` | the design-rule errors there, in words or as a list |

All of Magic's commands work too. The files in `magic/scripts/tools` are further examples. The tools
also run in standard Magic 8.3.717: copy the `scripts` folder and give its path to `source`.

## Simulation with rSVsim

[rSVsim](https://github.com/GalaxyGroot/rSVsim) is a separate program that runs ngspice and shows
waveforms. With rSVsim and ngspice installed, the console (and any script) has four commands:

| Command | What it does |
|---|---|
| `simulate tb.cir` | extracts the layout to `<cell>.spice` beside `tb.cir`, then runs `tb.cir` with ngspice |
| `simplot v(in) v(out) -o out.png` | plots the result to a file (SVG, PDF, PNG, HTML) |
| `waves v(in) v(out)` | opens the result in rSVsim's waveform window |
| `rsvsim <arguments>` | any other rSVsim command |

`tb.cir` holds what the layout does not: `.include <cell>.spice`, the transistor models, the
supplies, the inputs and the analysis. Labels in the layout are the names in the circuit. Help ▸
Find Command has an example under `simulate`. (`plot` is Magic's own command: it prints the
layout.)

rSVsim is found on PATH. For another place, put this in your `.magicrc`:

```tcl
set RSVSIM D:/tools/rsvsim/rsvsim.exe
```

## IRSIM and LVS

Two more programs work with the layout: IRSIM, a quick switch-level simulator, and Netgen, which
compares the layout with a schematic (LVS). They can be programs on your computer or in a Docker
image, and rMagic contains neither:

```sh
docker pull ghcr.io/galaxygroot/asic-tools
```

```tcl
edatools docker ghcr.io/galaxygroot/asic-tools   ;# has both; remembered
edatools irsim D:/tools/irsim.exe   ;# or a program
```

| Command | What it does |
|---|---|
| `irsim start` | extracts the layout and starts IRSIM; then `irsim h in`, `irsim s`, `irsim d out`, ... |
| `watchnode out` | shows the value on the layout, at the box (`watchtime`: the time) |
| `irsim quit` | ends the simulation |
| `lvs inv.spice` | compares the layout with `.subckt inv` of `inv.spice`: circuits, pins and device sizes |

For a PDK, give its own files: `irsim start <pdk>/....prm`, `lvs inv.spice <pdk>/..._setup.tcl`.

## Light and dark windows

Options ▸ Theme makes the windows light or dark, or follows the system's setting (System, the
default). rMagic remembers the choice. The layout keeps the colours of its technology.

## Key bindings

The menus show the key of each option. Magic's own keys are kept (`u` is Edit ▸ Undo);
rMagic adds keys for the options that had none, such as Ctrl+O for File ▸ Open.

Esc in the layout ends what the tool is doing and goes back to the box tool: it stops a wire
at the last corner, and puts back what the pick tool was moving. After `:` it erases the
command. It does not stop a command that is running.

Options ▸ Key Bindings has two lists:

- **Menu options:** every option with its keys. Add a key by pressing it, click a key to
  remove it, or reset the option. This applies to all tools.
- **All bindings:** Magic's key and mouse macros of one tool (box, wiring, nettool, pick).

Your changes are saved in `~/.rmagic/keybindings.tcl`, a Tcl file that rMagic runs when it
starts. You can also edit it yourself (Open file); Check lists its problems and Reload puts
it into effect. The file explains the commands, for example:

```tcl
::rmg::kb_set all ^B {::rmg::menu {File > Read GDS}}
::rmg::kb_set box j {box size 9 9}
```

To keep your keys in a file of your own, save every key with Save as, change the file, and
load it with Load file. The console does the same:

```tcl
keybindings save D:/keys/mykeys.tcl
keybindings load D:/keys/mykeys.tcl
keybindings reset
```

A loaded file is copied to `~/.rmagic/keybindings.tcl`, so rMagic uses it after a restart
too; load it again after changing it. The file it replaces is kept as `keybindings-old.tcl`.

## Licences

- Rust code: MIT (`LICENSE`).
- Magic (`vendor/magic`, `patches/`): UC Berkeley notice, SPDX `HPND-UC-export-US` (`LICENSE-magic`).
- `runtime/magic/technology`: two technology files under the GPL, separate from the program (see the
  README there).
- Tcl: BSD-style (`LICENSE-tcl`, added when Tcl is bundled).
- IHP Open PDK (`reference/IHP-Open-PDK-main`, test data only, not distributed): Apache-2.0.

Third-party Rust crates are permissive only; `cargo xtask licences` checks every crate in
`Cargo.lock`. Reviewed crates: `cc` (MIT OR Apache-2.0, build only); `eframe`/`egui` (MIT OR Apache-2.0, the GUI); `muda` (Apache-2.0 OR MIT, the macOS menu bar); `objc2`, `objc2-app-kit`, `objc2-foundation`, `block2` (MIT, macOS window behaviour and the keys in the menu bar).
