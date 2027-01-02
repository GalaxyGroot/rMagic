# SPDX-License-Identifier: MIT

layout::tool layout::missing_wires -menu "Show Missing Wires" -help {
   Compare the wires with the netlist, and draw a line for each wire that is missing.
   layout::missing_wires ?-netlist file?

   -netlist   the netlist (default: that of the last Schematic to Layout)

   The lines are marks, not layout: they are not saved, and stay where they are if you move
   a device. Run this again after drawing. With the box on a line, `feedback why` tells its
   net. Nets that are joined but should not be are listed.

   Two labels of one name on separate wires are a missing wire too.
}
layout::tool layout::hide_missing -menu "Hide Missing Wires" -help {
   Take the lines of Show Missing Wires away.
}

proc ::layout::hide_missing {} {
   ::magic::feedback clear "missing wire"
   return {}
}

proc ::layout::missing_wires {args} {
   set o [options missing_wires {-netlist {}} $args]
   set nl [netlist_read [netlist_file missing_wires [dict get $o -netlist]]]
   set cell [lindex [::magic::cellname list window] 0]
   set circuit {}
   set found 0
   foreach c [dict keys [dict get $nl circuits]] {
      if {[circuit_cell $nl $c] eq $cell} { set circuit $c; set found 1 }
   }
   if {!$found} {
      error "missing_wires: the netlist has no circuit \"$cell\", the cell in the window"
   }
   hide_missing
   set marks [::magic::feedback count]
   lassign [layout_nets $cell] root ports pieces uses
   # (the extractor leaves marks for its warnings)
   if {$marks == 0} { ::magic::feedback clear }

   # where each net of the netlist is in the layout: {net {{x y pin root} ...}}
   set terms {}
   set absent {}
   foreach p [dict get $ports {}] {
      lassign $p label x y
      dict lappend terms [net_key $label] [list $x $y $label [find_root root $label]]
   }
   set o {-nmos {} -pmos {}}
   foreach d [dict get $nl circuits $circuit devices] {
      if {[catch {device_kind $nl $d $o} kind]} { set kind {device {}} }
      lassign $kind kind what
      if {$kind eq {source}} continue
      set name [clean_name [dict get $d name]]
      if {![dict exists $ports $name]} {
         if {$kind ne {none}} { lappend absent $name }
         continue
      }
      # its copies too (m=3)
      set copies [list $name]
      for {set i 2} {[dict exists $ports ${name}_$i]} {incr i} { lappend copies ${name}_$i }
      if {$kind eq {circuit}} {
         set nets [dict get $d nodes]
         set labels [dict get $nl circuits $what pins]
         # its supplies are not in the line
         foreach p [circuit_pins $nl $what] {
            if {$p ni $labels} { lappend labels $p; lappend nets $p }
         }
         set labels [lmap l $labels {list $l}]
      } else {
         set nets [dict get $d nodes]
         set labels {}
         # which device nmos stands for is told by the cell
         set gen [cell_property [dict get $uses $name] gencell]
         if {$gen ne {}} { set labels [pdk_pins $gen] }
         if {$labels ne {}} {
            set labels [lmap l $labels {list $l starts}]
         } else {
            # the cell's own pins, in the order of their numbers
            set labels [lmap p [lsort -unique -integer -index 3 [dict get $ports $name]] {
               list [lindex $p 0]
            }]
         }
      }
      foreach net $nets l $labels {
         if {$net eq {} || $l eq {}} continue
         lassign $l label starts
         foreach u $copies {
            foreach p [dict get $ports $u] {
               lassign $p is x y
               if {$starts ne {}} {
                  if {![regexp "^${label}(?:\[0-9\]*|_\[0-9_\]+|\[0-9\]+_\[0-9\]+)\$" $is]} continue
                  # R1 is not R10: a resistor's own numbers come after _
                  if {[regexp {\d$} $label] && ![regexp "^${label}(?:_|\$)" $is]} continue
               } elseif {[net_key $is] ne [net_key $label]} continue
               dict lappend terms [net_key $net] \
                  [list $x $y $u/$is [find_root root $u/$is]]
            }
         }
      }
   }

   # a line for each wire: the shortest ones that join all pieces of a net
   set u [::magic::units]
   ::magic::units internal
   set total 0
   set lines {}
   set nets_of {}
   set bad [catch {
      foreach net [lsort -dictionary [dict keys $terms]] {
         set wires [shortest_wires [dict get $terms $net]]
         foreach w $wires {
            lassign $w a b
            lassign $a x1 y1 from
            lassign $b x2 y2 to
            incr total
            if {$x1 == $x2 && $y1 == $y2} { incr x2 }
            # (in the blue of pins: white is hard to see on a light background)
            ::magic::feedback add "missing wire $net: $from to $to" ports $x1 $y1 $x2 $y2
         }
         if {$wires ne {}} {
            set some [lmap w [lrange $wires 0 3] {return -level 0 "[lindex $w 0 2] - [lindex $w 1 2]"}]
            if {[llength $wires] > 4} { lappend some ... }
            lappend lines "$net: [llength $wires] ([join $some {, }])"
         }
         foreach t [dict get $terms $net] {
            dict set nets_of [lindex $t 3] $net [lindex $t 2]
         }
      }
   } msg opts]
   ::magic::units {*}$u
   if {$bad} { return -options $opts $msg }

   set out [expr {$total ? "missing_wires: $total to draw in $cell"
      : "missing_wires: all wires of the netlist are there in $cell"}]
   foreach l $lines { append out "\n  $l" }
   foreach {r nets} $nets_of {
      if {[dict size $nets] < 2} continue
      set some [lmap {n pin} $nets {return -level 0 "$n at $pin"}]
      append out "\n  joined, but not in the netlist: [join $some {, }]"
   }
   foreach p $pieces { append out "\n  the label $p is on wires that are not joined" }
   if {$absent ne {}} { append out "\n  not in the layout: [join $absent {, }]" }
   return $out
}

