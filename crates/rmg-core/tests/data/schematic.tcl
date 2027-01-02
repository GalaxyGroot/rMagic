# SPDX-License-Identifier: MIT
# Tests of Schematic to Layout and Show Missing Wires, technology scmos with a PDK of two
# transistors. Run by tests/schematic.rs, and by hand in standard Magic (there first:
# source <folder>/load.tcl):  magic -dnull -noconsole -T scmos schematic.tcl

set pass 0
set fail 0
proc is {what got want} {
   if {$got eq $want} { incr ::pass; return }
   incr ::fail
   puts "FAIL $what\n  got:  $got\n  want: $want"
}
proc like {what got want} {
   if {[string match $want $got]} { incr ::pass; return }
   incr ::fail
   puts "FAIL $what\n  got:  $got\n  want: $want"
}
proc fails {what script want} {
   set bad [catch {uplevel #0 $script} msg]
   like $what "$bad $msg" "1 $want"
}
proc write {name text} { set f [open $name w]; puts $f $text; close $f }

# ---- the PDK: what Magic's device generators look like
namespace eval mini {
   foreach {d diff tap} {mini_nfet n psubstratep mini_pfet p nsubstraten} {
      proc ${d}_defaults {} { return {w 2 l 2 nf 1 m 1 guard 1 class mosfet} }
      proc ${d}_convert {p} { return $p }
      proc ${d}_check {p} { if {[dict get $p w] < 2} { dict set p w 2 }; return $p }
      proc ${d}_draw {p} [string map [list DIFF $diff TAP $tap] {
         set h [expr {int(2 * [dict get $p w])}]
         units internal
         set put {{layer a b c d {name {}}} {
            box values $a $b $c $d
            paint $layer
            if {$name ne {}} { label $name center $layer; select area label; port make }
         }}
         if {"DIFF" eq "p"} { apply $put nwell -20 -10 24 [expr {$h + 14}] }
         apply $put DIFFdiffusion 0 0 12 $h
         apply $put polysilicon 5 -2 7 [expr {$h + 2}]
         apply $put polysilicon 4 [expr {$h + 2}] 8 [expr {$h + 6}] G
         apply $put DIFFdcontact 0 0 4 $h S
         apply $put DIFFdcontact 8 0 12 $h D
         if {[dict get $p guard]} { apply $put TAPcontact -14 0 -10 4 B }
      }]
   }
}
set PDKNAMESPACE mini
set mini_args {-nmos mini_nfet -pmos mini_pfet -gap 20}

# ---- numbers
is "a unit" [layout::spice_number 1.5meg {}] 1500000.0
is "arithmetic" [layout::spice_number {'2*(wn + 1u)'} {wn 3u}] 8e-6
is "a parameter of a parameter" [layout::spice_number a {a {{b*2}} b 4}] 8.0
fails "no value" {layout::spice_number wn {}} {there is no value for "wn"}
fails "a command" {layout::spice_number {[exit]} {}} {can't calculate*}
fails "a loop" {layout::spice_number a {a b b a}} {*refer to each other}
is "microns as sky130 writes them" [layout::spice_microns 0.42 {}] 0.42
is "microns with a unit" [layout::spice_microns 2u {}] 2
is "nanometers" [layout::spice_microns 150n {}] 0.15
is "a name" [layout::clean_name ::my/cell] my_cell

# ---- reading
write inv.spc {*SPICE circuit <inv> from Rxcircuit

.subckt inv In Out Vdd GND
M1 Out In GND GND nmos W=2 L=2
M2 Out In Vdd
+ Vdd pmos W = '2*2' L=2 $ a comment
.ends

.end}
set nl [layout::netlist_read inv.spc]
set d [lindex [dict get $nl circuits inv devices] 1]
is "nodes" [dict get $d nodes] {Out In Vdd Vdd}
is "type" [dict get $d type] pmos
is "sizes" [dict get $d params] {w '2*2' l 2}
is "the top circuit" [layout::netlist_top $nl {}] inv
fails "no such circuit" {layout::netlist_top $nl nand} {*no circuit "nand" (inv)}
fails "no file" {layout::schematic -netlist nowhere.spc} {*there is no file*nowhere.spc}
fails "no netlist" {layout::schematic} {*which netlist*}
fails "an include of itself" {write loop.cir "t\n.include loop.cir"; layout::netlist_read loop.cir} \
   {*too many .include*}

# ---- an inverter
set r [layout::schematic -netlist inv.spc {*}$mini_args]
like "placed" $r "schematic: inv: 2 devices placed, 4 pins; no design-rule errors there*"
like "nmos has a meaning" $r "*nmos is taken as mini_nfet*pmos is taken as mini_pfet*"
is "the window has it" [lindex [cellname list window] 0] inv
set here [layout::cells_here]
is "names" [lsort [dict keys $here]] {M1 M2}
like "a cell of the PDK" [dict get $here M1] mini_nfet_*
is "the size of M2" [dict get [cellname list property [dict get $here M2] parameters] w] 4
is "pins" [layout::pins_here] {In Out Vdd GND}
lassign [layout::cell_box M1] x1 y1 x2 y2
lassign [layout::cell_box M2] a1 b1 a2 b2
is "PMOS above NMOS" [expr {$b1 > $y2}] 1
# In: two gates and a pin; Out: two drains and a pin; Vdd, GND: source, bulk and a pin
like "missing wires" $r "*missing_wires: 8 to draw in inv*"
foreach net {in out vdd gnd} { like "wires of $net" $r "*$net: 2 (*" }
is "a line for each" [feedback count] 8
set r [layout::hide_missing]
is "the lines are gone" [feedback count] 0

# ---- drawing wires
proc pin_at {path} {
   lassign [layout::layout_nets inv] root ports
   if {![regexp {(.*)/(.*)} $path - use label]} { set use {}; set label $path }
   foreach p [dict get $ports $use] { if {[lindex $p 0] eq $label} { return [lrange $p 1 2] } }
}
lassign [pin_at M1/D] x y
lassign [pin_at M2/D] a b
# M2 has a well around it: put M1 below its drain
select clear; select cell M1
lassign [layout::cell_box M1] p q
move to [expr {$p + $a - $x}] $q
lassign [pin_at M1/D] x y
is "one above the other" $x $a
box values [expr {$x - 2}] $y [expr {$x + 2}] $b
paint metal1
set r [layout::missing_wires]
like "one wire less" $r "missing_wires: 7 to draw in inv*out: 1 (*"
is "nothing is joined by mistake" [string match *joined* $r] 0
lassign [pin_at M1/S] x y
lassign [pin_at M1/D] a b
box values $x [expr {$y - 1}] $a [expr {$y + 1}]
paint metal1
like "a short" [layout::missing_wires] "*joined, but not in the netlist: gnd at M1/S, out at M2/D*"
erase metal1
like "the erased wire is missing again" [layout::missing_wires] "*gnd: 2*"

# ---- a change in the schematic: M1 wider, M3 new, M2 gone
write inv.spc {* changed
.subckt inv In Out Vdd GND En
M1 Out In GND GND nmos W=3 L=2
M3 Out En Vdd Vdd pmos W=4 L=2
.ends}
set before [lrange [layout::cell_box M1] 0 1]
set r [layout::schematic {*}$mini_args -wires no]
like "updated" $r "schematic: inv: 1 devices placed, 1 changed, 0 as before, 1 pins*"
like "what changed" $r "*changed: M1*not in the netlist: M2*"
is "M1 stays there" [lrange [layout::cell_box M1] 0 1] $before
is "M1 is wider" [dict get [cellname list property [dict get [layout::cells_here] M1] parameters] w] 3
is "M2 is still there" [dict exists [layout::cells_here] M2] 1
is "the new pin" [layout::pins_here] {In Out Vdd GND En}
is "no lines" [feedback count] 0
layout::undo -all
layout::schematic {*}$mini_args
layout::undo
is "the lines go with it" [feedback count] 0
is "one undo" [lsort [dict keys [layout::cells_here]]] {M1 M2}
is "the old size again" \
   [dict get [cellname list property [dict get [layout::cells_here] M1] parameters] w] 2
layout::schematic {*}$mini_args -wires no
set r [layout::schematic {*}$mini_args -wires no]
like "nothing to do" $r "schematic: inv: 0 devices placed, 0 changed, 2 as before, 0 pins*"

# a device turned by the user, with a setting of the user's
select clear; select cell M3; rotate 90
set r [instance list orientation M3]
set c [dict get [layout::cells_here] M3]
set p [cellname list property $c parameters]
set mine [lindex [layout::pdk_cell mini_pfet {} [dict merge $p {guard 0}]] 0]
layout::run mine { layout::replace_cell M3 $mine }
is "still turned" [instance list orientation M3] $r
set r [layout::schematic {*}$mini_args -wires no]
like "the user's setting is no change" $r "*0 changed, 2 as before*"
is "it is kept" [dict get [layout::cells_here] M3] $mine

# ---- circuits in circuits, in a test circuit that includes the drawing
write ring.spc {* a ring from Rxcircuit
.global Vdd
.subckt ::stage out in
M1 out in GND GND nmos W=2 L=2 m=1
M2 out in Vdd Vdd pmos W=w2 L=2
.param w2=4
.ends
.subckt ring Y
X1 Y int3 ::stage
X2 int3 int4 ::stage
X3 int4 Y ::stage m=2
C1 Y 0 1p
.ends}
write test.cir {A test of the ring
.include ring.spc
V1 Vdd 0 1.8
Xring y ring
.control
run
.endc
.tran 1n 10n
.end}
set r [layout::schematic -netlist test.cir {*}$mini_args]
like "the circuit in it first" $r "schematic: stage: 2 devices placed, 4 pins;*schematic: ring: 4 devices placed, 3 pins;*"
like "an ideal capacitor" $r "*C1 is not placed: a capacitor of 1p: use one of the PDK's*"
is "two for m=2" [lsort [dict keys [layout::cells_here]]] {X1 X2 X3 X3_2}
is "supplies are pins" [lsort [layout::pins_here]] {GND Vdd Y}
like "its wires" $r "*missing_wires: * to draw in ring*"
like "a net between circuits" $r "*int4: 2 (*"
load stage
is "a parameter of the .subckt" \
   [dict get [cellname list property [dict get [layout::cells_here] M2] parameters] w] 4
like "the wires of the inner one" [layout::missing_wires] "missing_wires: 8 to draw in stage*"
load nothing_of_it -silent
fails "another cell" {layout::missing_wires} {*the netlist has no circuit "nothing_of_it"*}

# ---- a drawing without .subckt, and lines that can't be placed
write plain.spc {* drawing
M1 int1 Bias GND GND nmos W=2 L=2
M2 Out int1 Vdd Vdd pmos W=x L=2
M3 Out int1 ext4 GND strange W=2 L=2
V1 Vdd GND 1.8
.end}
set r [layout::schematic -netlist plain.spc {*}$mini_args -wires no]
like "the file's name" $r "schematic: plain: 1 devices placed*"
like "a size without a value" $r {*M2 is not placed: there is no value for "x"*}
like "no such device" $r {*M3 is not placed: the PDK has no device "strange"*}
like "sources" $r "*not for the layout: V1*"
is "pins are the nets with names" [lsort [layout::pins_here]] {Bias GND Out Vdd}

set PDKNAMESPACE nosuch
fails "no PDK" {layout::schematic -netlist plain.spc} {no PDK with device generators*}

puts "schematic: $pass passed, $fail failed"
