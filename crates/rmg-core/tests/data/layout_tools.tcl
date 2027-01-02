# SPDX-License-Identifier: MIT
# Tests of runtime/magic/scripts, technology scmos. Run by tests/layout_tools.rs, and by
# hand in standard Magic (there first: source <folder>/load.tcl):
#   magic -dnull -noconsole -T scmos layout_tools.tcl
# Ends with the line "layout tools: N passed, M failed".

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
# what is painted at a point
proc at {x y} {
   set old [box values]
   box values $x $y [expr {$x + 1}] [expr {$y + 1}]
   select clear; select area
   set r [lsort [lindex [what -list] 0]]
   select clear
   box values {*}$old
   return $r
}
proc fresh {name} { load $name -silent; select clear; box values 0 0 1 1 }
proc put {layer args} { box values {*}$args; paint $layer }

drc on
set tmp [file join [pwd] "layout tools test [pid]"]
file mkdir $tmp

# ---- loading
proc write {name text} { set f [open [file join $::tmp $name] w]; puts $f $text; close $f }
write a_good.tcl {layout::tool mine -menu "Mine" -help "My tool.\nMore."; proc mine {} {return hi}}
write b_bad.tcl "set ok 1\nthis_is_no_command\n"
write c_good.tcl {proc mine2 {} {return there}}
is "a broken file doesn't stop the others" [lmap f [layout::load $tmp] {file tail $f}] \
   {a_good.tcl c_good.tcl}
is "tools of the folder work" "[mine] [mine2]" "hi there"
set n [llength [split [layout::help] \n]]
layout::load $tmp
is "loading twice adds nothing" [llength [split [layout::help] \n]] $n
like "help lists a tool" [layout::help] "*layout::viafill - Fill the overlap*mine - My tool.*"
like "help explains one" [layout::help mine] "mine - My tool.\nMore."
like "help without layout::" [layout::help viafill] "layout::viafill - Fill the*-margin*"
fails "help on nothing" {layout::help nosuch} "*no tool \"nosuch\"*"
fails "a missing folder" {layout::load $tmp/nowhere} "*no such folder:*nowhere*"
fails "a wrong tool option" {layout::tool x -meny y} "*unknown option \"-meny\"*"
if {$tcl_platform(platform) eq "windows"} {
   is "a Windows path" [llength [layout::load [file nativename $tmp]]] 2
}
set before $Opts(callback)
source [file join $layout::home load.tcl]
is "the menu hook is there once" $Opts(callback) $before

# ---- the technology
is "metal1 width" [layout::width m1] 3
is "metal2 spacing" [layout::spacing metal2] 4
is "contact width" [layout::width m2contact] 4
is "contact margin" [layout::margin m2contact metal1] 0
is "metal1-metal2 contact" [layout::contact_between metal1 metal2] m2contact
is "in the other order" [layout::contact_between m2 m1] m2contact
is "substrate contact" [layout::contact_between psubstratepdiff metal1] psubstratepcontact
fails "no contact" {layout::contact_between poly metal2} "no contact joins polysilicon and metal2*"
fails "no spacing rule" {layout::spacing metal1 metal2} "*no spacing for metal1 and metal2*"
fails "no such layer" {layout::width gold} "there is no layer \"gold\" in scmos*"

# ---- one undo for a tool
fresh lt_undo
put metal1 0 0 10 10
set user [box values]
layout::run one { layout::paint metal2 20 0 30 10; layout::paint metal2 20 0 30 10
   layout::paint poly 40 0 50 10 }
is "the box is as before" [box values] $user
is "it drew" "[at 21 1] [at 41 1]" "metal2 polysilicon"
fails "undo says so" {layout::undo} "something was done after one*layout::undo -all takes*"
is "a refused undo changes nothing" "[at 1 1] [at 21 1] [at 41 1]" "metal1 metal2 polysilicon"

fresh lt_undo2
put metal1 0 0 10 10
set user [box values]
layout::run one { layout::paint metal2 20 0 30 10 }
layout::run two { layout::paint poly 40 0 50 10; layout::paint poly 60 0 70 10 }
is "undo two" [layout::undo] "two was taken back"
is "the box after undo" [box values] $user
is "undo one" [layout::undo] "one was taken back"
is "only earlier work is left" "[at 1 1]|[at 21 1]|[at 41 1]|[at 61 1]" "metal1|||"
fails "nothing more to undo" {while 1 {layout::undo}} "*"

