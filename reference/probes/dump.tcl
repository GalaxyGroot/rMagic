# State dump printed after every probe (reference/probes/README.md). Each line reports
# return code and value, so missing state is visible as an error, not a crash.
# `writeall force` last: every modified cell is saved, so geometry is compared as .mag.
foreach ::rmg_c {
    {box values}
    {cellname list self}
    {lsort [cellname list allcells]}
    {cellname list window}
    {what -list}
    {drc list count total}
    {windownames}
    {writeall force}
} {
    puts "== dump $::rmg_c -> [list [catch {eval $::rmg_c} ::rmg_r] $::rmg_r]"
}
