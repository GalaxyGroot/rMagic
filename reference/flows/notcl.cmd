:load @CELL@
:drc check
:drc count
:extract all
:ext2spice @CELL@
:ext2sim @CELL@
:gds write @CELL@
:cif write @CELL@
:save rt_@CELL@
:quit -noprompt
