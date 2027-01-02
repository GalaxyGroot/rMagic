# SPDX-License-Identifier: MIT
# Small tools that change no layout: measure, which layers are shown, read-only or not.

layout::tool layout::measure -menu "Measure Selection" -help {
   Measure the selection, or the box if nothing is selected: rulers and the size in microns.
   layout::measure          puts a ruler along x and one along y
   layout::measure clear    takes all rulers away
}

proc ::layout::measure {{what {}}} {
   if {$what eq {clear}} { ::magic::unmeasure; return "the rulers are gone" }
   if {$what ne {}} { error "usage: layout::measure ?clear?" }
   set b [selection_box]
   if {$b eq {}} { set b [box] }
   set u [::magic::units]
   ::magic::units internal
   set old [::magic::box values]
   set_box $b
   ::magic::units microns
   lassign [::magic::box values] x1 y1 x2 y2
   ::magic::units {*}$u
   ::magic::measure horizontal
   ::magic::units internal
   set_box $b
   ::magic::units {*}$u
   ::magic::measure vertical
   ::magic::units internal
   set_box $old
   ::magic::units {*}$u
   return [format "measure: %.4g x %.4g um" [expr {$x2 - $x1}] [expr {$y2 - $y1}]]
}

layout::tool layout::show -help {
   Choose the layers to see.
   layout::show metal1 poly       only these, with their contacts
   layout::show -add metal2       these too
   layout::show -hide metal1      not these
   layout::show                   everything again
}
layout::tool layout::show_all -menu "Show All Layers" -command layout::show -help {
   Show all layers again, after layout::show.
}
layout::tool layout::show_selected -menu "Show Only Selected Layers" -help {
   Show only the layers of the selection, with their contacts.
}

proc ::layout::show {args} {
   if {$args eq {}} { ::magic::see *; return "all layers are shown" }
   set how {}
   if {[lindex $args 0] in {-add -hide}} { set args [lassign $args how] }
   if {$args eq {}} { error "show: which layers? (layout::help show)" }
   set all {}
   foreach a $args { lappend all [layer $a] }
   set layers $all
   foreach c [contact_list] {
      lassign $c name a b
      if {($a in $all || $b in $all) && $name ni $layers} { lappend layers $name }
   }
   if {$how eq {-hide}} {
      ::magic::see no [join $all ,]
      return "hidden: [join $all {, }]"
   }
   if {$how eq {}} { ::magic::see no * }
   ::magic::see [join $layers ,]
   return "shown[expr {$how eq {} ? { only} : {}}]: [join $all {, }]"
}

proc ::layout::show_selected {} {
   set l [selection_layers]
   if {$l eq {}} { error "select something first" }
   return [show {*}$l]
}

layout::tool layout::editmode -menu "Edit / Read-Only" -help {
   Protect the cell in the window from changes, or allow them again.
   layout::editmode          the other way round
   layout::editmode on       it can be changed
   layout::editmode off      read-only
}

proc ::layout::editmode {{on {}}} {
   set cell [lindex [::magic::cellname list window] 0]
   if {$cell eq {}} { error "editmode: there is no cell in the window" }
   if {$on eq {}} { set on [read_only] }
   if {![string is boolean -strict $on]} { error "usage: layout::editmode ?on|off?" }
   if {!$on} {
      ::magic::cellname writeable $cell false
      return "$cell is read-only now"
   }
   ::magic::cellname writeable $cell true
   if {[read_only]} { error "editmode: $cell can't be changed: is its file read-only?" }
   # Magic does not go back to editing it by itself
   ::magic::select top cell
   ::magic::edit
   ::magic::select clear
   return "$cell can be changed now"
}
