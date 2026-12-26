# SPDX-License-Identifier: MIT
#
# rMagic's commands for two separate programs, on this computer or in a Docker image:
#   irsim, watchnode, ...   IRSIM, the switch-level simulator
#   lvs                     Netgen, layout versus schematic
#   edatools                where the programs are
#
# A .magicrc can set (each also works as an environment variable):
#   set DOCKER_IMAGE ghcr.io/galaxygroot/asic-tools  ;# an image with both programs
#   set IRSIM  <program>               ;# or docker:<image>
#   set NETGEN <program>               ;# or docker:<image>
#   set DOCKER <program>               ;# docker, or podman
# Without a setting the programs are looked for on PATH.
#
# This file is read before the .magicrc files, after rsvsim.tcl. Magic renames some Tcl
# commands (array, clock, flush, load, ...), so they are not used here.

namespace eval ::edatools {
   variable names {DOCKER_IMAGE IRSIM NETGEN DOCKER}
   variable file {}
   if {[info exists ::env(HOME)]} {
      set file [file join $::env(HOME) .rmagic edatools.tcl]
   }
}

# The value of a setting, or "".

proc ::edatools::setting {name} {
   if {[info exists ::$name]} {return [set ::$name]}
   if {[info exists ::env($name)]} {return $::env($name)}
   return {}
}

# How to run `tool` on the files in `folder`: a command to put arguments after. The program
# runs in `folder`, which a container sees as its own working folder, so files are named
# relative to it. `name` names the container.

proc ::edatools::command {tool folder {name {}}} {
   set var [string toupper $tool]
   set given [setting $var]
   if {$given eq {} && [setting DOCKER_IMAGE] ne {}} {
      set given docker:[setting DOCKER_IMAGE]
   }
   if {[string match docker:* $given]} {
      set image [string range $given 7 end]
      set docker [setting DOCKER]
      if {$docker eq {}} {set docker docker}
      set program [lindex [auto_execok $docker] 0]
      if {$program eq {}} {error "$tool: the program $docker was not found"}
      if {[catch {exec $program image inspect --format . $image} why]} {
	 if {[string match -nocase {*no such image*} $why]
		|| [string match -nocase {*image not known*} $why]} {
	    error "$tool: there is no Docker image \"$image\" on this computer:\
			get it with  docker pull $image"
	 }
	 error "$tool: Docker does not answer: is it running?\n$why"
      }
      set run [list $program run --rm -i --network none]
      if {$name ne {}} {lappend run --name $name}
      # on Linux the files must not belong to root
      if {$::tcl_platform(os) eq "Linux" && [file tail $docker] ne "podman"} {
	 lappend run --user [exec id -u]:[exec id -g]
      }
      # errors go with the other output, so that they come in order
      return [concat $run [list -v $folder:/work -w /work $image \
		sh -c {exec "$0" "$@" 2>&1} $tool]]
   }
   if {$given eq {}} {set given $tool}
   set program [auto_execok $given]
   if {$program eq {}} {
      error "$tool not found. Use a Docker image that has it:\
		edatools docker <image>\nor name the program: edatools $tool <program>"
   }
   return $program
}

# Extract the cell in the window into `ext` and run `script` there, without changing the
# user's extraction folder.

proc ::edatools::extracted {ext script} {
   set before [magic::extract list path]	;# "(none)" if not set
   magic::extract path $ext
   set failed [catch {
      magic::extract all
      uplevel 1 $script
   } why]
   magic::extract path $before
   if {$failed} {error $why}
}

proc ::edatools::cell {what} {
   set cell [magic::cellname list window]
   if {$cell eq {} || $cell eq "(UNNAMED)"} {
      error "$what: the layout has no name yet: save it first"
   }
   return $cell
}

# Complain if `out` exists and its first line does not match: it is not ours to replace.

proc ::edatools::replaceable {what out pattern} {
   if {![file exists $out]} {return}
   set f [open $out r]
   set first [gets $f]
   close $f
   if {![string match $pattern $first]} {
      error "$what: $out was not written by Magic, so it is not replaced: rename it first"
   }
}

# edatools                               show the settings
# edatools docker <image>                use this image for IRSIM and Netgen
# edatools irsim|netgen <program>        or docker:<image>, or "default"

