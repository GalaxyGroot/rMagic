# SPDX-License-Identifier: MIT

layout::tool layout::arrange -menu "Arrange Cells" -form {
   {-align "Align" choice {} {left center right bottom middle top}}
   {-space "Space between cells" number "or: even"}
   {-direction "Direction of the space" choice {} {x y}}
} -help {
   Align the selected cells, or set the space between them.
   layout::arrange ?-align how? ?-space n? ?-direction x|y?

   -align       left, center or right (moves along x); bottom, middle or top (along y)
   -space       space between neighbours: a number, or even: the first and the last cell
                stay, and the others spread out between them (default if -align isn't given)
   -direction   the direction of -space (default: the one in which the cells reach further)

   The sizes are those of the cells' layout. Paint in the selection is not moved.

   Example:  layout::arrange -align bottom -space 10
}
layout::tool layout::align_left -menu "Align Cells Left" \
   -command {layout::arrange -align left} -help {Align the selected cells at the left edge.}
layout::tool layout::align_bottom -menu "Align Cells Bottom" \
   -command {layout::arrange -align bottom} -help {Align the selected cells at the lower edge.}

proc ::layout::arrange {args} {
   set o [options arrange {-align {} -space {} -direction {}} $args]
   set align [dict get $o -align]
   set space [dict get $o -space]
   set dir [dict get $o -direction]
   if {$align ni {{} left center right bottom middle top}} {
      error "arrange: -align must be left, center, right, bottom, middle or top"
   }
   if {$dir ni {{} x y}} { error "arrange: -direction must be x or y" }
   if {$space eq {} && $align eq {}} { set space even }
   if {$space ni {{} even}} { distance arrange -space $space }
   set uses {}
   foreach c [lindex [::magic::what -list] 2] {
      # one of an array is "name[2]", with \ before the brackets: the name is the whole array
      set u [regsub {\\?\[.*$} [lindex $c 0] {}]
      if {$u ni $uses} { lappend uses $u }
   }
   if {[llength $uses] < 2} { error "arrange: select two or more cells first" }

   set result [run arrange {
      set cells {}
      foreach u $uses { lappend cells [list $u [cell_box $u]] }
      set all [around [lmap c $cells {lindex $c 1}]]
      lassign $all X1 Y1 X2 Y2
      if {$dir eq {}} { set dir [expr {$X2 - $X1 >= $Y2 - $Y1 ? {x} : {y}}] }

      # where each cell's lower left corner goes
      set to {}
      foreach c $cells {
         lassign $c u b
         lassign $b x1 y1 x2 y2
         switch -- $align {
            left   { set x1 $X1 }
            right  { set x1 [expr {$X2 - ($x2 - $x1)}] }
            center { set x1 [expr {($X1 + $X2 - ($x2 - $x1)) / 2}] }
            bottom { set y1 $Y1 }
            top    { set y1 [expr {$Y2 - ($y2 - $y1)}] }
            middle { set y1 [expr {($Y1 + $Y2 - ($y2 - $y1)) / 2}] }
         }
         dict set to $u [list $x1 $y1]
      }
      if {$space ne {}} {
         set k [expr {$dir eq {y}}]
         # in their order along the direction
         set row [lsort -integer -index {1 0} [lmap c $cells {
            lassign $c u b
            list $u [list [lindex $b $k] [expr {[lindex $b $k+2] - [lindex $b $k]}]]
         }]]
         set at [lindex $row 0 1 0]
         set n [expr {[llength $row] - 1}]
         set sizes 0
         foreach r $row { incr sizes [lindex $r 1 1] }
         set free [expr {[lindex $row end 1 0] + [lindex $row end 1 1] - $at - $sizes}]
         if {$space eq {even} && $free < 0} {
            error "there is no room between the first and the last cell: give -space"
         }
         set i 0
         set filled 0
         foreach r $row {
            lassign $r u size
            set pos [expr {$space eq {even} ? $at + $filled + $free * $i / $n
               : $at + $filled + $space * $i}]
            dict set to $u [lreplace [dict get $to $u] $k $k $pos]
            incr filled [lindex $size 1]
            incr i
         }
      }
      set moved 0
      foreach c $cells {
         lassign $c u b
         set p [dict get $to $u]
         if {$p eq [lrange $b 0 1]} continue
         ::magic::select clear
         ::magic::select cell $u
         ::magic::move to {*}$p
         if {[lrange [cell_box $u] 0 1] ne $p} { error "$u can't be moved (is it locked?)" }
         incr moved
      }
      set out [around [lmap u $uses {cell_box $u}]]
      set text [report $out]
      ::magic::select clear
      foreach u $uses { ::magic::select more cell $u }
      return -level 0 "arrange: $moved of [llength $uses] cells moved; $text"
   }]
   return $result
}

# The area of a cell in the layout, with all of an array. It is selected then.

proc ::layout::cell_box {use} {
   ::magic::select clear
   ::magic::select cell $use
   set b [selection_box]
   if {$b eq {}} { error "there is no cell $use in the cell you edit" }
   return $b
}
