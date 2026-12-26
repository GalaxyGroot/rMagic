# SPDX-License-Identifier: MIT
# rMagic's default keys for menu options that have none in Magic (the menus show Magic's
# own keys too: u is Edit > Undo). Applied when rMagic starts, after the .magicrc, in every
# tool, and only to keys that are still free. The user's changes are in
# ~/.rmagic/keybindings.tcl (Options > Key Bindings), loaded after this.
#
# Letters and Control with s, z, x, a, d, l, p, r are Magic's. Control with c and v come
# from the system as copy and paste. Two options have no key on purpose, as a slip could
# lose work: File > Save All and Quit, Cell > Delete.
#
#   ::rmg::kb_menu_key KEY {Menu > Option}

# File
::rmg::kb_menu_key ^O {File > Open...}
::rmg::kb_menu_key ^W {File > Save...}
::rmg::kb_menu_key ^F {File > Flush changes}
::rmg::kb_menu_key Control_Shift_XK_O {File > Read GDS}
::rmg::kb_menu_key Control_Shift_XK_G {File > Write GDS}
::rmg::kb_menu_key ^K {File > Console}
::rmg::kb_menu_key ^E {File > Export Window...}
::rmg::kb_menu_key ^T {File > MCP Server...}
::rmg::kb_menu_key ^Q {File > Quit}
# Edit
::rmg::kb_menu_key Meta_XK_a {Edit > Select Area}
::rmg::kb_menu_key Meta_XK_Right {Edit > Move Right}
::rmg::kb_menu_key Meta_XK_Left {Edit > Move Left}
::rmg::kb_menu_key Meta_XK_Up {Edit > Move Up}
::rmg::kb_menu_key Meta_XK_Down {Edit > Move Down}
::rmg::kb_menu_key Meta_Shift_XK_Right {Edit > Stretch Right}
::rmg::kb_menu_key Meta_Shift_XK_Left {Edit > Stretch Left}
::rmg::kb_menu_key Meta_Shift_XK_Up {Edit > Stretch Up}
::rmg::kb_menu_key Meta_Shift_XK_Down {Edit > Stretch Down}
::rmg::kb_menu_key Meta_XK_t {Edit > Text ...}
# Cell
::rmg::kb_menu_key ^N {Cell > New...}
::rmg::kb_menu_key Meta_XK_s {Cell > Save as...}
::rmg::kb_menu_key Meta_XK_i {Cell > Place Instance}
::rmg::kb_menu_key Meta_XK_l {Cell > Lock Cell}
::rmg::kb_menu_key Meta_Shift_XK_L {Cell > Unlock Cell}
# Window
::rmg::kb_menu_key Meta_XK_c {Window > Clone}
::rmg::kb_menu_key Meta_XK_e {Window > Set Editable}
::rmg::kb_menu_key Meta_XK_g {Window > Grid on}
::rmg::kb_menu_key Meta_Shift_XK_G {Window > Grid off}
::rmg::kb_menu_key ^G {Window > Set grid...}
::rmg::kb_menu_key Meta_XK_n {Window > Snap-to-grid on}
::rmg::kb_menu_key Meta_Shift_XK_N {Window > Snap-to-grid off}
::rmg::kb_menu_key Meta_XK_1 {Window > Report internal units}
::rmg::kb_menu_key Meta_XK_2 {Window > Report lambda units}
::rmg::kb_menu_key Meta_XK_3 {Window > Report micron units}
::rmg::kb_menu_key Meta_XK_4 {Window > Report grid units}
::rmg::kb_menu_key Meta_XK_5 {Window > Display units}
# Layers
::rmg::kb_menu_key Meta_XK_p {Layers > Protect Base Layers}
::rmg::kb_menu_key Meta_Shift_XK_P {Layers > Unlock Base Layers}
::rmg::kb_menu_key Meta_XK_f {Layers > Clear Feedback}
::rmg::kb_menu_key Meta_XK_y {Layers > Layer Manager...}
# Drc
::rmg::kb_menu_key Meta_XK_u {Drc > DRC update}
::rmg::kb_menu_key Meta_XK_r {Drc > DRC Fast}
::rmg::kb_menu_key Meta_Shift_XK_R {Drc > DRC Complete}
::rmg::kb_menu_key Meta_Shift_XK_D {Drc > DRC Error List...}
::rmg::kb_menu_key Meta_XK_d {Drc > Auto DRC}
# Options
::rmg::kb_menu_key Shift_XK_F1 {Options > Toolbar}
::rmg::kb_menu_key Shift_XK_F2 {Options > Toolbar Hide Locked}
::rmg::kb_menu_key Shift_XK_F3 {Options > Cell Manager}
::rmg::kb_menu_key Shift_XK_F4 {Options > Library Manager}
::rmg::kb_menu_key Shift_XK_F5 {Options > Tech Manager}
::rmg::kb_menu_key Shift_XK_F6 {Options > DRC Manager}
::rmg::kb_menu_key Shift_XK_F7 {Options > Netlist Window}
::rmg::kb_menu_key Shift_XK_F8 {Options > Colormap Window}
::rmg::kb_menu_key Shift_XK_F9 {Options > 3D Display}
::rmg::kb_menu_key Shift_XK_F10 {Options > Window Command Entry}
::rmg::kb_menu_key Shift_XK_F11 {Options > Crosshair}
::rmg::kb_menu_key Control_XK_F11 {Options > Box Style...}
::rmg::kb_menu_key Shift_XK_F12 {Options > Key Bindings...}
# Help
::rmg::kb_menu_key Meta_XK_q {Help > Quick Start}
::rmg::kb_menu_key Meta_XK_h {Help > Find Command...}
::rmg::kb_menu_key Control_XK_F12 {Help > About rMagic}