# The fewest and shortest lines that join places {x y name root} of different roots.

proc ::layout::shortest_wires {terms} {
   set roots {}
   foreach t $terms { dict set roots [lindex $t 3] {} }
   if {[dict size $roots] < 2} { return {} }
   set out {}
   # from the first piece on, always the place nearest to what is joined
   set done {}
   set near {}
   set first [lindex $terms 0 3]
   set left {}
   foreach t $terms {
      if {[lindex $t 3] eq $first} { lappend done $t } else { lappend left $t }
   }
   set added $done
   while {$left ne {}} {
      set best {}
      set i 0
      foreach t $left {
         lassign $t x y
         set b [expr {$i < [llength $near] ? [lindex $near $i] : {}}]
         foreach a $added {
            set dist [expr {abs([lindex $a 0] - $x) + abs([lindex $a 1] - $y)}]
            if {$b eq {} || $dist < [lindex $b 0]} { set b [list $dist $a] }
         }
         if {$i < [llength $near]} { lset near $i $b } else { lappend near $b }
         if {$best eq {} || [lindex $b 0] < [lindex $best 0]} { set best [list [lindex $b 0] $i] }
         incr i
      }
      set i [lindex $best 1]
      set t [lindex $left $i]
      lappend out [list [lindex $near $i 1] $t]
      # all places of that piece are joined now
      set added {}
      set rest {}
      set rnear {}
      foreach x $left n $near {
         if {[lindex $x 3] eq [lindex $t 3]} { lappend added $x } else {
            lappend rest $x
            lappend rnear $n
         }
      }
      set left $rest
      set near $rnear
   }
   return $out
}

# ---- What is joined in the layout --------------------------------------------------------

# Ask Magic's extractor: {root ports pieces uses}. `root` is a union-find of the names of wires
# (M1/D is pin D of M1); ports are {instance {{label x y number} ...}}, those of the cell
# itself under {}; pieces are labels that are on more than one wire; uses {instance cell}.