proc ::edatools {args} {
   variable ::edatools::names
   set usage "usage: edatools \[docker <image> | irsim <program> | netgen <program>\]\n\
		 <program> can also be docker:<image>; \"default\" forgets a setting."
   if {[llength $args] == 0} {
      foreach name $names {
	 set value [::edatools::setting $name]
	 if {$value eq {}} {set value "(not set)"}
	 puts stdout [format "%-13s %s" $name $value]
      }
      return
   }
   lassign $args what value
   set at [lsearch -exact {docker irsim netgen} $what]
   if {[llength $args] != 2 || $at < 0 || $value eq {}} {error $usage}
   set name [lindex {DOCKER_IMAGE IRSIM NETGEN} $at]
   if {$value eq "default"} {unset -nocomplain ::$name} else {set ::$name $value}
   set file $::edatools::file
   if {$file eq {}} {error "edatools: there is no home folder to keep the setting in"}
   file mkdir [file dirname $file]
   set f [open $file w]
   puts $f "# Written by rMagic's command edatools; a .magicrc is read after this file."
   foreach n $names {
      if {[info exists ::$n]} {puts $f [list set ::$n [set ::$n]]}
   }
   close $f
   puts stdout "Saved in $file"
}

if {$::edatools::file ne {} && [file isfile $::edatools::file]} {
   if {[catch {source $::edatools::file} why]} {
      puts stderr "$::edatools::file: $why"
   }
}

#----------------------------------------------------------------------
# IRSIM
#----------------------------------------------------------------------

namespace eval ::edatools::sim {
   variable pipe {}	;# the running IRSIM
   variable container {}
   variable text {}	;# what it printed since the last command
   variable state {}
   variable watched {}	;# node -> the name of its text on the layout
   variable count 0
}

proc ::edatools::sim::readable {} {
   variable pipe
   variable text
   variable state
   append text [read $pipe]
   if {[eof $pipe]} {
      fileevent $pipe readable {}
      set state ended
   } elseif {[string first "@@rmagic" $text] >= 0} {
      set state answered
   }
}

# Send a command, wait for the answer and return it.

proc ::edatools::sim::ask {line} {
   variable pipe
   variable text {}
   variable state {}
   if {$pipe eq {}} {error "irsim: not running: use irsim start"}
   if {[string first "\n" $line] >= 0} {error "irsim: one command at a time"}
   set seconds [::edatools::setting IRSIM_TIMEOUT]
   if {![string is integer -strict $seconds]} {set seconds 120}
   catch {
      puts $pipe $line
      puts $pipe "print @@rmagic"
   }
   set timer [after [expr {$seconds * 1000}] {set ::edatools::sim::state late}]
   while {$state eq {}} {vwait ::edatools::sim::state}
   after cancel $timer
   # the prompts and the end mark are not part of the answer
   set answer [string map [list "irsim> " {} "\r" {}] $text]
   regsub {@@rmagic.*$} $answer {} answer
   set answer [string trim $answer "\n"]
   if {$state eq "late"} {
      stop
      error "irsim: no answer after $seconds seconds, so it was stopped (set IRSIM_TIMEOUT\
		<seconds> allows more)\n$answer"
   }
   if {$state eq "ended"} {
      stop
      error "irsim: the program ended\n$answer"
   }
   return $answer
}

proc ::edatools::sim::stop {} {
   variable pipe
   variable container
   variable watched
   if {$pipe eq {}} {return}
   set p $pipe
   set pipe {}
   catch {fileevent $p readable {}}
   if {$container ne {}} {
      # a container outlives a client that is only closed
      set docker [::edatools::setting DOCKER]
      if {$docker eq {}} {set docker docker}
      catch {exec [lindex [auto_execok $docker] 0] rm -f $container}
   }
   catch {close $p}
   foreach {node element} $watched {catch {magic::element delete $element}}
   set watched {}
}

