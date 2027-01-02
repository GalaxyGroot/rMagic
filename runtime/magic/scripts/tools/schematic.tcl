# SPDX-License-Identifier: MIT

layout::tool layout::schematic -menu "Schematic to Layout" -form {
   {-netlist "Netlist" file "the one of the last time"}
   {-cell "Circuit" text "the top one"}
   {-gap "Space between devices" number "2 um"}
   {-pins "Layer of the pins" layer metal1}
   {-nmos "nmos means" text "the PDK's standard NMOS"}
   {-pmos "pmos means" text "the PDK's standard PMOS"}
   {-wires "Show missing wires" yesno yes}
} -help {
   Start a layout from a SPICE netlist, such as Rxcircuit writes, or update it.
   layout::schematic -netlist file ?-cell name? ?-gap n? ?-pins layer? ?-nmos device?
      ?-pmos device? ?-wires yes|no?

   -netlist   the file; the next time it can be left out
   -cell      the circuit (.subckt) to lay out (default: the top one)
   -gap       space between devices for wires (default: 2 um)
   -pins      layer of the pins (default: metal1)
   -nmos      the PDK's device for transistors that are only called nmos
   -pmos      the same for pmos
   -wires     no: don't show which wires are missing (default: yes)

   The PDK draws each device in the size of the netlist. PMOS go above, NMOS below, the
   others to the right, and devices that share nets go next to each other. Circuits used
   in the circuit are laid out too, each in a cell of its own.

   If the cell has devices already, this updates it: new devices are added below, devices
   with another size are replaced where they are, and all others stay as you placed them.
   Devices that are no longer in the netlist are only listed: delete them yourself.

   Undo takes back the changes in the top cell. Nothing is saved: use File > Save.

   Example:  layout::schematic -netlist D:/work/inverter.spc
}

namespace eval ::layout {
   # the netlist of the last time
   variable netlist
   if {![info exists netlist]} { set netlist {} }
   # what nmos and pmos mean in a netlist without a PDK's names, for each PDK
   variable plain_mos {
      sky130 {n sky130_fd_pr__nfet_01v8 p sky130_fd_pr__pfet_01v8}
   }
}

proc ::layout::schematic {args} {
   variable netlist
   variable last
   set o [options schematic {-netlist {} -cell {} -gap {} -pins metal1 -nmos {} -pmos {}
      -wires yes} $args]
   if {![string is boolean -strict [dict get $o -wires]]} {
      error "schematic: -wires must be yes or no"
   }
   set file [netlist_file schematic [dict get $o -netlist]]
   set gap [dict get $o -gap]
   if {$gap eq {}} { set gap [expr {round(2 / [::magic::cif scale out])}] }
   distance schematic -gap $gap
   set pins [layer [dict get $o -pins]]
   pdk
   set nl [netlist_read $file]
   set top [netlist_top $nl [dict get $o -cell]]
   set netlist $file

   hide_missing
   set notes {}
   set back [lindex [::magic::cellname list window] 0]
   set report {}
   set bad [catch {
      # the circuits in this one first
      foreach c [netlist_order $nl $top] {
         ::magic::load [circuit_cell $nl $c] -silent
         # the PDK's scripts need a box
         if {[catch {::magic::box values} b] || [llength $b] != 4} { ::magic::box values 0 0 1 1 }
         lassign [schematic_devices $nl $c $o] devices said
         lappend notes {*}$said
         lappend report [schematic_place $nl $c $devices $gap $pins]
         if {$c ne $top} { set last {} }
      }
   } msg opts]
   if {$bad} {
      if {$back ne {}} { ::magic::load $back -silent }
      return -options $opts $msg
   }
   ::magic::view
   set out [join $report \n]
   foreach n [lsort -unique $notes] { append out "\n  $n" }
   if {[dict get $o -wires]} { append out \n[missing_wires] }
   return $out
}

# The netlist to read: the given one, or that of the last time.

proc ::layout::netlist_file {tool given} {
   variable netlist
   if {$given eq {}} { set given $netlist }
   if {$given eq {}} { error "$tool: which netlist? Give -netlist once" }
   set given [file normalize $given]
   if {![file isfile $given]} { error "$tool: there is no file $given" }
   return $given
}

# ---- Which circuits ----------------------------------------------------------------------

# The circuits a circuit uses.

