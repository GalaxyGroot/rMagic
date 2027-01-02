# SPDX-License-Identifier: MIT

layout::tool layout::gds_read -menu "Read GDS Folder" -form {
   {folder "Folder" folder}
} -help {
   Read all GDS files of a folder (.gds, .gds2, .gdsii, also with .gz).
   layout::gds_read folder

   The cells are then in rMagic but not saved: see them in the Cell Manager.
}
layout::tool layout::gds_write -menu "Write GDS Folder" -form {
   {folder "Folder" folder}
   {-cells "Cells" text "all top cells"}
   {-overwrite "Replace files" yesno no}
} -help {
   Write cells to a folder, one GDS file for each.
   layout::gds_write folder ?-cells {name ...}? ?-overwrite yes?

   -cells       default: all top cells, those not used in another one
   -overwrite   yes: replace files that are there (default: no, and then nothing is written)
}

proc ::layout::cells {which} {
   set out {}
   foreach c [::magic::cellname list $which] { if {$c ne {(UNNAMED)}} { lappend out $c } }
   return $out
}

proc ::layout::gds_read {folder} {
   set folder [file normalize $folder]
   if {![file isdirectory $folder]} { error "gds_read: no such folder: $folder" }
   set files {}
   foreach f [lsort -dictionary [glob -nocomplain -directory $folder *]] {
      if {[regexp -nocase {\.(gds|gds2|gdsii)(\.gz)?$} $f] && [file isfile $f]} { lappend files $f }
   }
   if {$files eq {}} { error "gds_read: no GDS files in $folder" }
   set out {}
   set n 0
   foreach f $files {
      set before [cells allcells]
      set bad [catch {::magic::gds read $f} msg]
      set new {}
      foreach c [cells allcells] { if {$c ni $before} { lappend new $c } }
      if {$new eq {}} {
         lappend out "  [file tail $f]: no new cells[expr {$bad ? " ($msg)" : {}}]"
      } else {
         incr n
         lappend out "  [file tail $f]: [join $new {, }]"
      }
   }
   return "gds_read: $n of [llength $files] files gave new cells\n[join $out \n]"
}

proc ::layout::gds_write {folder args} {
   set o [options gds_write {-cells {} -overwrite no} $args]
   if {![string is boolean -strict [dict get $o -overwrite]]} {
      error "gds_write: -overwrite must be yes or no"
   }
   set names [dict get $o -cells]
   if {$names eq {}} { set names [cells topcells] }
   if {$names eq {}} { error "gds_write: there are no cells" }
   set known [cells allcells]
   set folder [file normalize $folder]
   set jobs {}
   foreach c $names {
      if {$c ni $known} { error "gds_write: there is no cell \"$c\"" }
      set f [file join $folder [regsub -all {[^A-Za-z0-9_.$+-]} [file tail $c] _].gds]
      if {$f in $jobs} { error "gds_write: two cells would both be [file tail $f]: use -cells" }
      if {[file exists $f] && ![dict get $o -overwrite]} {
         error "gds_write: $f is already there: use -overwrite yes"
      }
      lappend jobs $c $f
   }
   file mkdir $folder
   set back [lindex [::magic::cellname list window] 0]
   set failed {}
   set n 0
   foreach {c f} $jobs {
      ::magic::load $c -silent
      if {[catch {::magic::gds write $f} msg] || ![file exists $f] || [file size $f] == 0} {
         lappend failed $c
      } else { incr n }
   }
   if {$back ne {}} { ::magic::load $back -silent }
   if {$failed ne {}} { error "gds_write: not written: [join $failed {, }]" }
   return "gds_write: $n files in $folder"
}