fresh lt_undo3
put metal1 0 0 10 10
layout::run one { layout::paint metal2 20 0 30 10 }
put poly 60 0 70 10
is "undo -all" [layout::undo -all] "one was taken back"
is "-all takes later work too" "[at 1 1]|[at 21 1]|[at 61 1]" "metal1||"

fresh lt_fail
put metal1 0 0 10 10
fails "an error in a tool" {layout::run bad { layout::paint metal2 20 0 30 10; error oops }} \
   "bad: oops*"
is "leaves nothing" "[at 1 1]|[at 21 1]" "metal1|"
fails "paint outside run" {layout::paint metal1 0 0 5 5} "*inside layout::run*"
units lambda
layout::run one { layout::paint metal2 20 0 30 10 }
like "the units are as before" [units] "lambda*"
units default

# ---- via fill
fresh lt_via
put metal1 0 0 20 10
put metal2 5 0 25 10
box values -5 -5 40 40
set user [box values]
set msg [layout::viafill -from metal1 -to metal2]
is "via fill" $msg "viafill: m2contact at 5 0 20 10, margin 0; no design-rule errors there"
is "box after via fill" [box values] $user
layout::undo
is "via fill undone" "[at 1 1]|[at 6 1]|[at 21 1]" "metal1|metal1 metal2|metal2"
box values -5 -5 40 40
like "it finds the layers" [layout::viafill] "viafill: m2contact at 5 0 20 10*"
is "where the contact is" "[at 1 1]|[at 6 1]|[at 21 1]" "metal1|m2contact|metal2"
layout::undo -all
box values -5 -5 40 40
like "with a margin" [layout::viafill -from m2 -to m1 -margin 2] "*at 7 2 18 8, margin 2*"
is "the margin is free" "[at 6 3]|[at 8 3]" "metal1 metal2|m2contact"
layout::undo -all
box values -5 -5 40 40
fails "margin too large" {layout::viafill -from m1 -to m2 -margin 4} "*overlap is too small*"
is "nothing left after that" [at 10 5] "metal1 metal2"
fails "a word as margin" {layout::viafill -margin wide} "*whole number*"
fails "a negative margin" {layout::viafill -margin -1} "*whole number*"
fails "one layer only" {layout::viafill -from metal1} "*both -from and -to*"
fails "unknown option" {layout::viafill -form metal1 -to metal2} "*unknown option \"-form\"*"
fails "option without value" {layout::viafill -from} "*has no value*"
put poly 0 0 20 10
box values -5 -5 40 40
fails "more than two layers" {layout::viafill} "*give -from and -to*polysilicon+metal1*"

fresh lt_none
put metal1 0 0 10 10
put metal2 20 0 30 10
box values 0 0 40 40
fails "no overlap" {layout::viafill -from metal1 -to metal2} "*don't overlap*"
is "no overlap draws nothing" "[at 1 1]|[at 21 1]" "metal1|metal2"
box values 0 0 0 0
fails "no box" {layout::viafill -from metal1 -to metal2} "*draw a box first*"

fresh lt_small
put metal1 0 0 10 10
put metal2 8 0 20 10
box values 0 0 40 40
fails "a small overlap" {layout::viafill -from metal1 -to metal2} "*too small*"
is "a small overlap stays" [at 8 1] "metal1 metal2"

fresh lt_ell
put metal1 0 0 30 10
put metal1 0 0 10 30
put metal2 0 0 40 40
box values 0 0 40 40
layout::viafill -from metal1 -to metal2
is "an L stays an L" "[at 5 5]|[at 25 5]|[at 5 25]|[at 25 25]" "m2contact|m2contact|m2contact|metal2"

# ---- guard ring
fresh lt_ring
box values 0 0 20 20
fails "no layer yet" {layout::guardring} "*say which layer once*"
set msg [layout::guardring -layer psubstratepdiff -gap 4]
is "guard ring" $msg "guardring: psubstratepdiff, 4 wide, gap 4, at -8 -8 28 28;\
 no design-rule errors there"
is "side, corner, gap, outside" "[at 10 -6]|[at -7 -7]|[at -3 10]|[at 10 29]" \
   "psubstratepcontact|metal1 psubstratepdiff||"
