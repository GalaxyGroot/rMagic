# SPDX-License-Identifier: MIT

layout::tool layout::wires -menu "Parallel Wires" -form {
   {-layer "Layer" layer "that of the last time"}
   {-count "Number of wires" number "as many as fit"}
   {-width "Width" number "the smallest allowed"}
   {-space "Space" number "the smallest allowed"}
   {-points "Points: x1 y1 x2 y2 ..." text "along the box"}
} -help {
   Draw parallel wires of one layer, such as a bus.
   layout::wires -layer name ?-count n? ?-width n? ?-space n? ?-points {x1 y1 x2 y2 ...}?

   -layer    the next time it can be left out
   -width, -space   default: the smallest the design rules allow
   -points   the middle of the bus, along x and y only; the wires bend with it. Without it,
             they run along the longer side of the box, from its lower or left edge
   -count    default: as many as fit in the box; 1 with -points

   Wires of the layer that are there already are joined, and the message says so.

   Example:  box 0 0 200 40; layout::wires -layer metal1
             layout::wires -layer metal2 -count 4 -points {0 0 100 0 100 80}
}

namespace eval ::layout {
   variable wires_layer
   if {![info exists wires_layer]} { set wires_layer {} }
}

proc ::layout::wires {args} {
   variable wires_layer
   set o [options wires {-layer {} -count {} -width {} -space {} -points {}} $args]
   set name [dict get $o -layer]
   if {$name eq {}} { set name $wires_layer }
   if {$name eq {}} {
      error "wires: say which layer once, such as: layout::wires -layer metal1"
   }
   set l [layer $name]
   foreach k {-count -width -space} {
      if {[dict get $o $k] ne {}} { distance wires $k [dict get $o $k] }
   }
   set w [dict get $o -width]
   if {$w eq {}} { set w [width $l] }
   set s [dict get $o -space]
   if {$s eq {}} { set s [spacing $l] }
   if {$w < 1} { error "wires: -width must be 1 or more" }
   set n [dict get $o -count]
   if {$n eq {0}} { error "wires: -count must be 1 or more" }
   set points [dict get $o -points]
   set step [expr {$w + $s}]

   set boxes {}
   if {$points eq {}} {
      lassign [box] x1 y1 x2 y2
      set along [expr {$x2 - $x1 >= $y2 - $y1}]
      set room [expr {$along ? $y2 - $y1 : $x2 - $x1}]
      if {$n eq {}} {
         set n [expr {($room + $s) / $step}]
         if {$n < 1} { error "wires: the box is $room wide, a wire needs $w" }
      }
      for {set i 0} {$i < $n} {incr i} {
         set at [expr {$i * $step}]
         if {$along} {
            lappend boxes [list $x1 [expr {$y1 + $at}] $x2 [expr {$y1 + $at + $w}]]
         } else {
            lappend boxes [list [expr {$x1 + $at}] $y1 [expr {$x1 + $at + $w}] $y2]
         }
      }
   } else {
      if {$n eq {}} { set n 1 }
      for {set i 0} {$i < $n} {incr i} {
         set path [path_offset $points [expr {$i * $step - ($n - 1) * $step / 2}]]
         foreach p [path_boxes $path $w] { lappend boxes [lindex $p 0] }
      }
   }

   set result [run wires {
      set note {}
      if {$l in [layers_in $boxes]} { set note ", joined to $l that was there" }
      paint_clear [list $l] $boxes { foreach b $boxes { paint $l {*}$b } } -join
      set out [around $boxes]
      return -level 0 "wires: $n of $l, $w wide, $s apart, at $out$note; [report $out]"
   }]
   set wires_layer $l
   return $result
}
