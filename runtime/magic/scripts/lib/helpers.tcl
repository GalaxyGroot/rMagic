# SPDX-License-Identifier: MIT
#
# Commands for layout tools: sizes from the technology file, drawing, one undo for a whole
# tool. All numbers are Magic's internal units. See load.tcl for what not to use here.

namespace eval ::layout {
   # contacts of the technology: {tech {{contact layer layer} ...}}
   variable contacts {}
   # the tools that can be taken back, the last one at the end
   variable last
   if {![info exists last]} { set last {} }
   # tools that are running (one can call another)
   variable depth 0
   # boxes far outside any layout that mark where a tool began and ended
   variable marks {{-7777771 -7777771 -7777761 -7777761} {-7777751 -7777751 -7777741 -7777741}}
}

# ---- The technology ----------------------------------------------------------------------

# A layer's full name, from any of its names.

proc ::layout::layer {name} {
   set l {}
   if {$name ne {} && ![string match {*[,*/ ]*} $name]} { catch { set l [::magic::tech layers $name] } }
   if {[llength $l] != 1} { error "there is no layer \"$name\" in [::magic::tech name]" }
   return [lindex $l 0]
}

# One answer of `tech drc`, in internal units; 0 = Magic knows no such rule.

proc ::layout::rule {args} {
   set u [::magic::units]
   ::magic::units internal
   set bad [catch {::magic::tech drc {*}$args} v]
   ::magic::units {*}$u
   if {$bad} { error $v }
   return [expr {[string is integer -strict $v] ? $v : 0}]
}

# The smallest width of a layer, and the smallest distance of two (or of one to itself).
# An error if the technology has no such rule: a tool must not guess.

proc ::layout::width {layer} {
   set layer [::layout::layer $layer]
   set v [::layout::rule width $layer]
   if {$v <= 0} { error "the technology file gives no width for $layer" }
   return $v
}
proc ::layout::spacing {a {b {}}} {
   set a [::layout::layer $a]
   set b [expr {$b eq {} ? $a : [::layout::layer $b]}]
   set v [::layout::rule spacing $a $b]
   if {$v <= 0} { error "the technology file gives no spacing for $a and $b" }
   return $v
}

# How far a layer must reach past a contact on it. Often 0: then no rule asks for more.

proc ::layout::margin {contact layer} {
   return [::layout::rule surround [::layout::layer $contact] [::layout::layer $layer]]
}

# The contacts: a list of {contact layer layer}. Magic has no command for this, so it is
# read from the technology file.

