# SPDX-License-Identifier: MIT

layout::tool layout::guardring -menu "Guard Ring" -form {
   {-layer "Layer" layer "that of the last time"}
   {-gap "Gap to what is inside" number "from the design rules"}
   {-width "Width" number "the smallest allowed"}
   {-contacts "With contacts" yesno yes}
} -help {
   Draw a guard ring around the selection, or around the box if nothing is selected.
   layout::guardring -layer name ?-gap n? ?-width n? ?-contacts yes|no?

   -layer      the ring's layer, such as psubstratepdiff; the next time it can be left out
   -gap        space to the ring (default: the largest spacing rule to the layers inside)
   -width      width of the ring (default: the smallest that holds a contact)
   -contacts   no: only the layer, without contacts and metal (default: yes)

   The corners get no contacts: many technologies only allow rectangular ones.
   A well is not drawn: an n-well ring needs one under it.
   Nothing is drawn if layout is in the way, such as a metal wire that crosses the ring.

   Example:  box 0 0 20 20; layout::guardring -layer psubstratepdiff -gap 4
}

namespace eval ::layout {
   variable guardring_layer
   if {![info exists guardring_layer]} { set guardring_layer {} }
}

proc ::layout::guardring {args} {
   variable guardring_layer
   set o [options guardring {-layer {} -gap {} -width {} -contacts yes} $args]
   set name [dict get $o -layer]
   if {$name eq {}} { set name $guardring_layer }
   if {$name eq {}} {
      error "guardring: say which layer once, such as: layout::guardring -layer psubstratepdiff"
   }
   set l [layer $name]
   foreach k {-gap -width} {
      if {[dict get $o $k] ne {}} { distance guardring $k [dict get $o $k] }
   }
   if {![string is boolean -strict [dict get $o -contacts]]} {
      error "guardring: -contacts must be yes or no"
   }

   # the contact to the layer above, if there is one
   set contact {}
   set note {}
   if {[dict get $o -contacts]} {
      foreach c [contact_list] {
         lassign $c n a b
         if {$l in [list $a $b]} {
            set contact $n
            set metal [expr {$a eq $l ? $b : $a}]
            break
         }
      }
      if {$contact eq {}} { set note ", without contacts ($l has none)" }
   }
   set min [width $l]
   set edge 0
   set cut 1
   if {$contact ne {}} {
      set cut [rule width $contact]
      if {$cut == 0 && [dict get $o -width] eq {}} {
         error "guardring: give -width, because Magic can't tell the width of $contact here"
      }
      set edge [expr {max([margin $contact $l], [margin $contact $metal])}]
      set min [expr {max($min, [width $metal], $cut + 2 * $edge)}]
   }
   set w [dict get $o -width]
   if {$w eq {}} { set w $min }
   if {$w < $min} { error "guardring: -width must be at least $min" }

   set inside [selection_box]
   set selected [expr {$inside ne {}}]
   if {!$selected} { set inside [box] }

   set result [run guardring {
      set gap [dict get $o -gap]
      if {$gap eq {}} {
         if {!$selected} {
            set_box $inside
            ::magic::select clear
            ::magic::select area
         }
         set here [selection_layers]
         if {!$selected} { ::magic::select clear }
         set gap 0
         foreach x $here {
            foreach y [expr {$contact eq {} ? [list $l] : [list $l $contact $metal]}] {
               set gap [expr {max($gap, [rule spacing $x $y])}]
            }
         }
         if {$gap == 0} { error "no spacing rule to what is inside: give -gap" }
      }
      set layers [expr {$contact eq {} ? [list $l] : [list $l $contact $metal]}]
      paint_clear $layers [ring_sides $inside $gap $w] {
         ring $l $inside $gap $w
         if {$contact ne {}} {
            ring $metal $inside $gap $w
            # one contact along each side. They stop before the corners, where those of two
            # sides would touch
            set end [expr {max($edge, [rule spacing $contact $contact], 1)}]
            lassign [grow $inside $gap] x1 y1 x2 y2
            lassign [grow $inside [expr {$gap + $w}]] X1 Y1 X2 Y2
            foreach s [list [list $x1 $Y1 $x2 $y1] [list $x1 $y2 $x2 $Y2] \
                  [list $X1 $y1 $x1 $y2] [list $x2 $y1 $X2 $y2]] \
                  upright {0 0 1 1} {
               lassign $s a b c d
               if {$upright} { set in [list $edge $end] } else { set in [list $end $edge] }
               lassign $in h v
               incr a $h; incr c -$h; incr b $v; incr d -$v
               if {$c - $a >= max($cut, 1) && $d - $b >= max($cut, 1)} {
                  paint $contact $a $b $c $d
               } else {
                  set note ", with sides too short for a contact"
               }
            }
         }
      }
      set out [grow $inside [expr {$gap + $w}]]
      return -level 0 "guardring: $l, $w wide, gap $gap, at $out$note; [report $out]"
   }]
   set guardring_layer $l
   return $result
}
