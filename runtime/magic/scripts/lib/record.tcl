# SPDX-License-Identifier: MIT
#
# Recording: what you draw becomes a layout tool. Magic logs its commands with the places
# the mouse pointed at (`logcommands`). Here each one is noted with the box it was given
# in, and written as a tool whose coordinates count from the lower left corner of the box.

namespace eval ::layout {
   # on: recording; log: Magic's log file, channel: to read it; steps: {command words,
   # box before, box after, units} each; box: the box before the command that runs now
   variable rec
   if {![info exists rec(on)]} { set rec(on) 0 }
   # commands that change the layout or the selection. `box` only moves the box
   variable rec_commands {
      paint erase contact label setlabel port polygon wire getcell identify array
      select move copy stretch delete rotate clockwise sideways upsidedown fill corner
      box undo redo
   }
}

# The box in internal units, without a trace in Magic: repeated `select` commands select
# more only if no other command came between, and *bypass doesn't count as one.

proc ::layout::quiet_box {} {
   set b {}
   set u [*bypass units]
   *bypass units internal
   catch { set b [*bypass box values] }
   *bypass units {*}$u
   return [expr {[llength $b] == 4 ? $b : {}}]
}

# What a number without a unit means now: the letters to put behind it.

proc ::layout::unit_letters {} {
   set u [lindex [*bypass units] 0]
   if {$u eq {default}} { set u [lindex [*bypass snap] 0] }
   switch -glob -- $u {
      internal { return i }
      lambda { return l }
      micron* { return um }
      user - grid { return g }
   }
   return l
}

proc ::layout::record_start {} {
   variable rec
   if {$rec(on)} { error "record: it is on already: layout::record_save name, or layout::record_cancel" }
   close [file tempfile log rmagic_record]
   ::magic::logcommands start $log
   if {[catch {open $log r} f]} { error "record: can't read Magic's log: $f" }
   fconfigure $f -encoding utf-8
   set start [read $f]
   if {$start eq {}} {
      close $f
      file delete $log
      error "record: Magic is logging commands to another file: logcommands stop"
   }
   set rec(log) $log
   set rec(channel) $f
   set rec(steps) {}
   set rec(box) [quiet_box]
   set rec(start) $rec(box)
   set rec(busy) 0
   set rec(on) 1
   record_trace add
   return "recording: draw, then layout::record_save name (or Tools > Save Recording)"
}

# The name of a command to record, or nothing. The mouse buttons run theirs as "*bypass
# command". Left out are questions, which the window asks all the time, and Tcl's own
# `array`, which Magic's scripts use after a command.

proc ::layout::record_name {command} {
   variable rec_commands
   set w [lrange [regexp -all -inline {\S+} $command] 0 2]
   if {[namespace tail [lindex $w 0]] eq {*bypass}} { set w [lrange $w 1 end] } else { set w [lrange $w 0 1] }
   lassign $w name arg
   set name [namespace tail $name]
   if {$name ni $rec_commands} { return {} }
   if {$name eq {box} && ($arg in {{} exists position width height}
         || [regexp {\mbox\s+(values|size)\s*$} $command])} { return {} }
   if {$name eq {select} && $arg in {bbox help feedback save do no simple}} { return {} }
   if {$name eq {array} && $arg in {anymore default donesearch exists for get names nextelement
         set size startsearch statistics unset}} { return {} }
   return $name
}

proc ::layout::record_enter {command args} {
   variable rec
   if {$rec(busy) || [record_name $command] eq {}} return
   set rec(busy) 1
   set rec(box) [quiet_box]
   set rec(busy) 0
}

proc ::layout::record_leave {command args} {
   variable rec
   if {$rec(busy)} return
   set name [record_name $command]
   if {$name eq {}} return
   set rec(busy) 1
   set after [quiet_box]
   set unit [unit_letters]
   set rec(busy) 0
   # the last line of this command in the log: the pointer is a place there
   set words {}
   foreach line [split [read $rec(channel)] \n] {
      set w {}
      foreach {- quoted plain} [regexp -all -inline {"([^"]*)"|([^\s"]+)} $line] {
         lappend w [expr {$plain ne {} ? $plain : $quoted}]
      }
      if {[namespace tail [lindex $w 0]] eq $name} { set words [lreplace $w 0 0 $name] }
   }
   if {$words eq {} || ($name eq {box} && $after eq $rec(box))} return
   lappend rec(steps) [list $words $rec(box) $after $unit]
}

# Listen to these commands, or stop: how is add or remove.

proc ::layout::record_trace {how} {
   variable rec_commands
   foreach c [concat $rec_commands {*bypass}] {
      if {[info commands [string map {* \\*} ::magic::$c]] eq {}} continue
      trace $how execution ::magic::$c enter ::layout::record_enter
      trace $how execution ::magic::$c leave ::layout::record_leave
   }
}

# Stop, and give back the steps.

proc ::layout::record_stop {} {
   variable rec
   if {!$rec(on)} { error "record: nothing is being recorded: layout::record_start" }
   set rec(on) 0
   record_trace remove
   ::magic::logcommands stop
   close $rec(channel)
   catch { file delete $rec(log) }
   return $rec(steps)
}