proc ::edatools::sim::start {arguments} {
   variable pipe
   variable container
   if {$pipe ne {}} {error "irsim: already running: use irsim quit first"}
   if {[llength $arguments] > 2} {error "usage: irsim start \[<parameters>.prm\] \[<circuit>.sim\]"}
   lassign $arguments prm sim
   if {$prm eq {}} {set prm scmos100.prm}
   if {[file extension $prm] eq {}} {append prm .prm}
   if {$sim ne {}} {
      set sim [file normalize $sim]
      if {![file isfile $sim]} {error "irsim: there is no file $sim"}
   } else {
      set cell [::edatools::cell irsim]
      set sim [file join [pwd] $cell.sim]
      ::edatools::replaceable irsim $sim "| units:*"
   }
   set folder [file dirname $sim]
   set container rmagic-irsim-[pid]
   set command [::edatools::command irsim $folder $container]
   if {[lsearch -exact $command $container] < 0} {set container {}}
   if {[info exists cell]} {
      set ext [file join $folder $cell.simext]
      ::edatools::extracted $ext {
	 magic::ext2sim labels on
	 magic::ext2sim -p $ext -o $sim
      }
      if {![file exists $sim]} {error "irsim: no netlist was written for $cell"}
   }
   # a parameter file of the user's (a PDK's) must be in the folder too
   if {[file isfile $prm] && [file dirname [file normalize $prm]] ne $folder} {
      set own [file join $folder [file rootname [file tail $sim]].simext]
      file mkdir $own
      file copy -force $prm $own
      set prm [file tail $own]/[file tail $prm]
   }
   set here [pwd]
   cd $folder
   set failed [catch {open |[concat $command [list $prm [file tail $sim] 2>@1]] r+} p]
   cd $here
   if {$failed} {error "irsim: $p"}
   fconfigure $p -blocking 0 -buffering line -translation {auto lf}
   set pipe $p
   fileevent $p readable ::edatools::sim::readable
   # IRSIM does not switch its supplies on by itself
   set answer [ask "time"]
   regsub -line {^[0-9.]+u [0-9.]+s .*$} $answer {} answer
   puts stdout [string trim $answer "\n"]
   set f [open $sim r]
   set netlist [read $f]
   close $f
   foreach {value names} {h {Vdd VDD vdd Vdd! VDD! VPWR} l {GND gnd Vss VSS vss GND! VGND}} {
      foreach name $names {
	 if {[regexp "\[ \t=\]${name}\[ \t\n\]" $netlist]} {
	    ask "$value $name"
	    puts stdout "supply: $name = [expr {$value eq {h} ? 1 : 0}]"
	 }
      }
   }
   puts stdout "IRSIM is ready: for example  irsim h <node>    irsim s    irsim d <node>"
}

# Write the values of the watched nodes on the layout.

proc ::edatools::sim::refresh {} {
   variable watched
   if {$watched eq {}} {return}
   set nodes {}
   foreach {node element} $watched {if {$node ne "time"} {lappend nodes $node}}
   set answer [ask "d $nodes"]
   foreach {node element} $watched {
      magic::element configure $element text [shown $node $answer]
   }
}

proc ::edatools::sim::shown {node answer} {
   if {$node eq "time"} {
      set value ?
      regexp {time = *([0-9.]+ *ns)} $answer all value
      return "time=$value"
   }
   foreach word [split $answer] {
      if {[string match -nocase "[string map {* \\* ? \\? \[ \\\[ \] \\\] \\ \\\\} $node]=*" $word]} {
	 return $word
      }
   }
   return "$node=?"
}

proc ::edatools::sim::watch {node color} {
   variable watched
   variable count
   if {[dict exists $watched $node]} {return}
   set box [magic::box values]
   if {$box eq {}} {error "put the box where the value should be"}
   set answer [ask "d [expr {$node eq {time} ? {} : $node}]"]
   if {[string match "*=\\?" [shown $node $answer]]} {error "IRSIM has no node $node"}
   set x [expr {([lindex $box 0] + [lindex $box 2]) / 2}]
   set y [expr {([lindex $box 1] + [lindex $box 3]) / 2}]
   set element irsim_[incr count]
   magic::element add text $element $color ${x}i ${y}i [shown $node $answer]
   if {[lsearch -exact [magic::element names] $element] < 0} {
      error "$color is not a colour of this technology: try black, white or red1"
   }
   dict set watched $node $element
}

# Magic's own command, for a Tcl version of IRSIM

if {[info commands ::edatools::magic_irsim] eq {}} {
   rename ::irsim ::edatools::magic_irsim
}

