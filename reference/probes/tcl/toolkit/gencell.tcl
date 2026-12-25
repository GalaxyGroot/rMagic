# cell: tut11a
expr {srand(1)}
namespace eval toolkit {}
proc toolkit::mytype_defaults {} {return {w 2 l 3 nf 1}}
proc toolkit::mytype_convert {parameters} {return $parameters}
proc toolkit::mytype_check {parameters} {return $parameters}
proc toolkit::mytype_draw {parameters} {array set p $parameters; box values 0 0 [expr {$p(w)*10}] [expr {$p(l)*10}]; paint m1; return [cellname list self]}
proc toolkit::mytype_dialog {parameters} {return}
box values 0 0 1 1
magic::gencell toolkit::mytype g1
magic::gencell toolkit::mytype g2 w 4 l 5
lsort [cellname list allcells]
select cell g2
magic::gencell toolkit::mytype g2 w 1