proc ::layout::contact_list {} {
   variable contacts
   set tech [::magic::tech name]
   if {[lindex $contacts 0] eq $tech} { return [lindex $contacts 1] }
   set path [::magic::tech filename]
   if {[catch {open $path r} f]} { error "can't read the technology file $path" }
   fconfigure $f -encoding iso8859-1
   set text [read $f]
   close $f
   set text [regsub -all {\\\r?\n} $text { }]
   set found {}
   set in 0
   foreach line [split $text \n] {
      set w [regexp -all -inline {\S+} [regsub {#.*} $line {}]]
      if {!$in} { set in [expr {$w eq {contact}}]; continue }
      if {$w eq {end}} break
      if {[llength $w] < 3 || [lindex $w 0] eq {stackable}} continue
      if {![catch {
         list [::layout::layer [lindex $w 0]] [::layout::layer [lindex $w 1]] \
            [::layout::layer [lindex $w 2]]
      } c]} { lappend found $c }
   }
   set contacts [list $tech $found]
   return $found
}

# The contact that joins two layers.

proc ::layout::contact_between {a b} {
   set a [::layout::layer $a]
   set b [::layout::layer $b]
   foreach c [::layout::contact_list] {
      lassign $c name x y
      if {($x eq $a && $y eq $b) || ($x eq $b && $y eq $a)} { return $name }
   }
   error "no contact joins $a and $b"
}

# The layers from one to another, each joined to the next by a contact:
# {{layer layer ...} {contact ...}}, the shortest way.

proc ::layout::layers_between {from to} {
   set from [::layout::layer $from]
   set to [::layout::layer $to]
   if {$from eq $to} { error "these are the same layer: $from" }
   set seen [list $from]
   set ways [list [list $from {}]]
   while {[llength $ways]} {
      set ways [lassign $ways way]
      lassign $way layers cuts
      foreach c [::layout::contact_list] {
         lassign $c name a b
         foreach {x y} [list $a $b $b $a] {
            if {$x ne [lindex $layers end] || $y in $seen} continue
            set next [list [concat $layers [list $y]] [concat $cuts [list $name]]]
            if {$y eq $to} { return $next }
            lappend seen $y
            lappend ways $next
         }
      }
   }
   error "no contacts lead from $from to $to"
}

# ---- The layout --------------------------------------------------------------------------

# The box: {llx lly urx ury}, or an error if it has no area.

proc ::layout::box {} {
   set u [::magic::units]
   ::magic::units internal
   set bad [catch {::magic::box values} b]
   ::magic::units {*}$u
   if {$bad || [llength $b] != 4 || [lindex $b 0] >= [lindex $b 2] \
         || [lindex $b 1] >= [lindex $b 3]} {
      error "draw a box first"
   }
   return $b
}

# The area of what is selected, {} if nothing is.

proc ::layout::selection_box {} {
   # (`select bbox` answers a box of 1 x 1 when nothing is selected)
   if {[string trim [join [::magic::what -list]]] eq {}} { return {} }
   set u [::magic::units]
   ::magic::units internal
   set b {}
   catch { set b [::magic::select bbox] }
   ::magic::units {*}$u
   if {[llength $b] != 4 || [lindex $b 0] >= [lindex $b 2]} { return {} }
   return $b
}

# The layers of what is selected.

proc ::layout::selection_layers {} {
   set out {}
   foreach l [lindex [::magic::what -list] 0] {
      if {![catch {::layout::layer $l} n] && $n ni $out} { lappend out $n }
   }
   return $out
}

# A box grown by n on every side (n < 0 shrinks it).

proc ::layout::grow {b n} {
   lassign $b x1 y1 x2 y2
   return [list [expr {$x1 - $n}] [expr {$y1 - $n}] [expr {$x2 + $n}] [expr {$y2 + $n}]]
}

# ---- Drawing: inside layout::run only ----------------------------------------------------

proc ::layout::set_box {b} { ::magic::box values {*}$b }

proc ::layout::paint {layer x1 y1 x2 y2} {
   variable depth
   if {!$depth} { error "layout::paint works inside layout::run { ... }" }
   if {$x1 >= $x2 || $y1 >= $y2} { error "layout::paint: nothing to paint at $x1 $y1 $x2 $y2" }
   ::layout::set_box [list $x1 $y1 $x2 $y2]
   ::magic::paint [::layout::layer $layer]
}

# The layers in some areas. Inside layout::run; the selection is cleared.

proc ::layout::layers_in {areas} {
   set out {}
   foreach b $areas {
      ::layout::set_box $b
      ::magic::select clear
      ::magic::select area
      foreach l [::layout::selection_layers] { if {$l ni $out} { lappend out $l } }
   }
   ::magic::select clear
   return $out
}

# Draw without harm to what is there: run a script that paints `layers` over all of some
# areas. In Magic new paint can replace other layers, and joins what it touches: it is an
# error if one of `layers` is there already, or if the script changes another one.

# With -join, `layers` may be there already, and the new paint joins them.

proc ::layout::paint_clear {layers areas script {join {}}} {
   set before [::layout::layers_in $areas]
   set harm {}
   if {$join ne {-join}} { foreach l $layers { if {$l in $before} { lappend harm $l } } }
   if {$harm eq {}} {
      uplevel 1 $script
      set after [::layout::layers_in $areas]
      foreach l $before { if {$l ni $after && $l ni $layers} { lappend harm $l } }
      foreach l $after { if {$l ni $before && $l ni $layers} { lappend harm $l } }
   }
   if {$harm ne {}} { error "there is already layout in the way ([join $harm {, }])" }
}

# The four sides of a ring: below, above, left, right.

proc ::layout::ring_sides {b gap width} {
   lassign [::layout::grow $b $gap] x1 y1 x2 y2
   lassign [::layout::grow $b [expr {$gap + $width}]] X1 Y1 X2 Y2
   return [list [list $X1 $Y1 $X2 $y1] [list $X1 $y2 $X2 $Y2] \
      [list $X1 $y1 $x1 $y2] [list $x2 $y1 $X2 $y2]]
}

# A ring around a box: the space between them, and how wide the ring is.

proc ::layout::ring {layer b gap width} {
   foreach s [::layout::ring_sides $b $gap $width] { ::layout::paint $layer {*}$s }
}

# A path of points {x1 y1 x2 y2 ...} that runs along x or y only, `offset` to its left: the
# same kind of list. Points on one straight line are joined.

proc ::layout::path_offset {points offset} {
   set p {}
   foreach {x y} $points {
      if {![string is integer -strict $x] || ![string is integer -strict $y]} {
         error "a path is a list of whole numbers: x1 y1 x2 y2 ..."
      }
      if {[llength $p] && $x == [lindex $p end-1] && $y == [lindex $p end]} continue
      # drop the point before if it is on the line to this one
      if {[llength $p] >= 4} {
         lassign [lrange $p end-3 end] a b c d
         if {($a == $c && $c == $x) || ($b == $d && $d == $y)} {
            if {($c - $a) * ($x - $c) + ($d - $b) * ($y - $d) < 0} {
               error "the path turns back at $c $d"
            }
            set p [lrange $p 0 end-2]
         }
      }
      lappend p $x $y
   }
   if {[llength $p] < 4} { error "a path needs two different points" }
   # the direction of each piece
   set dirs {}
   foreach {a b} [lrange $p 0 end-2] {c d} [lrange $p 2 end] {
      if {$a != $c && $b != $d} { error "the path must run along x or y: $a $b to $c $d" }
      lappend dirs [list [expr {($c > $a) - ($c < $a)}] [expr {($d > $b) - ($d < $b)}]]
   }
   set out {}
   set n [llength $dirs]
   set i 0
   foreach {x y} $p {
      # the left of a direction (dx dy) is (-dy dx); a corner moves for both its pieces
      foreach j [list [expr {$i - 1}] $i] {
         if {$j < 0 || $j >= $n} continue
         lassign [lindex $dirs $j] dx dy
         incr x [expr {-$dy * $offset}]
         incr y [expr {$dx * $offset}]
      }
      lappend out $x $y
      incr i
   }
   foreach {a b} [lrange $out 0 end-2] {c d} [lrange $out 2 end] dir $dirs {
      lassign $dir dx dy
      if {($c - $a) * $dx + ($d - $b) * $dy <= 0} {
         error "a piece of the path is too short for so many or so wide wires"
      }
   }
   return $out
}

# The rectangles of a path of some width, one for each piece: {{box first last} ...}, where
# first and last are 1 if the piece begins or ends at a corner. Corners are full squares.

proc ::layout::path_boxes {points width} {
   set h [expr {$width / 2}]
   set out {}
   set n [expr {[llength $points] / 2 - 1}]
   set i 0
   foreach {a b} [lrange $points 0 end-2] {c d} [lrange $points 2 end] {
      incr i
      set corner [list [expr {$i > 1}] [expr {$i < $n}]]
      if {$b == $d} {
         # along x: y is the middle
         set y1 [expr {$b - $h}]; set y2 [expr {$y1 + $width}]
         lassign [::layout::piece $a $c $corner $h $width] x1 x2
      } else {
         set x1 [expr {$a - $h}]; set x2 [expr {$x1 + $width}]
         lassign [::layout::piece $b $d $corner $h $width] y1 y2
      }
      lappend out [list [list $x1 $y1 $x2 $y2] {*}$corner]
   }
   return $out
}

# From a to b along one axis, out to the far edge of the square at a corner.

proc ::layout::piece {a b corner h width} {
   lassign $corner first last
   if {$a > $b} { lassign [list $b $a $last $first] a b first last }
   if {$first} { incr a -$h }
   if {$last} { incr b [expr {$width - $h}] }
   return [list $a $b]
}

# The smallest box around some boxes.

proc ::layout::around {boxes} {
   lassign [lindex $boxes 0] x1 y1 x2 y2
   foreach b $boxes {
      lassign $b a c d e
      set x1 [expr {min($x1, $a)}]; set y1 [expr {min($y1, $c)}]
      set x2 [expr {max($x2, $d)}]; set y2 [expr {max($y2, $e)}]
   }
   return [list $x1 $y1 $x2 $y2]
}

# The design-rule errors in an area and next to it: a list of {rule boxes}. Inside layout::run.

proc ::layout::errors {b} {
   # Magic finds only errors inside the box it checks, and marks one of spacing at the
   # neighbour: look as far around as the spacing rules of the layers here reach
   set far 10
   foreach l [::layout::layers_in [list $b]] {
      set far [expr {max($far, [::layout::rule spacing $l $l])}]
   }
   set b [::layout::grow $b $far]
   ::layout::set_box $b
   set on [::magic::drc status]
   if {$on eq {0}} { ::magic::drc on }
   ::magic::drc check
   ::magic::drc catchup
   set all [::magic::drc listall why]
   if {$on eq {0}} { ::magic::drc off }
   lassign $b x1 y1 x2 y2
   set out {}
   foreach {why boxes} $all {
      set here {}
      foreach r $boxes {
         lassign $r a b c d
         if {$a <= $x2 && $c >= $x1 && $b <= $y2 && $d >= $y1} { lappend here $r }
      }
      if {$here ne {}} { lappend out [list $why $here] }
   }
   return $out
}

# The same in words, for the end of a tool's message.

# How far layers must reach past the ends of the contacts in `cuts` (boxes), going by the
# errors that came with them: errors before and after. Magic can't tell this for the rules
# "overlap in one direction". 0 if nothing is missing.

proc ::layout::overlap_missing {cuts before after} {
   set old {}
   foreach e $before { lappend old {*}[lindex $e 1] }
   set out 0
   foreach e $after {
      foreach r [lindex $e 1] {
         if {$r in $old} continue
         lassign $r a b c d
         # of the nearest contact
         set best {}
         foreach cut $cuts {
            lassign $cut x1 y1 x2 y2
            set away [expr {max(0, $x1 - $c, $a - $x2, $y1 - $d, $b - $y2)}]
            set reach [expr {max(0, $x1 - $a, $c - $x2, $y1 - $b, $d - $y2)}]
            if {$best eq {} || $away < [lindex $best 0]} { set best [list $away $reach] }
         }
         if {$best ne {}} { set out [expr {max($out, [lindex $best 1])}] }
      }
   }
   return $out
}

proc ::layout::report {b} {
   set e [::layout::errors $b]
   if {$e eq {}} { return "no design-rule errors there" }
   set out "design-rule errors there:"
   foreach r $e { append out "\n  [lindex $r 0]" }
   return $out
}

# ---- One undo for a whole tool -----------------------------------------------------------

# Is the cell in the window read-only? (Magic's paint only prints a message then.)

proc ::layout::read_only {} {
   set r {}
   catch { set r [::magic::cellname list writeable [lindex [::magic::cellname list window] 0]] }
   return [expr {$r eq {read-only}}]
}

# Run a script that draws. Its numbers are internal units, and the box and the units are
# as before when it ends. layout::undo takes all of it back. If the script fails, so does
# this, and nothing it drew is left.

proc ::layout::run {name script} {
   variable depth
   variable last
   variable marks
   if {$depth} { return [uplevel 1 $script] }
   if {[::layout::read_only]} { error "$name: this cell is read-only" }
   set u [::magic::units]
   ::magic::units internal
   set old {}
   catch { set old [::magic::box values] }
   # Magic records moves of the box for undo: they show where the tool begins and ends
   ::layout::set_box [lindex $marks 0]
   incr depth
   set bad [catch {uplevel 1 $script} result]
   incr depth -1
   ::layout::set_box [lindex $marks 1]
   if {[llength $old] == 4} { ::layout::set_box $old }
   lappend last $name
   if {$bad} {
      if {[catch {::layout::undo} msg]} { append result "\n$msg" }
   }
   ::magic::units {*}$u
   if {$bad} { error "$name: $result" }
   return $result
}

# Undo one step at a time until the box is where `mark` put it: the number of steps, or 0,
# with everything as it was, if that is not within `limit` steps.

proc ::layout::back_to {mark limit} {
   set n 0
   while {$n < $limit} {
      ::magic::undo 1
      incr n
      if {[::magic::box values] eq $mark} { return $n }
   }
   ::magic::redo $n
   return 0
}

# Take back the last tool. If something was done after it, only with -all, which takes
# that back too.

proc ::layout::undo {{all {}}} {
   variable last
   variable marks
   if {$all ni {{} -all}} { error "usage: layout::undo ?-all?" }
   if {$last eq {}} { error "there is no layout tool to undo" }
   set u [::magic::units]
   ::magic::units internal
   set name [lindex $last end]
   set bad [catch {
      lassign $marks begin end
      # the box went back to the user's place after the end mark: one step, or none if
      # there was no box before
      if {[::magic::box values] ne $end
            && ![::layout::back_to $end [expr {$all eq {} ? 1 : 1000}]]} {
         if {$all eq {}} {
            error "something was done after $name (a click counts too):\
               layout::undo -all takes that back as well"
         }
         error "Magic no longer has all the steps of $name: use undo"
      }
      if {![::layout::back_to $begin 1000]} {
         error "$name took more steps than Magic can undo"
      }
      # and the box before it
      ::magic::undo 1
      set last [lrange $last 0 end-1]
   } msg]
   ::magic::units {*}$u
   if {$bad} { error $msg }
   catch { ::layout::hide_missing }
   return "$name was taken back"
}

# ---- Options -----------------------------------------------------------------------------

# Read "-name value" pairs: defaults is a dictionary of the options a tool knows.

proc ::layout::options {name defaults given} {
   if {[llength $given] % 2} {
      error "$name: \"[lindex $given end]\" has no value (layout::help $name)"
   }
   foreach {k v} $given {
      if {![dict exists $defaults $k]} {
         error "$name: unknown option \"$k\" ([join [dict keys $defaults] {, }])"
      }
      dict set defaults $k [::layout::microns $v]
   }
   return $defaults
}

# "0.5um", or a list of such, in internal units. Anything else stays as it is.

proc ::layout::microns {v} {
   if {![regexp {^\s*(?:[-+]?[0-9]*\.?[0-9]+um\s*)+$} $v]} { return $v }
   set out {}
   foreach x [regexp -all -inline {[^\s]+} $v] {
      set n [expr {[string range $x 0 end-2] / double([::magic::cif scale out])}]
      if {abs($n - round($n)) > 0.001} { error "$x is not a whole number of Magic's internal units" }
      lappend out [expr {round($n)}]
   }
   return $out
}

# A distance given by the user: a whole number, 0 or more.

proc ::layout::distance {name option v} {
   if {![string is integer -strict $v] || $v < 0} {
      error "$name: $option must be a whole number, 0 or more, not \"$v\""
   }
   return $v
}
