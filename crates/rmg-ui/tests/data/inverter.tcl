# SPDX-License-Identifier: MIT
# An inverter in the present technology, for the 3D view's test: `inverter` draws CMOS,
# or nMOS with a depletion load where there is no p diffusion. Sizes in lambda.
proc inverter {} {
    set cmos {
        nwell  {-4 22 22 50}
        pdiff  {2 28 16 38}   ndiff {2 4 16 10}
        poly   {8 0 10 42}    poly  {3 15 10 19}
        metal1 {-4 -8 22 -4}  metal1 {-4 44 22 48}
        metal1 {3 -8 7 9}     metal1 {3 30 7 48}   metal1 {11 5 15 34}
        metal2 {11 18 34 22}
        ndc {3 5 7 9}         ndc {11 5 15 9}
        pdc {3 30 7 34}       pdc {11 30 15 34}
        psc {3 -4 7 0}        nsc {3 42 7 46}
        pc  {3 15 7 19}       m2c {11 18 15 22}
    }
    set nmos {
        diff  {4 0 10 40}
        poly  {-4 10 14 12}   poly {2 24 12 30}
        dfet  {4 24 10 30}
        metal {-4 -2 26 4}    metal {-4 36 26 42}  metal {5 16 26 20}
        poly  {-8 9 -4 13}    metal {-12 9 -4 13}
        dmc   {5 0 9 4}       dmc {5 36 9 40}      dmc {5 16 9 20}
        pmc   {-8 9 -4 13}
    }
    set shapes [expr {"pdiffusion" in [tech layer *] ? $cmos : $nmos}]
    foreach {layer area} $shapes {
        box {*}$area
        paint $layer
    }
}
