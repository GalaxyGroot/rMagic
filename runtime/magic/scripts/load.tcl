# SPDX-License-Identifier: MIT
#
# Layout tools: Tcl scripts that draw. Turn them on with this line in your .magicrc:
#
#   source $CAD_ROOT/magic/scripts/load.tcl
#
# Your own tools: put their .tcl files in the folder .rmagic/scripts of your home folder.
# They are loaded too. For another folder, such as one you share, add a line:
#
#   layout::load D:/team/scripts
#
# Each tool is one file (tools/viafill.tcl, tools/guardring.tcl, ...). `layout::help` lists them. How to
# write one: rMagic's guide, "Write your own layout tool". They use Magic's own commands
# only, so they also run in standard Magic (8.3.717 or so; older ones lack `units`).
#
# In this namespace load, undo, paint and help are our commands. Magic's are written
# ::magic::paint, and Tcl commands that Magic replaces (array, flush, ...) are not used.

namespace eval ::layout {
   variable home [file dirname [file normalize [info script]]]
   # name -> {menu help command}, in the order they were added. Kept if this is read again
   variable tools
   if {![info exists tools]} { set tools {} }
}

# Load every .tcl file of a folder, in the order of their names. A file with an error is
# named, and the others are still loaded. Returns the files loaded.

proc ::layout::load {folder} {
   # (Tcl 9 does not replace ~)
   if {[regexp {^~(?:[/\\]|$)(.*)} $folder - rest]} {
      foreach v {HOME USERPROFILE} {
         if {[info exists ::env($v)]} { set folder [file join $::env($v) $rest]; break }
      }
   }
   set folder [file normalize $folder]
   if {![file isdirectory $folder]} { error "layout::load: no such folder: $folder" }
   set done {}
   foreach f [lsort -dictionary [glob -nocomplain -directory $folder *.tcl]] {
      if {[catch {uplevel #0 [list source $f]} msg opts]} {
         set where {}
         if {[regexp {\(file "[^"]*" line (\d+)\)} [dict get $opts -errorinfo] - n]} {
            set where ", line $n"
         }
         puts stderr "layout: $f$where: $msg"
      } else {
         lappend done $f
      }
   }
   ::layout::menu_now
   return $done
}

# The folder for your own tools. It is loaded with the others if it is there.

proc ::layout::own_folder {} {
   foreach v {HOME USERPROFILE} {
      if {[info exists ::env($v)]} { return [file join $::env($v) .rmagic scripts] }
   }
   return {}
}

# Describe a tool:  layout::tool name ?-menu text? ?-help text? ?-command script? ?-form fields?
# With -menu it gets an entry in the Tools menu, which runs the command (default: name).
# With -form the entry opens a settings window first: see lib/form.tcl for the fields.

proc ::layout::tool {name args} {
   variable tools
   set d [dict create -menu {} -help {} -command $name -form {}]
   if {[llength $args] % 2} { error "layout::tool $name: \"[lindex $args end]\" has no value" }
   foreach {k v} $args {
      if {![dict exists $d $k]} {
         error "layout::tool $name: unknown option \"$k\" (-menu, -help, -command, -form)"
      }
      dict set d $k $v
   }
   dict set tools $name $d
   return $name
}

proc ::layout::help {{name {}}} {
   variable tools
   if {$name eq {}} {
      set out "Layout tools (layout::help <name> explains one):"
      foreach t [dict keys $tools] {
         append out "\n  $t - [lindex [split [string trim [dict get $tools $t -help]] \n] 0]"
      }
      return $out
   }
   set n [::layout::find_tool $name]
   set lines {}
   foreach l [split [string trim [dict get $tools $n -help]] \n] {
      lappend lines [string trimright [regsub {^   } $l {}]]
   }
   return "$n - [join $lines \n]"
}

# The name of a tool as it is in the list: viafill is layout::viafill.

proc ::layout::find_tool {name} {
   variable tools
   foreach n [list $name ::$name layout::$name] { if {[dict exists $tools $n]} { return $n } }
   error "layout: no tool \"$name\""
}

# ---- The Tools menu ----------------------------------------------------------------------

# A menu entry was chosen: say what the tool says, or its error, without a Tcl trace.

proc ::layout::choose {name} {
   variable tools
   if {[dict get $tools $name -form] ne {} && [::layout::has_forms]} {
      return [::layout::form_open $name]
   }
   if {[catch {uplevel #0 [dict get $tools $name -command]} msg]} {
      puts stderr $msg
   } elseif {$msg ne {}} {
      puts stdout $msg
   }
}

proc ::layout::menus {framename} {
   variable tools
   # rMagic only adds to a menu: begin again, so that nothing is there twice
   if {[info exists ::rmg::um(items,layouttools)]} { set ::rmg::um(items,layouttools) {} }
   magic::add_menu $framename layouttools Tools
   foreach t [dict keys $tools] {
      if {[dict get $tools $t -menu] ne {}} {
         set label [dict get $tools $t -menu]
         if {[dict get $tools $t -form] ne {} && [::layout::has_forms]} { append label ... }
         magic::add_menu_command $framename layouttools $label \
            [list layout::choose $t]
      }
   }
   magic::add_menu_separator $framename layouttools
   magic::add_menu_command $framename layouttools "Undo Last Tool" {layout::choose_undo}
   magic::add_menu_command $framename layouttools "List Tools" {puts [layout::help]}
}

proc ::layout::choose_undo {} {
   if {[catch {::layout::undo} msg]} { puts stderr $msg } else { puts stdout $msg }
}

# rMagic's menus can change at any time. In standard Magic a window gets them when it opens.

proc ::layout::menu_now {} {
   if {[info commands ::rmg::um_menu] ne {}} { ::layout::menus .rmg }
}

# Windows that open later: after what a PDK does there, not instead of it.

proc ::layout::menu_hook {} {
   set add {catch {layout::menus $framename}}
   if {![info exists ::Opts(callback)]} { set ::Opts(callback) {} }
   if {[string first $add $::Opts(callback)] < 0} { append ::Opts(callback) "\n$add" }
}

foreach f {helpers form record netlist} { source [file join $::layout::home lib $f.tcl] }
unset f
::layout::load $::layout::home/tools
if {[file isdirectory [::layout::own_folder]]} { ::layout::load [::layout::own_folder] }
::layout::menu_hook
