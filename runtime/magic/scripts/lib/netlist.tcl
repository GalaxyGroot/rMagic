# SPDX-License-Identifier: MIT
#
# Read a SPICE netlist (ngspice) for the layout tools: circuits, their pins and devices. And
# the PDK's device generators, such as sky130's.
#
#   netlist_read file   {circuits {name {pins {..} devices {device ...}} ...} top name}
#                       The devices outside of any .subckt are the circuit "".
#   a device            {name M1 letter m nodes {d g s b} type model params {w 2u ...}}

namespace eval ::layout {
   variable spice_scale {t 1e12 g 1e9 meg 1e6 k 1e3 m 1e-3 mil 25.4e-6 u 1e-6 n 1e-9 p 1e-12 f 1e-15 a 1e-18}
}

# The lines of a file with .include files in it, comments out and + lines joined. Model
# libraries (.lib, and .include of a PDK's files) are left alone: they hold no circuits.

proc ::layout::netlist_lines {file {depth 0}} {
   if {$depth > 20} { error "$file: too many .include files in each other" }
   if {![file isfile $file]} { error "there is no file $file" }
   if {[file size $file] > 50000000} { error "$file is too large for a netlist" }
   set f [open $file r]
   fconfigure $f -encoding iso8859-1
   set text [read $f]
   close $f
   set out {}
   set first [expr {$depth == 0}]
   foreach line [split [string map {\r {}} $text] \n] {
      # the first line of a SPICE file is its title, whatever it says
      if {$first} {
         set first 0
         if {![regexp {^\s*\.} $line]} continue
      }
      if {[regexp {^\s*(?:\*|$)} $line]} continue
      regsub {(?:;|\s\$\s).*} $line {} line
      if {[regexp {^\s*\+(.*)} $line - rest]} {
         if {$out ne {}} { lset out end "[lindex $out end] $rest" }
         continue
      }
      if {[regexp -nocase {^\s*\.inc(?:lude)?\s+(.+?)\s*$} $line - name]} {
         set name [string map {\\ /} [string trim $name {"'}]]
         if {[regexp {libs\.(?:tech|ref)/} $name]} continue
         set name [file join [file dirname $file] $name]
         lappend out {*}[::layout::netlist_lines $name [expr {$depth + 1}]]
         continue
      }
      lappend out [string trim $line]
   }
   return $out
}

# A line's words; "w = 1" and "w='2 * x'" are one word each.

proc ::layout::netlist_words {line} {
   regsub -all {\s*=\s*} $line = line
   return [regexp -all -inline {[^\s=]+=(?:'[^']*'|\{[^\}]*\}|"[^"]*"|[^\s]+)|[^\s]+} $line]
}

proc ::layout::netlist_read {file} {
   set circuits [dict create {} [dict create pins {} devices {}]]
   set where {{}}
   set globals {0 gnd}
   set params {}
   set control 0
   foreach line [::layout::netlist_lines $file] {
      set w [::layout::netlist_words $line]
      set key [string tolower [lindex $w 0]]
      if {$control} { if {$key eq {.endc}} { set control 0 }; continue }
      set now [lindex $where end]
      switch -- $key {
         .control { set control 1 }
         .global  { foreach n [lrange $w 1 end] { lappend globals [string tolower $n] } }
         .end     { break }
         .ends    { if {[llength $where] > 1} { set where [lrange $where 0 end-1] } }
         .param - .subckt {
            set own {}
            set pins {}
            foreach x [lrange $w 1 end] {
               if {[regexp {^([^=]+)=(.*)$} $x - k v]} {
                  dict set own [string tolower $k] $v
               } elseif {[string tolower $x] ne {params:}} { lappend pins $x }
            }
            if {$key eq {.param}} {
               if {$now eq {}} {
                  set params [dict merge $params $own]
               } else {
                  dict set circuits $now params [dict merge [dict get $circuits $now params] $own]
               }
               continue
            }
            set name [lindex $pins 0]
            if {$name eq {}} { error "$file: a .subckt without a name" }
            dict set circuits $name \
               [dict create pins [lrange $pins 1 end] devices {} params $own]
            lappend where $name
         }
         default {
            set d [::layout::netlist_device $w]
            if {$d ne {}} {
               set c [dict get $circuits $now]
               dict lappend c devices $d
               dict set circuits $now $c
            }
         }
      }
   }
   foreach c [dict keys $circuits] {
      set own [expr {$c eq {} ? {} : [dict get $circuits $c params]}]
      dict set circuits $c params [dict merge $params $own]
   }
   set name [file rootname [file tail $file]]
   return [dict create circuits $circuits globals [lsort -unique $globals] name $name]
}

proc ::layout::netlist_device {w} {
   set name [lindex $w 0]
   set letter [string tolower [string index $name 0]]
   if {![string is alpha -strict $letter]} { return {} }
   set plain {}
   set params {}
   foreach x [lrange $w 1 end] {
      if {[regexp {^([^=]+)=(.*)$} $x - k v]} {
         dict set params [string tolower $k] $v
      } elseif {[string tolower $x] ne {params:}} { lappend plain $x }
   }
   set d [dict create name $name letter $letter nodes $plain type {} params $params]
   set n [dict create x end-1 q end-1 m 3 r 1 c 1 l 1 d 1]
   if {![dict exists $n $letter]} { return $d }
   set n [dict get $n $letter]
   dict set d nodes [lrange $plain 0 $n]
   set at [expr {$n eq {end-1} ? {end} : $n + 1}]
   dict set d type [lindex $plain $at]
   return $d
}

# A value as a number: 2u, 1.5meg, '2*w' with the parameters in `params`. Only arithmetic is
# calculated: a netlist is not a program.

proc ::layout::spice_number {text params {depth 0}} {
   variable spice_scale
   if {$depth > 20} { error "the parameters refer to each other" }
   set text [string trim [string trim $text] {'"{}}]
   set e {}
   set re {(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?[a-zA-Z]*|[a-zA-Z_][a-zA-Z0-9_.]*|\*\*|[-+*/()]|\s+|.}
   foreach t [regexp -all -inline $re $text] {
      if {[string is space $t]} continue
      if {[regexp {^((?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)([a-zA-Z]*)$} $t - n unit]} {
         set unit [string tolower $unit]
         set k 1.0
         foreach u {meg mil t g k m u n p f a} {
            if {[string match $u* $unit]} { set k [dict get $spice_scale $u]; break }
         }
         append e " [expr {double($n) * $k}]"
      } elseif {[regexp {^[a-zA-Z_]} $t]} {
         set k [string tolower $t]
         if {![dict exists $params $k]} { error "there is no value for \"$t\"" }
         append e " ([::layout::spice_number [dict get $params $k] $params [expr {$depth + 1}]])"
      } elseif {$t in {+ - * / ( ) **}} {
         append e " $t"
      } else { error "can't calculate \"$text\"" }
   }
   # (only numbers and + - * / ( ) are in it)
   if {$e eq {} || [catch {expr $e} v] || ![string is double -strict $v]} {
      error "can't calculate \"$text\""
   }
   return $v
}

# A length in microns. sky130's models count in microns (w=2), other netlists in meters (w=2u).

proc ::layout::spice_microns {text params} {
   set v [::layout::spice_number $text $params]
   if {abs($v) < 0.01} { set v [expr {$v * 1e6}] }
   set v [format %.3f $v]
   return [string trimright [string trimright $v 0] .]
}

# A name as Magic allows it for cells and their instances.

proc ::layout::clean_name {name} {
   regsub {^:+} $name {} name
   return [regsub -all {[^A-Za-z0-9_.$-]+} $name _]
}

# ---- The PDK's device generators ---------------------------------------------------------

# Their namespace, such as sky130.

proc ::layout::pdk {} {
   if {[info exists ::PDKNAMESPACE] && [info procs ::${::PDKNAMESPACE}::*_defaults] ne {}} {
      return $::PDKNAMESPACE
   }
   error "no PDK with device generators is loaded (the technology is [::magic::tech name]):\
      start rMagic with the PDK's .magicrc, such as sky130A.magicrc"
}

# A device's name as the PDK writes it, {} if it has none of that name.

proc ::layout::pdk_device {name} {
   set ns [::layout::pdk]
   if {$name eq {} || [regexp {[^A-Za-z0-9_]} $name]} { return {} }
   if {[info procs ::${ns}::${name}_defaults] ne {}} { return $name }
   foreach p [info procs ::${ns}::*_defaults] {
      set n [string range [namespace tail $p] 0 end-9]
      if {[string equal -nocase $n $name]} { return $n }
   }
   return {}
}

# The generator's settings for a device of the netlist: the sizes only.

proc ::layout::pdk_settings {device params values} {
   set ns [::layout::pdk]
   set given {}
   foreach {k v} $params {
      switch -- $k {
         w - l { dict set given $k [::layout::spice_microns $v $values] }
         pj - peri { dict set given peri [::layout::spice_microns $v $values] }
         area {
            set a [::layout::spice_number $v $values]
            if {abs($a) < 1e-6} { set a [expr {$a * 1e12}] }
            dict set given area [format %g $a]
         }
         m - nf - mf {
            set n [::layout::spice_number $v $values]
            if {$n != round($n) || $n < 1 || $n > 10000} { error "$k=$v is not a count" }
            if {$k ne {mf} || ![dict exists $params m]} {
               dict set given [expr {$k eq {mf} ? {m} : $k}] [expr {round($n)}]
            }
         }
      }
   }
   set defaults [::${ns}::${device}_defaults]
   if {[info procs ::${ns}::${device}_convert] ne {}} {
      set given [::${ns}::${device}_convert $given]
   }
   return [dict filter $given script {k v} {dict exists $defaults $k}]
}

# The cell of a device with these settings, drawn by the PDK if it is not there yet. `old` are
# the settings of the cell it replaces: what the user chose there (such as no guard ring) stays.

proc ::layout::pdk_cell {device settings {old {}}} {
   set ns [::layout::pdk]
   set p [dict merge [::${ns}::${device}_defaults] $old $settings]
   if {[info procs ::${ns}::${device}_check] ne {}} { set p [::${ns}::${device}_check $p] }
   set p [dict remove $p gencell]
   set cell ${device}_[::magic::get_gencell_hash $p]
   if {[::magic::cellname list exists $cell] ne $cell} {
      set got [::magic::gencell_makecell ${ns}::$device {*}$p]
      if {$got ne $cell} { error "$device was drawn as $got, not $cell" }
   }
   return [list $cell $p]
}

# The labels on a device's pins, in the order of its nodes in the netlist: each is the start
# of the names (D is D, D0, D1_0). {} if the pins are numbered as in the netlist (fixed cells).

proc ::layout::pdk_pins {device} {
   set d [::[::layout::pdk]::${device}_defaults]
   set class [expr {[dict exists $d class] ? [dict get $d class] : {}}]
   switch -- $class {
      mosfet    { return {D G S B} }
      resistor  { return {R1 R2 B} }
      capacitor { return {C1 C2 B} }
      diode     { return [expr {[string match *pw2nd* $device] ? {D2 D1} : {D1 D2}}] }
   }
   return {}
}