proc ::layout::layout_nets {cell} {
   set dir {}
   foreach v {TMPDIR TEMP TMP} {
      if {[info exists ::env($v)] && [file isdirectory $::env($v)]} { set dir $::env($v); break }
   }
   if {$dir eq {}} { set dir /tmp }
   set base [file join [file normalize $dir] rmagic-wires-[pid]]
   set i 0
   while {[file exists $base-$i]} { incr i }
   set dir $base-$i
   file mkdir $dir
   set old [::magic::extract list path]
   ::magic::extract path $dir
   set bad [catch {
      ::magic::extract all
      if {![file isfile [file join $dir $cell.ext]]} {
         error "missing_wires: Magic could not extract $cell"
      }
      set read {}
      set result [read_wires $dir $cell]
   } msg opts]
   ::magic::extract path [expr {$old eq {} ? {none} : $old}]
   file delete -force $dir
   if {$bad} { return -options $opts $msg }
   return $result
}

proc ::layout::find_root {var name} {
   upvar 1 $var root
   set r $name
   while {[dict exists $root $r]} { set r [dict get $root $r] }
   # shorter ways for the next time
   while {$name ne $r} {
      set next [dict get $root $name]
      dict set root $name $r
      set name $next
   }
   return $r
}

proc ::layout::join_names {var a b} {
   upvar 1 $var root
   set a [find_root root $a]
   set b [find_root root $b]
   if {$a ne $b} { dict set root $a $b }
}

# An .ext file: {joins {a b ...} ports {{label x y number} ...} uses {{name cell a b c d e f}
# ...} pieces {label ...}}.

proc ::layout::read_ext {dir cell} {
   set path [file join $dir $cell.ext]
   set out [dict create joins {} ports {} uses {} pieces {} substrate {}]
   if {![file isfile $path]} { return $out }
   set f [open $path r]
   fconfigure $f -encoding iso8859-1
   set text [read $f]
   close $f
   set nodes {}
   foreach line [split $text \n] {
      if {![regexp {^(port|node|substrate|equiv|merge|use) (.*)} $line - key rest]} continue
      set w [lmap {- a b} [regexp -all -inline {"([^"]*)"|(\S+)} $rest] {
         return -level 0 [expr {$b eq {} ? $a : $b}]
      }]
      switch -- $key {
         port {
            lassign $w label n x1 y1 x2 y2
            dict lappend out ports \
               [list $label [expr {($x1 + $x2) / 2}] [expr {($y1 + $y2) / 2}] $n]
         }
         node {
            set n [lindex $w 0]
            if {[dict exists $nodes $n]} { dict lappend out pieces $n }
            dict set nodes $n {}
         }
         substrate { dict set out substrate [lindex $w 0] }
         equiv - merge { dict lappend out joins {*}[lrange $w 0 1] }
         use {
            lassign $w def name
            # (an array: only its first one)
            set name [regsub {\[.*$} $name {}]
            dict lappend out uses [list $name $def {*}[lrange $w 2 7]]
         }
      }
   }
   return $out
}

proc ::layout::read_wires {dir cell} {
   set files {}
   set root {}
   set ports {{} {}}
   set uses {}
   set pieces {}
   # {path of the instance, its cell}
   set todo [list [list {} $cell]]
   while {$todo ne {}} {
      set todo [lassign $todo next]
      lassign $next path def
      if {![dict exists $files $def]} { dict set files $def [read_ext $dir $def] }
      set e [dict get $files $def]
      foreach {a b} [dict get $e joins] { join_names root $path$a $path$b }
      set own [dict get $e substrate]
      foreach u [dict get $e uses] {
         lassign $u name d a b c dd ee ff
         lappend todo [list $path$name/ $d]
         if {![dict exists $files $d]} { dict set files $d [read_ext $dir $d] }
         # all lie in one substrate
         set s [dict get $files $d substrate]
         if {$own ne {} && $s ne {}} { join_names root $path$own $path$name/$s }
         if {$path ne {}} continue
         dict set uses $name $d
         dict set ports $name [lmap p [dict get $files $d ports] {
            lassign $p label x y n
            list $label [expr {$a * $x + $b * $y + $c}] [expr {$dd * $x + $ee * $y + $ff}] $n
         }]
      }
      if {$path eq {}} {
         dict set ports {} [dict get $e ports]
         set pieces [lsort -unique [dict get $e pieces]]
      }
   }
   return [list $root $ports $pieces $uses]
}