proc ::layout::circuit_uses {nl c} {
   set out {}
   foreach d [dict get $nl circuits $c devices] {
      set t [dict get $d type]
      if {[dict get $d letter] ne {x}} continue
      set t [circuit_named $nl $t]
      if {$t ne {} && $t ni $out} { lappend out $t }
   }
   return $out
}

proc ::layout::circuit_named {nl name} {
   if {$name eq {}} { return {} }
   foreach c [dict keys [dict get $nl circuits]] {
      if {$c ne {} && [string equal -nocase $c $name]} { return $c }
   }
   return {}
}

# The name of a circuit's cell. The devices outside of any .subckt get the name of the file.

proc ::layout::circuit_cell {nl c} {
   return [clean_name [expr {$c eq {} ? [dict get $nl name] : $c}]]
}

# The circuit to lay out. A test circuit has sources and one circuit: that one.

proc ::layout::netlist_top {nl given} {
   set all [dict keys [dict get $nl circuits]]
   if {$given ne {}} {
      foreach c $all {
         if {[string equal -nocase [circuit_cell $nl $c] [clean_name $given]]} { return $c }
      }
      error "schematic: the netlist has no circuit \"$given\" ([circuit_list $nl $all])"
   }
   set parts {}
   foreach d [dict get $nl circuits {} devices] {
      if {[dict get $d letter] in {x m r c l d q}} { lappend parts $d }
   }
   if {[llength $parts] == 1} {
      set c [circuit_named $nl [dict get [lindex $parts 0] type]]
      if {$c ne {}} { return $c }
   }
   if {[llength $parts]} { return {} }
   # no devices outside: a .subckt that no other one uses
   set used {}
   foreach c $all { lappend used {*}[circuit_uses $nl $c] }
   set tops {}
   foreach c $all { if {$c ne {} && $c ni $used} { lappend tops $c } }
   if {[llength $tops] == 1} { return [lindex $tops 0] }
   if {$tops eq {}} { error "schematic: the netlist has no devices" }
   error "schematic: say which circuit with -cell ([circuit_list $nl $tops])"
}

proc ::layout::circuit_list {nl circuits} {
   return [join [lmap c $circuits {
      if {$c eq {} && [dict get $nl circuits {} devices] eq {}} continue
      circuit_cell $nl $c
   }] {, }]
}

# A circuit and all it uses, each after those it uses.

proc ::layout::netlist_order {nl c {above {}}} {
   if {$c in $above} { error "schematic: the circuit $c uses itself" }
   set out {}
   foreach u [circuit_uses $nl $c] {
      foreach x [netlist_order $nl $u [concat $above [list $c]]] {
         if {$x ni $out} { lappend out $x }
      }
   }
   lappend out $c
   return $out
}

# ---- Its devices and pins ----------------------------------------------------------------

# One net has one name: SPICE doesn't tell a from A, and 0 is gnd.

proc ::layout::net_key {net} {
   set net [string tolower $net]
   return [expr {$net eq {0} ? {gnd} : $net}]
}

# A net that is the same in every circuit, as supplies in drawings are.

proc ::layout::net_is_global {nl net} {
   set k [net_key $net]
   return [expr {$k in [dict get $nl globals] || [regexp {^[ad]?(?:gnd|vdd|vss|vcc|vee)[ad]?!?$} $k]}]
}

# The pins of a circuit's cell: those of the .subckt, and the supplies it uses. Outside of a
# .subckt: every net with a name of its own (not int3, ext4, n1, 7).