foreach {x y} {10 25 -6 10 25 10} { is "contact at $x $y" [at $x $y] psubstratepcontact }
layout::undo -all
is "ring undone" "[at 10 -6][at -7 -7]" ""
box values 0 0 20 20
fails "an empty box has no spacing" {layout::guardring} "*give -gap*"
fails "too narrow" {layout::guardring -gap 4 -width 2} "*at least 4*"
fails "no such layer" {layout::guardring -layer gold} "*no layer \"gold\"*"
like "wider, only the layer" [layout::guardring -gap 0 -width 10 -contacts no] \
   "*10 wide, gap 0, at -10 -10 30 30; no design*"
is "no metal" "[at -5 -5] [at 10 -5]" "psubstratepdiff psubstratepdiff"

fresh lt_gate
put ndiffusion 0 0 20 6
put polysilicon 8 -4 10 10
box values -2 -6 22 12
like "around a transistor" [layout::guardring -layer psubstratepdiff] \
   "*gap 4, at -10 -14 30 20; no design-rule errors there"
layout::undo
box values -2 -6 22 12
select area
like "around the selection" [layout::guardring -layer psubstratepdiff] \
   "*gap 4, at -8 -12 28 18; no design-rule errors there"

fresh lt_way
put ndiffusion -7 0 -5 10
box values 0 0 20 20
fails "diffusion in the way" {layout::guardring -layer psubstratepdiff -gap 4} \
   "*in the way (ndiffusion)*"
is "it is still there" "[at -6 5]|[at 10 -6]" "ndiffusion|"
fresh lt_wire
put metal1 -20 8 8 12
box values 0 0 20 20
fails "a wire that crosses" {layout::guardring -layer psubstratepdiff -gap 4} \
   "*in the way (metal1)*"
like "fine without metal" [layout::guardring -gap 4 -contacts no] "guardring:*no design-rule errors there"
is "the wire is whole" [at -6 10] "metal1 psubstratepdiff"
fresh lt_poly
put polysilicon -20 8 8 12
box values 0 0 20 20
fails "poly that crosses" {layout::guardring -gap 4 -contacts no} "*in the way*"
fresh lt_close
put ndiffusion -12 0 -9 10
box values 0 0 20 20
like "a rule error is reported" [layout::guardring -gap 4] "*design-rule errors there:*"

fresh lt_plain
box values 0 0 20 20
like "a layer without contacts" [layout::guardring -layer nwell -gap 20] \
   "*without contacts (nwell has none)*"

# ---- a read-only cell
fresh lt_ro
put metal1 0 0 10 10
put metal2 0 0 10 10
cellname writeable lt_ro false
fails "a read-only cell" {layout::viafill -from metal1 -to metal2} "*read-only*"
fails "and a ring there" {layout::guardring -layer psubstratepdiff -gap 4} "*read-only*"

# ---- the example in the guide ($example: its text, set by layout_tools.rs)
if {[info exists example]} {
   eval $example
   fresh lt_guide
   box values 0 0 30 30
   like "the guide's example" [mytools::stripes -layer metal1 -count 3] \
      "3 stripes of metal1, 3 wide, 3 apart; no design-rule errors there"
   is "its stripes" "[at 1 1]|[at 4 1]|[at 7 1]|[at 13 29]|[at 16 1]" "metal1||metal1|metal1|"
   is "its undo" "[layout::undo -all] [at 1 1]" "stripes was taken back "
   like "it is in the help" [layout::help] "*mytools::stripes - Draw stripes*"
}

# ---- parallel wires
fresh lt_wires
box values 0 0 100 20
fails "wires without a layer" {layout::wires} "*say which layer once*"
is "wires in a box" [layout::wires -layer metal1] \
   "wires: 3 of metal1, 3 wide, 3 apart, at 0 0 100 15; no design-rule errors there"
is "where they are" "[at 50 1]|[at 50 4]|[at 50 7]|[at 50 13]|[at 50 16]" "metal1||metal1|metal1|"
layout::undo -all
box values 0 0 20 100
like "upright wires" [layout::wires -count 2 -width 4 -space 5] \
   "wires: 2 of metal1, 4 wide, 5 apart, at 0 0 13 100; no design*"
layout::undo
box values 0 0 100 2
fails "no room for a wire" {layout::wires} "*the box is 2 wide, a wire needs 3*"
is "a bus with a bend" [layout::wires -layer metal2 -count 3 -points {0 0 100 0 100 80}] \
   "wires: 3 of metal2, 3 wide, 4 apart, at 0 -8 109 80; no design-rule errors there"
