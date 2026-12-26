# SPDX-License-Identifier: MIT
#
# rMagic's commands for rSVsim, the simulator: rsvsim, simulate, simplot, waves.
#
# rSVsim is a separate program. It is looked for in this order:
#   1. the Tcl variable RSVSIM, which a .magicrc can set:
#          set RSVSIM D:/tools/rsvsim/rsvsim.exe
#   2. the environment variable RSVSIM
#   3. the search path (PATH)
#
# This file is read before the .magicrc files. Magic renames some Tcl commands (array,
# clock, flush, load, ...), so they are not used here.

namespace eval ::rsvsim {
   variable raw {}	;# the latest result of `simulate`
   variable running 0	;# `simulate` is running
}

# The rsvsim program, or an error that says how to set it.

proc ::rsvsim::program {} {
   set given {}
   if {[info exists ::RSVSIM]} {
      set given $::RSVSIM
   } elseif {[info exists ::env(RSVSIM)]} {
      set given $::env(RSVSIM)
   }
   if {$given ne {}} {
      set given [file normalize $given]
      # its folder will do too
      if {[file isdirectory $given]} {
         foreach name {rsvsim.exe rsvsim} {
            if {[file isfile [file join $given $name]]} {
               return [file join $given $name]
            }
         }
      }
      if {[file isfile $given]} {return $given}
      error "RSVSIM is set to \"$given\", which is not there"
   }
   set found [lindex [auto_execok rsvsim] 0]
   if {$found eq {}} {
      error "rSVsim not found: add it to PATH, or put this in your .magicrc:\
		set RSVSIM {<folder>/rsvsim}"
   }
   return $found
}

# In rMagic's window a command runs in the background, so the window keeps working.
# In scripts (-dnull) and over MCP it is waited for.

proc ::rsvsim::in_window {} {
   return [expr {[info commands ::rmg::status] ne {}}]
}

# Run rsvsim and print what it prints. `done` is called with 1 (success) or 0.

proc ::rsvsim::run {arguments {done {}}} {
   set pipe [open |[list [program] {*}$arguments 2>@1] r]
   if {[in_window]} {
      fconfigure $pipe -blocking 0
      fileevent $pipe readable [list ::rsvsim::more $pipe $done]
      return
   }
   while {[gets $pipe line] >= 0} {puts stdout $line}
   set failed [catch {close $pipe} why]
   if {$done ne {}} {{*}$done [expr {!$failed}]}
   if {$failed} {error "rsvsim failed: $why"}
}

proc ::rsvsim::more {pipe done} {
   while {[gets $pipe line] >= 0} {puts stdout $line}
   if {![eof $pipe]} {return}
   fconfigure $pipe -blocking 1	;# so that close reports a failure
   set failed [catch {close $pipe} why]
   if {$failed} {puts stderr "rsvsim failed: $why"}
   if {$done ne {}} {{*}$done [expr {!$failed}]}
}

# Write the netlist of the cell in the window to `folder`/<cell>.spice.

proc ::rsvsim::netlist {folder} {
   set cell [magic::cellname list window]
   if {$cell eq {} || $cell eq "(UNNAMED)"} {
      error "simulate: the layout has no name yet: save it first"
   }
   set out [file join $folder $cell.spice]
   # only a netlist that Magic wrote is replaced
   if {[file exists $out]} {
      set f [open $out r]
      set first [gets $f]
      close $f
      if {![string match {\* * file created from *} $first]} {
         error "simulate: $out was not written by Magic, so it is not replaced:\
		rename it first"
      }
   }
   # the .ext files go to a folder of their own, not beside the layout
   set ext [file join $folder $cell.simext]
   set before [magic::extract list path]	;# "(none)" if not set
   magic::extract path $ext
   set failed [catch {
      magic::extract all
      magic::ext2spice format ngspice
      magic::ext2spice -p $ext -o $out
   } why]
   magic::extract path $before
   if {$failed} {error "simulate: $why"}
   if {![file exists $out]} {error "simulate: no netlist was written for $cell"}
   return $out
}

proc ::rsvsim::finished {result ok} {
   variable raw
   variable running 0
   if {!$ok} {return}
   set raw $result
   puts stdout "Simulation done. See it with: waves    or: simplot <signal> ..."
}

proc ::rsvsim::result {what} {
   variable raw
   if {$raw eq {}} {error "$what: nothing simulated yet: use simulate <circuit> first"}
   return $raw
}

# rsvsim <arguments>: any rSVsim command

proc ::rsvsim {args} {
   ::rsvsim::run $args
}

# simulate <circuit>: extract the layout, then run the test circuit with ngspice

proc ::simulate {args} {
   if {[llength $args] != 1} {
      error "usage: simulate <circuit>\n  Writes the layout's netlist, <cell>.spice,\
		beside <circuit>, then runs <circuit>,\n  which holds\
		\".include <cell>.spice\", the transistor models, the inputs and the analysis."
   }
   if {$::rsvsim::running} {error "simulate: a simulation is still running"}
   set circuit [file normalize [lindex $args 0]]
   if {![file isfile $circuit]} {error "simulate: there is no file $circuit"}
   ::rsvsim::program	;# complain before the extraction
   set netlist [::rsvsim::netlist [file dirname $circuit]]
   puts stdout "Layout netlist: $netlist"
   set raw [file rootname $circuit].raw
   set ::rsvsim::running 1
   if {[catch {
      ::rsvsim::run [list spice $circuit --raw $raw] [list ::rsvsim::finished $raw]
   } why]} {
      set ::rsvsim::running 0
      error $why
   }
}

# simplot <signal> ... [options of `rsvsim plot`]: plot the latest result to a file
# (Magic's own `plot` prints the layout)

proc ::simplot {args} {
   if {$args eq {}} {
      error "usage: simplot <signal> ... \[-o <file>.svg|.pdf|.png|.html\] \[--open\]\n\
		 For example: simplot v(in) v(out) -o out.png"
   }
   ::rsvsim::run [list plot --file [::rsvsim::result simplot] {*}$args]
}

# waves [<signal> ...]: open the latest result in rSVsim's waveform window

proc ::waves {args} {
   set command [list vision [::rsvsim::result waves]]
   foreach signal $args {lappend command --add $signal}
   exec [::rsvsim::program] {*}$command >@stdout 2>@stderr &
   return
}