# irsim start [<parameters>] [<circuit>]     simulate the layout in the window
# irsim <command>                            any IRSIM command
# irsim quit

proc ::irsim {args} {
   set first [lindex $args 0]
   if {$first eq "start"} {
      ::edatools::sim::start [lrange $args 1 end]
   } elseif {$first in {quit exit stop}} {
      ::edatools::sim::stop
   } elseif {$first eq {}} {
      if {$::edatools::sim::pipe ne {}} {
	 puts stdout "IRSIM is running: irsim <command>, or irsim quit"
      } elseif {[::edatools::setting IRSIM] eq {} && [::edatools::setting DOCKER_IMAGE] eq {}
		&& [auto_execok irsim] eq {}} {
	 ::edatools::magic_irsim
	 if {[::rsvsim::in_window]} {
	    puts stdout "Or use IRSIM in Docker:\
		edatools docker ghcr.io/galaxygroot/asic-tools"
	 }
      } else {
	 ::edatools::sim::start {}
      }
   } else {
      set answer [::edatools::sim::ask [join $args]]
      if {$answer ne {}} {puts stdout $answer}
      ::edatools::sim::refresh
   }
   return
}

# watchnode [<node>] [<color>]: show a node's value on the layout, at the box. Without a
# node: the selected one.

proc ::watchnode {{node {}} {color black}} {
   if {$::edatools::sim::pipe eq {}} {error "watchnode: use irsim start first"}
   if {$node eq {}} {
      set node [lindex [magic::getnode] 0]
      if {$node eq {}} {error "watchnode: select a node first, or name one"}
   }
   if {[catch {::edatools::sim::watch $node $color} why]} {error "watchnode: $why"}
   return
}

proc ::watchtime {{color black}} {
   if {$::edatools::sim::pipe eq {}} {error "watchtime: use irsim start first"}
   if {[catch {::edatools::sim::watch time $color} why]} {error "watchtime: $why"}
   return
}

# unwatchnode <node>, or "time"

proc ::unwatchnode {node} {
   upvar #0 ::edatools::sim::watched watched
   if {![dict exists $watched $node]} {error "unwatchnode: $node is not watched"}
   magic::element delete [dict get $watched $node]
   dict unset watched $node
   return
}

#----------------------------------------------------------------------
# Netgen
#----------------------------------------------------------------------

# The pins of subcircuit `cell` in a SPICE file, or "none" if it is not there.

proc ::edatools::pins {file cell} {
   set f [open $file r]
   set text [string map [list "\r" {} "\n+" { }] [read $f]]
   close $f
   foreach line [split $text "\n"] {
      set words [regexp -all -inline {\S+} $line]
      if {[string equal -nocase [lindex $words 0] .subckt]
	     && [string equal -nocase [lindex $words 1] $cell]} {
	 set pins {}
	 foreach w [lrange $words 2 end] {
	    if {[string first = $w] >= 0 || [string equal -nocase $w params:]} {break}
	    lappend pins $w
	 }
	 return [list pins $pins]
      }
   }
   return none
}

# A layout whose labels are not ports has a .subckt line without pins. Use the labels that
# are pins of the schematic; the layout itself is not changed.

proc ::edatools::add_pins {netlist cell wanted} {
   if {[pins $netlist $cell] ne {pins {}}} {return}
   set f [open $netlist r]
   set lines [split [read $f] "\n"]
   close $f
   set inside 0
   set used {}
   set at -1
   for {set i 0} {$i < [llength $lines]} {incr i} {
      set words [regexp -all -inline {\S+} [lindex $lines $i]]
      set first [string tolower [lindex $words 0]]
      if {$first eq ".subckt" && [lindex $words 1] eq $cell} {
	 set at $i
	 set inside 1
      } elseif {$first eq ".ends"} {
	 set inside 0
      } elseif {$inside} {
	 set used [concat $used [lrange $words 1 end]]
      }
   }
   set found {}
   foreach pin $wanted {
      set k [lsearch -nocase -exact $used $pin]
      if {$k >= 0} {lappend found [lindex $used $k]}
   }
   if {$at < 0 || $found eq {}} {return}
   lset lines $at "[string trimright [lindex $lines $at]] [join $found]"
   set f [open $netlist w]
   puts -nonewline $f [join $lines "\n"]
   close $f
}