is "the bus" "[at 50 6]|[at 50 4]|[at 50 -1]|[at 50 -7]|[at 93 50]|[at 97 50]|[at 107 -7]" \
   "metal2||metal2|metal2|metal2||metal2"
layout::undo -all
like "the other way round" [layout::wires -count 3 -points {100 80 100 0 50 0 0 0}] \
   "*at 0 -8 109 80; no design*"
layout::undo
fails "a slanted path" {layout::wires -points {0 0 10 10}} "*along x or y*"
fails "a path that turns back" {layout::wires -points {0 0 50 0 20 0}} "*turns back at 50 0*"
fails "a single point" {layout::wires -points {0 0 0 0}} "*two different points*"
fails "half a point" {layout::wires -points {0 0 50}} "*whole numbers*"
fails "a tight bend" {layout::wires -count 9 -points {0 0 100 0 100 10 0 10}} "*too short*"
fails "no wires" {layout::wires -count 0} "*-count must be 1*"
put metal2 40 0 50 30
box values 0 0 100 3
like "joined wires are told" [layout::wires -layer metal2] "*joined to metal2 that was there*"
fresh lt_wires2
put polysilicon 40 -10 44 30
box values 0 0 100 10
fails "diffusion over poly" {layout::wires -layer ndiffusion} "*in the way*"
is "the poly is whole" "[at 41 5]|[at 10 2]" "polysilicon|"

fresh lt_near
put metal1 0 20 100 23
box values 0 0 100 18
like "an error just outside is told" [layout::wires -layer metal1 -width 18] \
   "*at 0 0 100 18; design-rule errors there:*spacing*"
is "no overlap is missing" [layout::overlap_missing {{0 0 9 9}} {} {}] 0
is "a missing overlap" [layout::overlap_missing {{0 0 9 9} {50 0 59 9}} {{old {{-9 0 0 9}}}} \
   {{old {{-9 0 0 9}}} {new {{59 0 62 3} {-2 0 0 3}}}}] 3

# ---- stacked path
fresh lt_stack
box values 0 0 40 10
fails "a stack without layers" {layout::stack} "*say which layers once*"
is "a stack in a box" [layout::stack -from metal1 -to metal2] \
   "stack: metal1 + metal2, 10 wide, at 0 0 40 10; no design-rule errors there"
is "its contact" [at 20 5] m2contact
layout::undo -all
like "a stack with a bend" [layout::stack -points {0 0 60 0 60 40}] \
   "stack: metal1 + metal2, 4 wide, at 0 -2 62 40; no design-rule errors there"
is "its parts" "[at 5 0]|[at 60 0]|[at 60 30]" "m2contact|metal1 metal2|m2contact"
layout::undo -all
like "the same from the other end" [layout::stack -points {60 40 60 0 0 0} -width 8] \
   "*8 wide, at 0 -4 64 40; no design-rule errors there"
is "its corner" "[at 5 0]|[at 60 0]|[at 60 30]" "m2contact|metal1 metal2|m2contact"
layout::undo -all
box values 0 0 40 20
fails "contacts that can't be stacked" {layout::stack -from metal1 -to metal3} \
   "*scmos doesn't allow m2contact and m3contact on top of each other*"
is "nothing is left of it" [at 20 5] ""
box values 0 0 40 2
fails "a thin stack" {layout::stack} "*2 wide and must be at least 4*"
fails "the same layer" {layout::stack -from metal1 -to m1} "*the same layer*"
fails "width and box" {layout::stack -width 9} "*the box gives the width*"

