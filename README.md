<p align="center">
  <img src="assets/logo/rmagic.png" width="128" alt="rMagic logo: a transistor layout">
</p>

<h1 align="center">rMagic</h1>

<p align="center"><b>The Magic VLSI layout editor as a native app.</b><br>
No X11, Tk or XQuartz. macOS, Linux and Windows.</p>

<p align="center"><img src="assets/images/window.png" alt="The rMagic main window with a chip layout and the layer palette"></p>

## Quick start

**1. Download** the package for your system from
[Releases](https://github.com/GalaxyGroot/rMagic/releases) and unpack it. Everything is
included; there is nothing else to install.

**2. Start it.**

| System | Start |
|---|---|
| macOS (Apple silicon) | open `rMagic.app`; the first time, right-click it and choose Open |
| Linux (x86_64) | `bin/rmagic -T scmos` |
| Windows (x86_64) | double-click `rmagic-gui.exe`; `rmagic.exe` is the command-line tool |

**3. Draw your first shape.** Type in the console:

```tcl
box 0 0 20 4
paint metal1
view
save first
gds write first
```

You now have a layout, `first.mag`, and a GDS file, `first.gds`.

`scmos` is a technology for learning. For a real chip, start with your PDK's file:

```sh
rmagic -rcfile $PDK_ROOT/ihp-sg13g2/libs.tech/magic/ihp-sg13g2.magicrc
```

## Main features

- **The Magic you know:** Magic 8.3.717's own code, commands and Tcl scripts, so your cells
  and scripts keep working.
- **A native window:** menus, console, and key bindings you can change.
- **PDK support:** the PDK's device menus and dialogs work; checked with IHP SG13G2.
- **Scripts without a window:** `rmagic -dnull -noconsole -T scmos script.tcl`
- **Export** a window as SVG, PDF or EPS.
- **Works with AI assistants:** a built-in MCP server lets Claude Code and others draw and
  inspect layouts:

  ```sh
  claude mcp add rmagic -- /path/to/rmagic --mcp
  ```

rMagic is young. It is used mostly on macOS; the Linux and Windows windows are new, so
please [report problems](https://github.com/GalaxyGroot/rMagic/issues).

## Learn more

- `rmagic help`, or `rmagic help <topic>` for examples
- [Guide](https://github.com/GalaxyGroot/rMagic/blob/main/docs/guide.md): building from source, MCP, PDKs and key bindings
- [Magic's documentation](http://opencircuitdesign.com/magic/) and tutorials

## Licence

Rust code: [MIT](LICENSE). Magic: [UC Berkeley's licence](LICENSE-magic).
