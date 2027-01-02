# SPDX-License-Identifier: MIT

layout::tool layout::viafill -menu "Fill With Vias" -form {
   {-from "First layer" layer "found in the box"}
   {-to "Second layer" layer "found in the box"}
   {-margin "Margin around the contact" number "from the design rules"}
} -help {
   Fill the overlap of two layers inside the box with their contact.
   layout::viafill ?-from layer? ?-to layer? ?-margin n?

   -from, -to   the two layers; without them, the only two in the box that a contact joins
   -margin      how far the layers reach past the contact (default: from the design rules)

   Magic cuts the contact into single vias when it writes GDS. Where the margin is not 0,
   fill one overlap at a time.

   Example:  box 0 0 40 40; layout::viafill -from metal1 -to metal2
}

proc ::layout::viafill {args} {
   set o [options viafill {-from {} -to {} -margin {}} $args]
   set from [dict get $o -from]
   set to [dict get $o -to]
   if {($from eq {}) != ($to eq {})} { error "viafill: give both -from and -to, or none" }
   set area [box]
   if {$from ne {}} {
      set contact [contact_between $from $to]
      set from [layer $from]
      set to [layer $to]
   }
   if {[dict get $o -margin] ne {}} { distance viafill -margin [dict get $o -margin] }

   return [run viafill {
      if {$from eq {}} {
         set_box $area
         ::magic::select clear
         ::magic::select area
         set here [selection_layers]
         ::magic::select clear
         set found {}
         foreach c [contact_list] {
            lassign $c name a b
            if {$name in $here || ($a in $here && $b in $here)} { lappend found $c }
         }
         if {[llength $found] != 1} {
            set pairs {}
            foreach c $found { lappend pairs "[lindex $c 1]+[lindex $c 2]" }
            error [expr {$found eq {} ? "no two layers in the box have a contact" :
               "give -from and -to: the box has [join $pairs {, }]"}]
         }
         lassign [lindex $found 0] contact from to
      }
      set margin [dict get $o -margin]
      if {$margin eq {}} {
         set margin [expr {max([margin $contact $from], [margin $contact $to])}]
      }
      # the contact where both layers are
      set_box $area
      ::magic::contact $contact
      ::magic::select clear
      ::magic::select area $contact
      set b [selection_box]
      ::magic::select clear
      if {$b eq {}} { error "$from and $to don't overlap in the box" }
      if {$margin > 0} {
         # again, without the edge
         set_box $b
         ::magic::contact erase $contact
         set b [grow $b -$margin]
      }
      # (0 = Magic can't tell: then the rule check has to)
      set min [rule width $contact]
      lassign $b x1 y1 x2 y2
      if {$x2 - $x1 < max($min, 1) || $y2 - $y1 < max($min, 1)} {
         error "the overlap is too small: $contact must be $min wide, with $margin around it"
      }
      if {$margin > 0} {
         set_box $b
         ::magic::contact $contact
      }
      if {[dict get $o -margin] eq {}} {
         # a rule may want more overlap at two ends: then make the contact shorter
         set after [errors $b]
         if {$after ne {}} {
            set_box $b
            ::magic::contact erase $contact
            set before [errors $b]
            lassign $b x1 y1 x2 y2
            set m [overlap_missing [list $b] $before $after]
            set shorter $b
            if {$m > 0} {
               if {$x2 - $x1 >= $y2 - $y1} {
                  incr x1 $m; incr x2 -$m
               } else {
                  incr y1 $m; incr y2 -$m
               }
               if {$x2 - $x1 >= max($min, 1) && $y2 - $y1 >= max($min, 1)} {
                  set shorter [list $x1 $y1 $x2 $y2]
               }
            }
            set_box $shorter
            ::magic::contact $contact
            if {$shorter ne $b && [llength [errors $b]] >= [llength $after]} {
               # it didn't help
               set_box $b
               ::magic::contact $contact
            } else {
               set b $shorter
            }
         }
      }
      return -level 0 "viafill: $contact at $b, margin $margin; [report $b]"
   }]
}
