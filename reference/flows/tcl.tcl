# Batch flow (P0/P2, docs/audit/03-flows.md): load, DRC, extraction, netlists, file
# formats out and back in, resistance extraction, plots, save. @CELL@ is replaced by the
# runner. Values the flow reads back are printed with a "== " prefix.
# `def write` and `extresist all` crashed C Magic 8.3.717 on corpus cells; fixed by
# patches/0001 and 0002 (docs/plan/P2-tcl/debug/2026-12-23-c-magic-crashes-def-extresist.md).
load @CELL@
select top cell
puts "== bbox [box values]"
drc check
drc catchup
puts "== drc count [drc list count total]"
puts "== drc why [drc listall why]"
extract all
ext2spice
ext2sim
gds write @CELL@
cif write @CELL@
lef write @CELL@
def write @CELL@
plot postscript @CELL@.ps
plot pnm @CELL@.pnm
extresist all
save rt_@CELL@
# read the written files back into fresh cells and save them
gds readonly false
gds read @CELL@.gds
puts "== gds cells [lsort [cellname list allcells]]"
load @CELL@
cif read @CELL@.cif
save cif_@CELL@
quit -noprompt