# ---- align and space cells
foreach {c w h} {lt_a 10 10 lt_b 20 30} { fresh $c; put metal1 0 0 $w $h }
proc place {} {
   fresh lt_top[incr ::tops]
   foreach {x y c} {0 0 lt_a 33 7 lt_a 100 3 lt_b} { box values $x $y $x $y; getcell $c }
   select clear
   box values -5 -5 200 200
   select area
}
proc where {} {
   set r {}
   foreach u {lt_a_0 lt_a_1 lt_b_0} { lappend r [lrange [layout::cell_box $u] 0 1] }
   select clear
   return $r
}
place
like "space evenly" [layout::arrange] "arrange: 1 of 3 cells moved; *"
is "evenly" [where] {{0 0} {50 7} {100 3}}
is "undo of cells" "[layout::undo -all] [where]" "arrange was taken back {0 0} {33 7} {100 3}"
place
layout::arrange -align bottom -space 5
is "aligned with a space" [where] {{0 0} {15 0} {30 0}}
foreach {how want} {
   left {{0 0} {0 7} {0 3}} right {{110 0} {110 7} {100 3}} center {{55 0} {55 7} {50 3}}
   top {{0 23} {33 23} {100 3}} middle {{0 11} {33 11} {100 1}}
} { place; layout::arrange -align $how; is "align $how" [where] $want }
place
layout::arrange -align left -space 4 -direction y
is "a column" [where] {{0 0} {0 48} {0 14}}
select clear
fails "nothing selected" {layout::arrange} "*select two or more*"
place
fails "a wrong -align" {layout::arrange -align low} "*must be left*"
fresh lt_rows
box values 0 0 0 0; getcell lt_a; array 3 1
box values 60 20 60 20; getcell lt_b
select clear; box values -5 -5 200 200; select area
layout::arrange -align bottom -space 10
is "an array moves as one" [lmap u {lt_a_0 lt_b_0} {layout::cell_box $u}] {{0 0 30 10} {40 0 60 30}}

# ---- measure, show, edit mode
fresh lt_view
put metal1 0 0 20 10
box values -1 -1 30 30
select area
box values 1 1 2 2
is "measure the selection" [layout::measure] "measure: 20 x 10 um"
is "the box stays" [box values] {1 1 2 2}
is "no rulers" [layout::measure clear] "the rulers are gone"
is "show one" [layout::show m1] "shown only: metal1"
is "show more" [layout::show -add poly] "shown: polysilicon"
is "hide" [layout::show -hide metal1] "hidden: metal1"
is "show all" [layout::show] "all layers are shown"
fails "show nothing" {layout::show gold} "*no layer \"gold\"*"
is "read-only" [layout::editmode] "lt_view is read-only now"
box values 0 30 50 40
fails "no drawing then" {layout::wires -layer metal1} "*read-only*"
is "edit again" [layout::editmode] "lt_view can be changed now"
is "unsaved layout is still there" [at 5 5] metal1
box values 0 30 50 40
like "and drawing works" [layout::wires -layer metal1] "wires: 2 of metal1*"
save [file join $tmp lt_saved]
put poly 60 0 70 10
layout::editmode off; layout::editmode on
is "also in a saved cell" "[at 5 5]|[at 61 1]" "metal1|polysilicon"

# ---- a folder of GDS files
set gds [file join $tmp "gds files"]
foreach c {lt_g1 lt_g2} { fresh $c; put metal1 0 0 10 10 }
fresh lt_here
is "write GDS" [layout::gds_write $gds -cells {lt_g1 lt_g2}] "gds_write: 2 files in $gds"
is "the window is as before" [lindex [cellname list window] 0] lt_here
fails "no overwriting" {layout::gds_write $gds -cells lt_g1} "*already there*"
is "unless told" [layout::gds_write $gds -cells lt_g1 -overwrite yes] "gds_write: 1 files in $gds"
fails "an unknown cell" {layout::gds_write $gds -cells nosuch} "*no cell \"nosuch\"*"
foreach c {lt_g1 lt_g2} { cellname delete $c -noprompt }
like "read GDS" [layout::gds_read $gds] "gds_read: 2 of 2 files gave new cells*lt_g1*lt_g2*"
load lt_g1 -silent
is "what was read" [at 5 5] metal1
fails "a folder without GDS" {file mkdir $tmp/empty; layout::gds_read $tmp/empty} "*no GDS files*"

# ---- microns
is "microns" [layout::microns 3um] 3
is "a list of microns" [layout::microns "0um -2um 3.0um"] "0 -2 3"
is "other values stay" "[layout::microns even] [layout::microns 4]" "even 4"
fails "off the grid" {layout::microns 0.5um} "*0.5um is not a whole number*"

# ---- the settings window
layout::tool formed -menu Formed -help "Formed." -command {list got} -form {
   {where "Place" text} {-a "A" number "the hint"} {-c "C" yesno yes} {-d "D" choice {} {p q}}
}
fails "a tool without settings" {layout::form_open measure} "*has no settings*"
layout::form_open formed
like "its state" [layout::form_state] "name\tformed\ntitle\tFormed\nhelp\t*\nfield\twhere\tPlace\ttext\t*\nfield\t-a\tA\tnumber\t\tthe hint\t\nfield\t-c\tC\tyesno\tyes\t*p\x1fq"
layout::form_apply formed {where "a b" -a {} -c no -d p}
like "empty ones are left out" [layout::form_state] "*\nsays\tgot {a b} -c no -d p\n*"
layout::form_apply formed {where "x \[y\] \$z" -a 3 -c yes -d {}} 1
is "closed after OK" [layout::form_state] ""
layout::form_open formed
like "the values of the last time" [layout::form_state] "*field\twhere\tPlace\ttext\tx \\\[y\\\] \$z\t*number\t3\t*"
layout::form_close
is "layers to choose" [expr {"metal1" in [split [layout::form_layers] \n]}] 1

