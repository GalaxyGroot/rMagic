# SPDX-License-Identifier: MIT

layout::tool layout::record_start -menu "Start Recording" -help {
   Record what you draw, to make a tool of it.
   layout::record_start

   Draw a box first: the tool counts from its lower left corner. Then draw as always, with
   the mouse, keys, menus, commands or layout tools, and choose Save Recording.
}
layout::tool layout::record_save -menu "Save Recording" -form {
   {-name "Name" text "small letters, such as my_cell"}
   {-menu "Text in the menu" text "the name"}
   {-overwrite "Replace a recording of this name" yesno no}
} -help {
   Stop recording and save it as a tool: a script in the folder for your own tools.
   layout::record_save -name name ?-menu text? ?-overwrite yes?

   The tool is in the Tools menu at once, and after every start. It draws the same again at
   the lower left corner of the box. Its script is short: open it in an editor to change
   it, for example to turn a number into an option.
}
layout::tool layout::record_cancel -menu "Cancel Recording" -help {
   Stop recording without saving it. The layout stays as it is.
}

proc ::layout::record_save {args} {
   variable rec
   variable tools
   set o [options record_save {-name {} -menu {} -overwrite no} $args]
   set name [dict get $o -name]
   if {![regexp {^[a-z][a-z0-9_]*$} $name]} {
      error "record_save: give a -name of small letters, digits and _ that begins with a letter"
   }
   if {![string is boolean -strict [dict get $o -overwrite]]} {
      error "record_save: -overwrite must be yes or no"
   }
   if {!$rec(on)} { error "record_save: nothing is being recorded: layout::record_start" }
   if {$rec(steps) eq {}} { error "record_save: nothing was drawn yet" }
   set folder [own_folder]
   if {$folder eq {}} { error "record_save: there is no home folder (HOME)" }
   set path [file join $folder $name.tcl]
   if {[file exists $path]} {
      if {![dict get $o -overwrite]} { error "record_save: $path is already there: -overwrite yes" }
      set f [open $path r]
      set old [gets $f]
      close $f
      if {![string match "# Recorded with rMagic*" $old]} {
         error "record_save: $path is not a recording, so it is not replaced"
      }
   } elseif {[info commands ::layout::$name] ne {} || [dict exists $tools layout::$name]} {
      error "record_save: layout::$name is there already: choose another name"
   }
   set menu [dict get $o -menu]
   if {$menu eq {}} { set menu $name }

   # the lines first: if one can't be written, the recording goes on
   set lines [record_lines $rec(steps) $rec(start)]
   if {$lines eq {}} { error "record_save: nothing was drawn yet" }
   set text "# Recorded with rMagic, technology [::magic::tech name].\n"
   append text "# Places count from the lower left corner of the box, in internal units.\n\n"
   append text [list layout::tool layout::$name -menu $menu -help \
      "Draw the recording \"$name\" at the lower left corner of the box."] "\n\n"
   append text "proc ::layout::$name {} {\n   set corner \[lrange \[box\] 0 1\]\n"
   append text "   return \[run $name {\n"
   foreach l $lines { append text "      $l\n" }
   append text "      return -level 0 \"$name: drawn at \$corner\"\n   }\]\n}\n"
   file mkdir $folder
   set f [open $path w]
   fconfigure $f -encoding utf-8 -translation lf
   puts -nonewline $f $text
   close $f
   record_stop
   uplevel #0 [list source -encoding utf-8 $path]
   menu_now
   return "record_save: layout::$name, [llength $lines] lines, in $path"
}
