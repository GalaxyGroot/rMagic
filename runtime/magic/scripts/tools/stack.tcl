# SPDX-License-Identifier: MIT

layout::tool layout::stack -menu "Stacked Path" -form {
   {-from "Lowest layer" layer "that of the last time"}
   {-to "Highest layer" layer "that of the last time"}
   {-points "Points: x1 y1 x2 y2 ..." text "the box is the path"}
   {-width "Width, with points" number "the smallest allowed"}
} -help {
   Draw a path on several layers at once, joined by contacts along it.
   layout::stack -from layer -to layer ?-points {x1 y1 x2 y2 ...}? ?-width n?

   -from, -to   the lowest and the highest layer; the layers between them are added.
                The next time they can be left out
   -points      the middle line, along x and y only; without it, the box is the path
   -width       width of the path (default: the smallest that holds the contacts)

   Layers of the path that are there already are joined. Nothing is drawn if it would harm
   other layers, or if the technology doesn't allow these contacts on top of each other.

   Example:  box 0 0 100 10; layout::stack -from metal1 -to metal2
}

namespace eval ::layout {
   variable stack_layers
   if {![info exists stack_layers]} { set stack_layers {} }
}

proc ::layout::stack {args} {
   variable stack_layers
   set o [options stack {-from {} -to {} -points {} -width {}} $args]
   set from [dict get $o -from]
   set to [dict get $o -to]
   if {$from eq {} && $to eq {}} { lassign $stack_layers from to }
   if {$from eq {} || $to eq {}} {
      error "stack: say which layers once, such as: layout::stack -from metal1 -to metal2"
   }
   lassign [layers_between $from $to] layers cuts
   set points [dict get $o -points]
   set w [dict get $o -width]
   if {$w ne {}} { distance stack -width $w }

   # what the contacts need: {contact its width, its margin}
   set min 1
   set edge 0
   set unknown {}
   foreach l $layers { set min [expr {max($min, [width $l])}] }
   foreach c $cuts a [lrange $layers 0 end-1] b [lrange $layers 1 end] {
      set m [expr {max([margin $c $a], [margin $c $b])}]
      set cut [rule width $c]
      if {$cut == 0} { lappend unknown $c }
      set edge [expr {max($edge, $m)}]
      set min [expr {max($min, $cut + 2 * $m)}]
   }

   if {$points eq {}} {
      if {$w ne {}} { error "stack: without -points the box gives the width" }
      set b [box]
      lassign $b x1 y1 x2 y2
      set w [expr {min($x2 - $x1, $y2 - $y1)}]
      set pieces [list [list $b 0 0]]
   } else {
      if {$w eq {}} {
         if {$unknown ne {}} {
            error "stack: give -width, because Magic can't tell the width of [join $unknown {, }] here"
         }
         set w $min
      }
      set line [path_offset $points 0]
      set pieces [path_boxes $line [expr {max($w, 1)}]]
   }
   if {$w < $min} { error "stack: the path is $w wide and must be at least $min" }

   # the contact of each piece, away from the edges and from the contact around a corner
   set spots {}
   set i 0
   foreach p $pieces {
      lassign $p b first last
      lassign $b x1 y1 x2 y2
      set end {}
      foreach corner [list $first $last] {
         set gap $edge
         if {$corner} {
            foreach c $cuts { set gap [expr {max($gap, [rule spacing $c $c], 1)}] }
            incr gap $w
         }
         lappend end $gap
      }
      # first and last go by the points: turn them round if the piece runs down or left
      set along [expr {$x2 - $x1 >= $y2 - $y1}]
      if {$points ne {}} {
         lassign [lrange $line [expr {2 * $i}] [expr {2 * $i + 3}]] a c d e
         set along [expr {$c == $e}]
         if {$a > $d || $c > $e} { set end [lreverse $end] }
      }
      incr i
      lappend spots [list $b $along {*}$end]
   }
   set areas {}
   foreach p $pieces { lappend areas [lindex $p 0] }

   set result [run stack {
      set cutboxes {}
      paint_clear [concat $layers $cuts] $areas {
         foreach l $layers { foreach b $areas { paint $l {*}$b } }
         set out [around $areas]
         set before [errors $out]
         set cutboxes [stack_cuts $spots $edge 0 [expr {max(1, $min - 2 * $edge)}]]
         foreach t $cutboxes { foreach c $cuts { paint $c {*}$t } }
         # a rule may want more overlap at the ends: then make the contacts shorter
         set more [overlap_missing $cutboxes $before [errors $out]]
         if {$more > 0} {
            foreach t $cutboxes {
               set_box $t
               foreach c $cuts { ::magic::contact erase $c }
               foreach l $layers { paint $l {*}$t }
            }
            set cutboxes [stack_cuts $spots $edge $more [expr {max(1, $min - 2 * $edge)}]]
            foreach t $cutboxes { foreach c $cuts { paint $c {*}$t } }
         }
         set there [layers_in $cutboxes]
         foreach c $cuts {
            if {$c ni $there} {
               error "[tech_name] doesn't allow [join $cuts { and }] on top of each other:\
                  draw two layers at a time"
            }
         }
      } -join
      return -level 0 "stack: [join $layers { + }], $w wide, at $out; [report $out]"
   }]
   set stack_layers [list $from $to]
   return $result
}

# Where the contacts go: one box for each piece that is long enough. `more` is the overlap
# that the ends need, `need` the smallest size.

proc ::layout::stack_cuts {spots edge more need} {
   set out {}
   foreach s $spots {
      lassign $s b along e1 e2
      lassign $b x1 y1 x2 y2
      set e1 [expr {max($e1, $more)}]
      set e2 [expr {max($e2, $more)}]
      if {$along} {
         incr x1 $e1; incr x2 -$e2; incr y1 $edge; incr y2 -$edge
      } else {
         incr x1 $edge; incr x2 -$edge; incr y1 $e1; incr y2 -$e2
      }
      if {$x2 - $x1 >= $need && $y2 - $y1 >= $need} { lappend out [list $x1 $y1 $x2 $y2] }
   }
   if {$out eq {}} { error "the path is too short for a contact" }
   return $out
}

proc ::layout::tech_name {} { return [::magic::tech name] }