# ---- your own folder
set home [expr {[info exists env(HOME)] ? $env(HOME) : {}}]
set env(HOME) $tmp
file mkdir [layout::own_folder]
set f [open [file join [layout::own_folder] own.tcl] w]
puts $f {layout::tool own_tool -help "Own."}
close $f
source [file join $layout::home load.tcl]
like "your own folder is loaded" [layout::help] "*own_tool - Own.*"

# ---- recording
proc shape {} {
   # all paint of this cell, by layer
   set out {}
   foreach l {metal1 metal2 polysilicon ndiffusion m2contact} {
      box values -500 -500 900 900
      select clear; select area $l
      lappend out $l [select bbox]
   }
   select clear
   return $out
}
fresh lt_rec
fails "nothing is recorded" {layout::record_save -name x} "*nothing is being recorded*"
box values 100 200 120 210
like "recording" [layout::record_start] "recording: *"
fails "only once" {layout::record_start} "*on already*"
fails "nothing drawn yet" {layout::record_save -name x} "*nothing was drawn*"
paint metal1
units lambda
box 130 200 140 230
box grow e 5
paint poly
units internal
magic::box values 130 200 145 230
select area poly
move e 10
select clear
box values 300 200 310 210
label hello n metal1
fails "a bad name" {layout::record_save -name "My Tool"} "*small letters*"
fails "a name in use" {layout::record_save -name viafill} "*there already*"
set drawn [shape]
like "save" [layout::record_save -name lt_mine -menu "My Shape"] "record_save: layout::lt_mine, * lines, in *lt_mine.tcl"
set f [open [file join [layout::own_folder] lt_mine.tcl]]
set text [read $f]
close $f
like "the script" $text "# Recorded with rMagic, technology scmos.*set_box \\\[from \$corner 0 0 20 10\\\]*::magic::paint metal1*from \$corner 30 0 45 30*::magic::paint poly*::magic::move e 10i*::magic::label hello n metal1*"
fresh lt_rec2
box values 100 200 101 201
like "draw it again" [layout::lt_mine] "lt_mine: drawn at 100 200"
is "the same" [shape] $drawn
is "undo it" "[layout::undo -all] [at 105 205]" "lt_mine was taken back "
box values 0 0 1 1
layout::lt_mine
is "at another place" "[at 5 5]|[at 41 5]|[at 31 5]" "metal1|polysilicon|"
like "in the list" [layout::help lt_mine] "layout::lt_mine - Draw the recording*"

fresh lt_rec3
box values 0 0 10 10
layout::record_start
paint metal1
box values 20 0 30 10
paint metal2
undo
paint poly
undo 2
*bypass box values 40 0 50 10
paint metal1
fails "no replacing" {layout::record_save -name lt_mine} "*already there*"
like "with undo" [layout::record_save -name lt_mine -overwrite yes] "*lt_mine*"
set now "[at 5 5]|[at 21 5]|[at 45 5]"
fresh lt_rec4
box values 0 0 10 10
layout::lt_mine
is "undo is played too" "[at 5 5]|[at 21 5]|[at 45 5]" $now

fresh lt_rec5
box values 0 0 40 10
layout::record_start
layout::stack -from metal1 -to metal2
catch {polygon metal1 100 0 110 0 110 10 100 10 100 0}
layout::record_save -name lt_tool
set drawn [shape]
fresh lt_rec6
box values 0 0 1 1
layout::lt_tool
is "a layout tool is recorded" [shape] $drawn
layout::record_start
put metal1 200 0 210 10
is "cancel" [layout::record_cancel] "the recording was thrown away; the layout stays"
is "the layout is there" [at 205 5] metal1
fails "and it is off" {layout::record_cancel} "*nothing is being recorded*"
set env(HOME) $home

file delete -force $tmp
puts "layout tools: $pass passed, $fail failed"