# lvs <schematic> [<setup>]: does the layout match the schematic's subcircuit of the same
# name? Returns "match" or "mismatch"; the report is <cell>_lvs.txt.

proc ::lvs {args} {
   if {[llength $args] < 1 || [llength $args] > 2} {
      error "usage: lvs <schematic>.spice \[<Netgen setup file>\]\n  Compares the layout\
		with the subcircuit of the same name in <schematic>.spice."
   }
   lassign $args schematic setup
   set schematic [file normalize $schematic]
   if {![file isfile $schematic]} {error "lvs: there is no file $schematic"}
   set cell [::edatools::cell lvs]
   set pins [::edatools::pins $schematic $cell]
   if {$pins eq "none"} {
      error "lvs: $schematic has no \".subckt $cell\": the names must be the same"
   }
   if {$setup eq {}} {set setup [::edatools::setting NETGEN_SETUP]}
   if {$setup eq {}} {set setup ${::CAD_ROOT}/magic/tcl/netgen_setup.tcl}
   if {![file isfile $setup]} {error "lvs: there is no setup file $setup"}
   set folder [file dirname $schematic]
   set command [::edatools::command netgen $folder]
   set netlist [file join $folder ${cell}_layout.spice]
   ::edatools::replaceable lvs $netlist {\* * file created from *}
   set ext [file join $folder $cell.simext]

   # `ext2spice lvs` changes the user's netlist settings: put them back afterwards
   set keep {}
   foreach option {hierarchy format cthresh rthresh renumber scale blackbox global merge} {
      lappend keep $option [magic::ext2spice $option]
   }
   set sub [magic::ext2spice subcircuit]
   set top [magic::ext2spice subcircuit top]
   set failed [catch {
      ::edatools::extracted $ext {
	 magic::ext2spice lvs
	 magic::ext2spice subcircuit top on
	 magic::ext2spice -p $ext -o $netlist
      }
   } why]
   foreach {option value} $keep {catch {magic::ext2spice $option $value}}
   catch {magic::ext2spice subcircuit $sub}
   catch {magic::ext2spice subcircuit top $top}
   if {$failed} {error "lvs: $why"}
   if {![file exists $netlist]} {error "lvs: no netlist was written for $cell"}
   ::edatools::add_pins $netlist $cell [lindex $pins 1]

   file copy -force $setup [file join $ext netgen_setup.tcl]
   set report ${cell}_lvs.txt
   file delete [file join $folder $report]
   set here [pwd]
   cd $folder
   set failed [catch {
      exec {*}$command -batch lvs "[file tail $netlist] $cell" \
	 "[file tail $schematic] $cell" $cell.simext/netgen_setup.tcl $report 2>@1
   } said]
   cd $here
   if {![file isfile [file join $folder $report]]} {
      error "lvs: Netgen wrote no report\n$said"
   }
   return [::edatools::verdict [file join $folder $report]]
}

proc ::edatools::verdict {report} {
   set f [open $report r]
   set text [string map [list "\r" {}] [read $f]]
   close $f
   # the last cell compared is the top cell
   set at [string last "Subcircuit summary:" $text]
   set top [string range $text [expr {max($at, 0)}] end]
   set final {}
   regexp {Final result: *\n? *([^\n]*)} $top all final
   set property [regexp {property errors} $text]
   set wrong {}
   foreach line [split $text "\n"] {
      if {[regexp {circuit1: .*circuit2: } $line]} {lappend wrong [string trim $line]}
   }
   if {[string match "*match uniquely*" $final] && !$property} {
      puts stdout "LVS: the layout matches the schematic."
      set result match
   } else {
      set result mismatch
      if {[string match "*do not match*" $final]} {
	 puts stdout "LVS: the layout does NOT match the schematic: the circuits differ."
      } elseif {[string match "*failed pin matching*" $final]} {
	 puts stdout "LVS: the circuits match, but their pins do NOT."
      } elseif {$property} {
	 puts stdout "LVS: the circuits match, but device sizes do NOT."
      } else {
	 puts stdout "LVS: no match: $final"
      }
      foreach line [lrange $wrong 0 9] {puts stdout "  $line   (circuit1: layout)"}
   }
   puts stdout "Report: $report"
   return $result
}