proc ::layout::circuit_pins {nl c} {
   set circuit [dict get $nl circuits $c]
   set out {}
   set seen {}
   foreach p [dict get $circuit pins] {
      if {[net_key $p] ni $seen} { lappend out $p; lappend seen [net_key $p] }
   }
   foreach d [dict get $circuit devices] {
      if {[dict get $d letter] ni {x m r c l d q}} continue
      set nets [dict get $d nodes]
      # the supplies of a circuit in it
      set u [circuit_named $nl [dict get $d type]]
      if {$u ne {}} {
         foreach p [circuit_pins $nl $u] { if {[net_is_global $nl $p]} { lappend nets $p } }
      }
      foreach n $nets {
         set k [net_key $n]
         if {$k in $seen} continue
         if {[net_is_global $nl $n] || ($c eq {}
               && ![regexp {^(?:(?:int|ext|net|n|node)_?)?\d+$|#} $k])} {
            lappend out [expr {$n eq {0} ? {GND} : $n}]
            lappend seen $k
         }
      }
   }
   return $out
}

# What a device's type is: {circuit name}, {device name}, {cell name}, {source {}}, or
# {none why}.

proc ::layout::device_kind {nl d o} {
   variable plain_mos
   set letter [dict get $d letter]
   set type [dict get $d type]
   if {$letter ni {x m r c l d q}} { return {source {}} }
   if {$letter eq {x}} {
      set c [circuit_named $nl $type]
      if {$c ne {}} { return [list circuit $c] }
   }
   set p [pdk_device $type]
   if {$p ne {}} { return [list device $p] }
   if {[regexp -nocase {^([np])(?:mos|fet|ch)(?:_?\d)?$} $type - np] && $letter in {x m}} {
      set np [string tolower $np]
      set to [dict get $o -${np}mos]
      if {$to eq {} && [dict exists $plain_mos [pdk] $np]} {
         set to [dict get $plain_mos [pdk] $np]
      }
      if {$to eq {}} { return [list none "$type is no device of the PDK: give -${np}mos"] }
      set p [pdk_device $to]
      if {$p eq {}} { error "schematic: the PDK has no device \"$to\"" }
      return [list device $p "$type is taken as $p"]
   }
   if {$letter eq {x} && [clean_name $type] eq $type && [cell_found $type]} {
      return [list cell $type]
   }
   if {$letter in {r c l}} {
      set what [dict get {r resistor c capacitor l inductor} $letter]
      return [list none "a $what of $type: use one of the PDK's in the schematic"]
   }
   return [list none "the PDK has no device \"$type\", and there is no cell of that name"]
}

# Is there a cell of this name, in memory or in a file Magic finds?

proc ::layout::cell_found {name} {
   if {[::magic::cellname list exists $name] eq $name} { return 1 }
   set back [lindex [::magic::cellname list window] 0]
   catch { ::magic::load $name -fail -silent }
   if {$back ne {}} { ::magic::load $back -silent }
   return [expr {[::magic::cellname list exists $name] eq $name}]
}

# The devices of a circuit, ready to place, and notes for the user. Each: {name M1 cell name
# gen device set {settings} group n|p|other nets {..}}; one with m=3 that is no transistor of
# the PDK is there three times: X1, X1_2, X1_3.

proc ::layout::schematic_devices {nl c o} {
   set out {}
   set notes {}
   set names {}
   set sources {}
   set circuit [dict get $nl circuits $c]
   foreach d [dict get $circuit devices] {
      lassign [device_kind $nl $d $o] kind what note
      set name [clean_name [dict get $d name]]
      if {$note ne {}} { lappend notes $note }
      if {$kind eq {source}} { lappend sources $name; continue }
      if {$kind eq {none}} { lappend notes "$name is not placed: $what"; continue }
      set params [dict get $d params]
      set values [dict get $circuit params]
      set new [dict create name $name gen {} set {} group other nets \
         [lmap n [dict get $d nodes] {net_key $n}]]
      set copies 1
      if {[catch {
         if {$kind eq {device}} {
            set settings [pdk_settings $what $params $values]
            dict set new gen $what
            set defaults [::[pdk]::${what}_defaults]
            if {[dict exists $defaults nocell]} {
               # a cell of the PDK as it is: only the number of them counts
               if {![cell_found $what]} { error "the PDK has no layout of $what" }
               dict set new gen {}
               dict set new cell $what
               if {[dict exists $settings nx]} { set copies [dict get $settings nx] }
            } else {
               dict set new set $settings
               lassign [pdk_cell $what $settings] cell
               dict set new cell $cell
               if {[regexp -nocase {nfet|nmos} $what]} { dict set new group n }
               if {[regexp -nocase {pfet|pmos} $what]} { dict set new group p }
            }
         } else {
            dict set new cell [expr {$kind eq {circuit} ? [circuit_cell $nl $what] : $what}]
            if {[dict exists $params m]} {
               set copies [spice_number [dict get $params m] $values]
               if {$copies != round($copies) || $copies < 1 || $copies > 10000} {
                  error "m=[dict get $params m] is not a count"
               }
               set copies [expr {round($copies)}]
            }
            set more [dict remove $params m mult]
            if {$kind eq {circuit} && $more ne {}} {
               lappend notes "$name gives $what its own [join [dict keys $more] {, }]: the\
                  cell [dict get $new cell] has the values of its .subckt"
            }
         }
      } msg]} {
         lappend notes "$name is not placed: $msg"
         continue
      }
      for {set i 1} {$i <= $copies} {incr i} {
         set n [expr {$i == 1 ? $name : "${name}_$i"}]
         if {[string tolower $n] in $names} {
            lappend notes "$n is in the netlist twice: number the components first"
            break
         }
         lappend names [string tolower $n]
         dict set new name $n
         lappend out $new
      }
   }
   if {$sources ne {}} { lappend notes "not for the layout: [join $sources {, }]" }
   return [list $out $notes]
}

# ---- The layout --------------------------------------------------------------------------

# The cells in the cell you edit: {name cell name cell ...}.

proc ::layout::cells_here {} {
   ::magic::select top cell
   set out {}
   foreach u [::magic::instance list children] {
      set u [regsub {\\?\[.*$} $u {}]
      if {![dict exists $out $u]} { dict set out $u [::magic::instance list celldef $u] }
   }
   ::magic::select clear
   return $out
}

# The pins of the cell you edit.

proc ::layout::pins_here {} {
   set out {}
   set i [::magic::port first]
   while {[string is integer -strict $i] && $i >= 0} {
      lappend out [::magic::port $i name]
      set i [::magic::port $i next]
   }
   return $out
}

proc ::layout::schematic_place {nl c devices gap pins} {
   set cell [circuit_cell $nl $c]
   set here [cells_here]
   # Before drawing: devices that are there with other settings, {name cell why}
   set changes {}
   set new {}
   set kept 0
   foreach d $devices {
      set name [dict get $d name]
      if {![dict exists $here $name]} { lappend new $d; continue }
      set is [dict get $here $name]
      set gen [dict get $d gen]
      set to [dict get $d cell]
      if {$gen ne {} && [cell_property $is gencell] eq $gen} {
         # keep what the user set in the PDK's own window
         set old [cell_property $is parameters]
         lassign [pdk_cell $gen [dict get $d set] $old] to
      }
      if {$to eq $is} { incr kept } else { lappend changes [list $name $to] }
   }
   set gone {}
   set names [lmap d $devices {dict get $d name}]
   foreach u [dict keys $here] { if {$u ni $names} { lappend gone $u } }

   set want [circuit_pins $nl $c]
   set have [pins_here]
   set keys [lmap p $have {net_key $p}]
   set addpins {}
   foreach p $want { if {[net_key $p] ni $keys} { lappend addpins $p } }
   set keys [lmap p $want {net_key $p}]
   set oldpins {}
   foreach p $have { if {[net_key $p] ni $keys} { lappend oldpins $p } }
   set fresh [expr {$here eq {} && $have eq {}}]

   set placed [concat [dict values $here] [lmap x $changes {lindex $x 1}] \
      [lmap d $new {dict get $d cell}]]
   set own [own_errors $placed $cell]

   set text [run schematic {
      foreach x $changes { replace_cell {*}$x }
      set area [expr {$fresh ? {} : [cell_area]}]
      if {$new ne {}} {
         set sizes {}
         foreach d $new {
            set k [dict get $d cell]
            if {![dict exists $sizes $k]} { dict set sizes $k [cell_size $k] }
         }
         lassign [schematic_rows $new $sizes $gap] places height
         lassign [expr {$area eq {} ? [list 0 0] \
            : [list [lindex $area 0] [expr {[lindex $area 1] - $gap - $height}]]}] x0 y0
         foreach p $places {
            lassign $p name k x y
            place_cell $name $k [expr {$x0 + $x}] [expr {$y0 + $y}]
         }
         set area [cell_area]
      }
      if {$addpins ne {}} {
         if {$area eq {}} { set area {0 0 0 0} }
         set size [expr {max([width $pins], round(0.5 / [::magic::cif scale out]))}]
         set x [expr {[lindex $area 0] - $gap - $size}]
         # from the top; in an update below what is there
         set y [expr {$fresh ? [lindex $area 3] - $size : [lindex $area 1] - $gap - $size}]
         set n [::magic::port last]
         if {![string is integer -strict $n]} { set n -1 }
         foreach p $addpins {
            paint $pins $x $y [expr {$x + $size}] [expr {$y + $size}]
            ::magic::label $p center $pins
            ::magic::port make [incr n]
            incr y [expr {-$size - max($size, [spacing $pins])}]
         }
      }
      set area [cell_area]
      if {$area eq {}} { error "there is nothing to place" }
      set text [schematic_errors $area $own]
      # show what is in the cells
      set_box $area
      ::magic::expand
      ::magic::select clear
      set text
   }]

   set said "[llength $new] devices placed"
   if {!$fresh} { append said ", [llength $changes] changed, $kept as before" }
   append said ", [llength $addpins] pins"
   set out "schematic: $cell: $said; $text"
   if {$changes ne {}} { append out "\n  changed: [join [lmap x $changes {lindex $x 0}] {, }]" }
   if {$gone ne {}} { append out "\n  not in the netlist: [join $gone {, }]" }
   if {$oldpins ne {}} { append out "\n  pins not in the netlist: [join $oldpins {, }]" }
   return $out
}

# The design-rule errors in an area, those that the placed cells have themselves apart: the PDK
# draws some devices with too little metal on a pin, which the wire to it adds. Inside
# layout::run.

proc ::layout::schematic_errors {area own} {
   set in {}
   set out {}
   foreach e [errors $area] {
      set why [lindex $e 0]
      if {$why in $own} { lappend in $why } else { lappend out $why }
   }
   set text [expr {$out eq {} ? {no design-rule errors there} : "design-rule errors there:"}]
   foreach e $out { append text "\n  $e" }
   if {$in ne {}} {
      append text "\n  in the devices themselves, often until they are wired: [join $in {; }]"
   }
   return $text
}

# The design rules that some cells break on their own. The window shows `back` again then.

proc ::layout::own_errors {cells back} {
   set u [::magic::units]
   ::magic::units internal
   set out {}
   set bad [catch {
      foreach c [lsort -unique $cells] {
         ::magic::load $c -silent
         set area [cell_area]
         if {$area eq {}} continue
         foreach e [errors $area] {
            if {[lindex $e 0] ni $out} { lappend out [lindex $e 0] }
         }
      }
   } msg opts]
   ::magic::select clear
   ::magic::load $back -silent
   ::magic::units {*}$u
   if {$bad} { return -options $opts $msg }
   return $out
}

# A property of a cell, {} if it has none of that name.

proc ::layout::cell_property {cell name} {
   foreach p [::magic::cellname list property $cell] {
      if {[lindex $p 0] eq $name} { return [lindex $p 1] }
   }
   return {}
}

# The area of the whole cell you edit, {} if it is empty. Inside layout::run.

proc ::layout::cell_area {} {
   ::magic::select clear
   ::magic::select top cell
   set b [::magic::box values]
   ::magic::select clear
   if {[lindex $b 0] >= [lindex $b 2] || [lindex $b 1] >= [lindex $b 3]} { return {} }
   return $b
}

proc ::layout::cell_size {cell} {
   set_box {0 0 0 0}
   set u [::magic::getcell $cell]
   if {$u eq {}} { error "the cell $cell can't be placed" }
   lassign [cell_box $u] x1 y1 x2 y2
   ::magic::delete
   return [list [expr {$x2 - $x1}] [expr {$y2 - $y1}]]
}

proc ::layout::place_cell {name cell x y {orient 0}} {
   set_box [list $x $y $x $y]
   set u [::magic::getcell $cell $orient]
   if {$u eq {}} { error "the cell $cell can't be placed at $x $y" }
   ::magic::identify $name
   lassign [cell_box $name] a b
   if {$a != $x || $b != $y} { ::magic::move to $x $y }
}

proc ::layout::replace_cell {name cell} {
   lassign [cell_box $name] x y
   set orient 0
   catch { set orient [::magic::instance list orientation $name] }
   if {$orient eq {}} { set orient 0 }
   ::magic::delete
   place_cell $name $cell $x $y $orient
}

# Where the devices go: {{name cell x y} ...} from 0 0 up, and the height. NMOS below, PMOS
# above, the others to the right; rows as wide as the whole is high, about.

proc ::layout::schematic_rows {devices sizes gap} {
   set n {}; set p {}; set other {}
   foreach d $devices { lappend [dict get $d group] $d }
   set n [by_shared_nets $n]
   set p [by_shared_nets $p $n]
   set other [by_shared_nets $other [concat $n $p]]
   set out {}
   set y 0
   set right 0
   foreach {group up} [list $n 0 $p 1] {
      if {$group eq {}} continue
      if {$y > 0} { incr y $gap }   ;# room for wires between NMOS and PMOS
      lassign [pack_rows $group $sizes $gap $up] places w h
      foreach x $places {
         lassign $x name cell a b
         lappend out [list $name $cell $a [expr {$y + $b}]]
      }
      set right [expr {max($right, $w)}]
      incr y [expr {$h + $gap}]
   }
   set height [expr {max(0, $y - $gap)}]
   if {$other ne {}} {
      set x0 [expr {$right > 0 ? $right + 2 * $gap : 0}]
      lassign [pack_rows $other $sizes $gap 1] places w h
      foreach x $places {
         lassign $x name cell a b
         lappend out [list $name $cell [expr {$x0 + $a}] $b]
      }
      set height [expr {max($height, $h)}]
   }
   return [list $out $height]
}

# Rows of devices: {places width height}. `up`: the first row is the lowest one.

proc ::layout::pack_rows {devices sizes gap up} {
   set area 0.0
   set widest 0
   foreach d $devices {
      lassign [dict get $sizes [dict get $d cell]] w h
      set area [expr {$area + double($w + $gap) * ($h + $gap)}]
      set widest [expr {max($widest, $w)}]
   }
   # twice as wide as high: a transistor row has its wires along x
   set limit [expr {max($widest, round(sqrt(2 * $area)))}]
   set rows {}
   set row {}
   set x 0
   foreach d $devices {
      lassign [dict get $sizes [dict get $d cell]] w h
      if {$row ne {} && $x + $w > $limit} { lappend rows $row; set row {}; set x 0 }
      lappend row [list [dict get $d name] [dict get $d cell] $x $h]
      incr x [expr {$w + $gap}]
   }
   lappend rows $row
   if {!$up} { set rows [lreverse $rows] }
   set out {}
   set y 0
   set width 0
   foreach row $rows {
      set high 0
      foreach r $row {
         lassign $r name cell x h
         lappend out [list $name $cell $x $y]
         set high [expr {max($high, $h)}]
         set width [expr {max($width, $x + [lindex [dict get $sizes $cell] 0])}]
      }
      incr y [expr {$high + $gap}]
   }
   return [list $out $width [expr {$y - $gap}]]
}

# An order in which devices that share nets are neighbours. With `others`, placed before, each
# device goes to about where those with its nets are.

proc ::layout::by_shared_nets {devices {others {}}} {
   set n [llength $devices]
   if {$n < 2} { return $devices }
   # what nets are worth: one that joins few devices says more
   foreach d [concat $devices $others] {
      foreach k [lsort -unique [dict get $d nets]] { incr count($k) }
   }
   if {$others ne {}} {
      set i 0
      foreach d $others {
         foreach k [lsort -unique [dict get $d nets]] { lappend at($k) $i }
         incr i
      }
      set rank {}
      set j 0
      foreach d $devices {
         set sum 0.0; set weight 0.0
         foreach k [lsort -unique [dict get $d nets]] {
            if {![info exists at($k)]} continue
            foreach i $at($k) {
               set w [expr {1.0 / ($count($k) * $count($k))}]
               set sum [expr {$sum + $i * $w}]
               set weight [expr {$weight + $w}]
            }
         }
         lappend rank [list $d [expr {$weight > 0 ? $sum / $weight : $j}]]
         incr j
      }
      return [lmap r [lsort -real -index 1 $rank] {lindex $r 0}]
   }
   set left [lassign $devices now]
   set out [list $now]
   while {[llength $left]} {
      set best -1.0
      set pick 0
      set i 0
      foreach d $left {
         set v 0.0
         foreach k [lsort -unique [dict get $d nets]] {
            if {$k in [dict get $now nets]} { set v [expr {$v + 1.0 / $count($k)}] }
         }
         # the same size too: they line up
         if {[dict get $d cell] eq [dict get $now cell]} { set v [expr {$v + 0.1}] }
         if {$v > $best} { set best $v; set pick $i }
         incr i
      }
      set now [lindex $left $pick]
      lappend out $now
      set left [lreplace $left $pick $pick]
   }
   return $out
}