proc ::layout::record_cancel {} {
   record_stop
   return "the recording was thrown away; the layout stays"
}

# A place in internal units, as a number.

proc ::layout::to_internal {v unit} {
   if {![regexp {^([-+]?[0-9.]+(?:[eE][-+]?[0-9]+)?)(i|l|um|u|g)?$} $v - n given]} {
      error "can't read the place \"$v\""
   }
   if {$given ne {}} { set unit $given }
   switch -- $unit {
      i { set r $n }
      l { lassign [::magic::tech lambda] a b; set r [expr {double($n) * $b / $a}] }
      um - u { set r [expr {$n / double([::magic::cif scale out])}] }
      default { error "a place in units of the grid can't be recorded: units lambda" }
   }
   return [expr {round($r)}]
}

# One command as a line of the tool. X and Y are the corner.

proc ::layout::record_line {words unit X Y} {
   set name [lindex $words 0]
   # where the places {x y ...} begin and end, and where distances begin
   set at -1
   set end end
   set far -1
   switch -- $name {
      paint - erase { if {[lindex $words 1] eq {pick}} { set at 2 } }
      select {
         if {[llength $words] > 3 && [lindex $words end-2] eq {at}} { set at [expr {[llength $words] - 2}] }
      }
      move - copy {
         if {[lindex $words 1] eq {to}} { set at 2 } else { set far 1 }
      }
      stretch { set far 1 }
      polygon { set at 2 }
      wire {
         if {[lindex $words 2] in {to at}} {
            set at 3
         } elseif {[lindex $words 1] eq {segment}} {
            set at 4
         } elseif {[lindex $words 1] eq {type}} {
            set far 3
         }
      }
   }
   if {$at >= 0} {
      set places {}
      foreach {x y} [lrange $words $at end] {
         # the last point of a polygon may be a word
         if {![string match {[-+.0-9]*} $x]} break
         lappend places [expr {[to_internal $x $unit] - $X}] [expr {[to_internal $y $unit] - $Y}]
      }
      return "::magic::[lrange $words 0 $at-1] {*}\[from \$corner $places\]"
   }
   if {$far >= 0} {
      set i 0
      foreach w $words {
         if {$i >= $far && [regexp {^[-+]?[0-9.]+$} $w]} { lset words $i $w$unit }
         incr i
      }
   }
   return "::magic::$words"
}

# The lines of the tool for some steps. Boxes are set only where a command needs them, and
# selections that are replaced at once are left out. But `undo n` counts all of them: with
# an undo in the steps, everything is kept.

proc ::layout::record_lines {steps start} {
   if {$steps eq {}} { return {} }
   if {$start eq {}} { set start [lindex $steps 0 1] }
   if {$start eq {}} { set start {0 0 0 0} }
   lassign $start X Y
   set all 0
   foreach s $steps { if {[lindex $s 0 0] in {undo redo}} { set all 1 } }
   set out {}
   set now {}
   # lines of selections nothing has used yet begin here
   set unused -1
   foreach s $steps {
      lassign $s words before after unit
      set name [lindex $words 0]
      set setbox {}
      if {$name eq {box}} {
         if {!$all} continue
         set setbox $after
      } elseif {$before ne {} && $before ne $now && (!$all || $now eq {})
            && !($name eq {select} && ([lindex $words 1] eq {clear} || [lindex $words end-2] eq {at}))} {
         set setbox $before
      }
      if {$name eq {select} && !$all} {
         set place [expr {[lindex $words end-2] eq {at}}]
         if {[lindex $words 1] ni {more less same nocycle} && !$place} {
            # a new selection: those before it were for nothing
            if {$unused >= 0} {
               set out [lrange $out 0 $unused-1]
               set now $unusedbox
               if {[lindex $words 1] ne {clear} && $before ne $now} { set setbox $before } else { set setbox {} }
            }
            set unused [llength $out]
            set unusedbox $now
         } elseif {$unused < 0} {
            set unused [llength $out]
            set unusedbox $now
         }
      } elseif {$name ne {box}} {
         if {$unused >= 0 && $name in {paint erase}} {
            # painting drops the selection: it was for nothing too
            set out [lrange $out 0 $unused-1]
            set now $unusedbox
            set setbox [expr {$before ne $now ? $before : {}}]
         }
         set unused -1
      }
      if {$setbox ne {}} {
         lassign $setbox a b c d
         lappend out "set_box \[from \$corner [expr {$a - $X}] [expr {$b - $Y}]\
            [expr {$c - $X}] [expr {$d - $Y}]\]"
         set now $setbox
      }
      if {$name ne {box}} {
         lappend out [record_line $words $unit $X $Y]
         # some commands take the box with them
         if {$after ne $before && $name ni {undo redo}} { set now $after }
      }
   }
   if {$unused >= 0} { set out [lrange $out 0 $unused-1] }
   return $out
}

# Places counted from a corner {x y}, for recorded tools.

proc ::layout::from {corner args} {
   lassign $corner X Y
   set out {}
   foreach {x y} $args { lappend out [expr {$X + $x}] [expr {$Y + $y}] }
   return $out
}
