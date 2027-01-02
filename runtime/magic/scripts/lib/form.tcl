# SPDX-License-Identifier: MIT
#
# The settings window of a tool: what it shows and what its buttons do. rMagic draws the
# window (crates/rmg-ui/src/form.rs). Standard Magic has none: there a menu entry runs the
# tool with its defaults.
#
# A tool describes its fields with -form, one {option label kind ?hint? ?choices?} each:
#    layer, number, text, file, folder   typed; the hint is shown while it is empty
#    choice                        one of the choices, or nothing
#    yesno                         a check box; the hint is the value at the start
# An empty field is left out of the command. An option without "-" is an argument: its
# value is given alone.

namespace eval ::layout {
   # changes with every change of the window, for rMagic
   variable form_gen 0
   # the tool in the window; what it said last, and whether that was an error
   variable form_name {}
   variable form_says {}
   variable form_bad 0
   # the values of the last time: tool -> {option value ...}
   variable form_values
   if {![info exists form_values]} { set form_values {} }
}

# Is there a window to show? rMagic sets this.

proc ::layout::has_forms {} { return [expr {[info commands ::rmg::um_menu] ne {}}] }

proc ::layout::form_open {name} {
   variable tools
   variable form_gen; variable form_name; variable form_says; variable form_bad
   set name [::layout::find_tool $name]
   if {[dict get $tools $name -form] eq {}} { error "$name has no settings" }
   set form_name $name
   set form_says {}
   set form_bad 0
   incr form_gen
   return {}
}

proc ::layout::form_close {} {
   variable form_gen; variable form_name
   set form_name {}
   incr form_gen
   return {}
}

# The window, one item a line, parts separated by tabs (choices by \x1f).

proc ::layout::form_state {} {
   variable tools
   variable form_name; variable form_says; variable form_bad; variable form_values
   if {$form_name eq {} || ![dict exists $tools $form_name]} { return {} }
   set d [dict get $tools $form_name]
   set clean [list \t { } \r {} \n \x1e]
   set out {}
   lappend out "name\t$form_name" "title\t[string map $clean [dict get $d -menu]]"
   lappend out "help\t[string map $clean [::layout::help $form_name]]"
   lappend out "bad\t$form_bad" "says\t[string map $clean $form_says]"
   set units {}
   catch { set units "1 = [format %.4g [::magic::cif scale out]] um, or type 0.5um" }
   lappend out "units\t$units"
   set old {}
   if {[dict exists $form_values $form_name]} { set old [dict get $form_values $form_name] }
   foreach f [dict get $d -form] {
      lassign $f option label kind hint choices
      set v [expr {$kind eq {yesno} ? $hint : {}}]
      if {[dict exists $old $option]} { set v [dict get $old $option] }
      set line {}
      foreach x [list $option $label $kind $v $hint [join $choices \x1f]] {
         lappend line [string map $clean $x]
      }
      lappend out "field\t[join $line \t]"
   }
   return [join $out \n]
}

# The layers to choose from: what can be painted.

proc ::layout::form_layers {} {
   set out {}
   foreach l [::magic::tech layers *] {
      if {$l ni {space label subcell magnet fence rotate checkpaint checksubcell error_p error_s error_ps}} {
         lappend out $l
      }
   }
   return [join [lsort -dictionary $out] \n]
}

# A button: run the tool with these values, {option value ...}. With close, the window
# closes if the tool worked. What it says is in the window and in the console.

proc ::layout::form_apply {name values {close 0}} {
   variable tools
   variable form_gen; variable form_says; variable form_bad; variable form_values
   dict set form_values $name $values
   set args {}
   foreach {option v} $values {
      set v [string trim $v]
      if {$v eq {}} continue
      if {[string match -* $option]} { lappend args $option }
      lappend args $v
   }
   set form_bad [catch {uplevel #0 "[dict get $tools $name -command] $args"} form_says]
   if {$form_says ne {}} { puts [expr {$form_bad ? {stderr} : {stdout}}] $form_says }
   if {$close && !$form_bad} { ::layout::form_close }
   incr form_gen
   return {}
}

proc ::layout::form_undo {} {
   variable form_gen; variable form_says; variable form_bad
   set form_bad [catch {::layout::undo} form_says]
   puts [expr {$form_bad ? {stderr} : {stdout}}] $form_says
   incr form_gen
   return {}
}
