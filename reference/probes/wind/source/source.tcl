set f [open src.tcl w]; puts $f {box values 0 0 3 3}; close $f
magic::source src.tcl
box values
